use proptest::prelude::*;
use sevra::{
    Access::*,
    Moment, Observation, Output,
    Value::{self, *},
    World, compile,
};

const MODEL: &str = r#"
entity Item { cost: Int, active: Bool, arrival: Evidence<Instant> }
let a = Item { cost: 20, active: true, arrival: unknown }
let b = Item { cost: 5, active: false, arrival: unknown }
derive chosen = if(a.active, a, b)
derive due = chosen.cost * 2
derive large = due > 50
derive other = b.cost + 7
derive both = due + other
derive expensive = count(Item as i where i.active and i.cost > 25)
watch rising(large) propose "Ask for review"
artifact quote = "Charge " + show(due)
artifact letter = "Customer / " + body(quote)
artifact spare = show(other)
action send_letter = send(mail, approved(letter))
"#;

fn t(n: i64) -> Moment {
    Moment::parse("2026-12-16T09:00:00-05:00")
        .unwrap()
        .plus(n)
        .unwrap()
}
fn world() -> World {
    World::memory(compile(MODEL, ReadOnly).unwrap(), t(0), MockMail).unwrap()
}
fn val(w: &World, e: &str) -> Value {
    w.scalar(e).unwrap().result.unwrap()
}
fn change(n: i64, v: i64) -> Observation {
    Observation::new("pricing", t(n), t(n)).set("a.cost", Int(v))
}
fn build(w: &mut World, d: &str) {
    w.build(&w.check(&format!("build {d}")).unwrap()).unwrap();
}
fn ready(w: &mut World) {
    build(w, "quote");
    build(w, "letter");
    w.approve("letter", w.generation("letter").unwrap(), "reviewer", t(90))
        .unwrap();
}
fn plan(w: &World, key: &str) -> sevra::Prepared {
    w.prepare(&w.check("commit send_letter").unwrap(), key)
        .unwrap()
}

#[test]
fn time_travel_conflicts_retraction_and_late_delivery() {
    let mut w = world();
    w.observe(change(3, 30)).unwrap();
    let late = w
        .observe(Observation::new("late", t(1), t(4)).set("a.cost", Int(25)))
        .unwrap();
    assert!(!late.recomputed.contains(&"due".into()));
    assert_eq!(w.as_of("a.cost", t(2), 1).unwrap().unwrap().value, Int(20));
    assert_eq!(w.as_of("a.cost", t(2), 2).unwrap().unwrap().value, Int(25));
    assert_eq!(w.fact("a.cost").unwrap().value, Int(30));
    w.observe(Observation::new("other", t(3), t(5)).set("a.cost", Int(33)))
        .unwrap();
    assert_eq!(w.fact("a.cost").unwrap().value, Disputed);
    assert!(w.scalar("due").unwrap().result.is_err());
    w.observe(change(6, 40)).unwrap();
    assert_eq!(val(&w, "due"), Int(80));
    w.observe(Observation::new("owner", t(7), t(7)).retract("a.cost"))
        .unwrap();
    assert_eq!(w.fact("a.cost").unwrap().value, Unknown);
    assert_eq!(w.as_of("a.cost", t(3), 5).unwrap().unwrap().value, Disputed);
    assert!(w.scalar("due").unwrap().result.is_err());
    assert_eq!(
        w.read_at(1, "query due").unwrap()[0],
        Output::Scalar {
            reading: sevra::Reading {
                result: Ok(Int(60)),
                inputs: std::collections::BTreeMap::from([("due".into(), 1)]),
                provisional: false
            }
        }
    );
}
#[test]
fn evidence_stays_uncertain_until_a_host_confirms_it() {
    let mut w = world();
    let e = "forecast(a.arrival, now())";
    assert!(w.scalar(e).unwrap().provisional);
    assert_eq!(val(&w, "confirmed(a.arrival)"), Bool(false));
    assert!(w.scalar("require(a.arrival)").unwrap().result.is_err());
    w.observe(Observation::new("feed", t(1), t(2)).set("a.arrival", Instant(t(1))))
        .unwrap();
    assert_eq!(val(&w, "require(a.arrival)"), Instant(t(1)));
    assert!(!w.scalar(e).unwrap().provisional);
    w.observe(Observation::new("alt", t(1), t(3)).set("a.arrival", Instant(t(2))))
        .unwrap();
    assert_eq!(val(&w, "a.arrival"), Disputed);
    assert!(w.scalar(e).unwrap().provisional);
    assert!(w.check("simulate { set a.arrival = now() }").is_err());
}
#[test]
fn transitive_invalidation_diamonds_and_reactive_edges() {
    let mut w = world();
    ready(&mut w);
    build(&mut w, "spare");
    let untouched = w.generation("spare");
    let delta = w.observe(change(1, 27)).unwrap();
    assert_eq!(delta.proposals, ["Ask for review"]);
    assert_eq!(
        delta.invalidated["letter"].path,
        ["a.cost", "due", "quote", "letter"]
    );
    assert!(delta.invalidated.contains_key("approval(letter)"));
    assert!(w.stale("spare").is_none());
    assert_eq!(w.generation("spare"), untouched);
    assert!(w.observe(change(2, 50)).unwrap().proposals.is_empty());
    let d = w.observe(change(3, 5).set("b.cost", Int(7))).unwrap();
    assert_eq!(d.recomputed.iter().filter(|s| *s == "both").count(), 1);
    assert_eq!(w.observe(change(4, 32)).unwrap().proposals.len(), 1);
    assert_eq!(w.derived(), w.recompute_all().unwrap());
}
#[test]
fn dynamic_reads_drop_inactive_fields_and_capture_empty_scans() {
    let mut w = world();
    assert_eq!(val(&w, "expensive"), Int(0));
    let delta = w
        .insert(
            "feed",
            t(1),
            "let c = Item {cost:45,active:true,arrival:unknown}",
        )
        .unwrap();
    assert_eq!(delta.recomputed, ["expensive"]);
    assert_eq!(val(&w, "expensive"), Int(1));
    assert_eq!(w.as_of("c.cost", t(1), 1).unwrap().unwrap().value, Int(45));
    assert!(w.as_of("c.cost", t(1), 0).unwrap().is_none());
    w.observe(Observation::new("feed", t(2), t(2)).set("a.active", Bool(false)))
        .unwrap();
    let delta = w.observe(change(3, 99)).unwrap();
    assert!(delta.recomputed.is_empty());
    assert_eq!(val(&w, "due"), Int(10));
    assert_eq!(w.derived(), w.recompute_all().unwrap());
}
#[test]
fn simulation_is_isolated_and_simultaneous() {
    let mut w = world();
    ready(&mut w);
    let before = w.derived();
    let revision = w.revision();
    let preview = w
        .read("simulate {set a.cost = b.cost set b.cost = a.cost query due query other}")
        .unwrap();
    let Output::Simulation {
        changes, outputs, ..
    } = &preview[0]
    else {
        panic!()
    };
    assert_eq!(outputs.len(), 2);
    assert!(matches!(&outputs[1],Output::Scalar{reading} if reading.result==Ok(Int(27))));
    assert!(changes.invalidated.contains_key("letter"));
    assert_eq!(w.derived(), before);
    assert_eq!(w.revision(), revision);
    assert!(w.stale("letter").is_none());
    assert_eq!(w.outbox().count(), 0);
}
#[test]
fn bad_update_is_atomic() {
    let mut w = world();
    let original = w.derived();
    for o in [
        change(1, 99).set("b.active", Int(0)),
        change(2, 75).set("bogus", Int(1)),
        change(1, 60).set("a.arrival", Confirmed(Box::new(Instant(t(1))))),
    ] {
        assert!(w.observe(o).is_err());
        assert_eq!(w.derived(), original);
        assert_eq!(w.revision(), 0);
    }
}
#[test]
fn stale_and_refreshed_approvals_are_distinct() {
    let mut w = world();
    ready(&mut w);
    let pending = plan(&w, "k");
    w.observe(change(1, 23)).unwrap();
    assert_eq!(w.commit(&pending).unwrap_err().code, "R021");
    assert_eq!(w.outbox().count(), 0);
    assert!(w.build(&w.check("build letter").unwrap()).is_err());
    ready(&mut w);
    assert_eq!(w.commit(&pending).unwrap_err().code, "R022");
    let new = plan(&w, "k");
    let first = w.commit(&new).unwrap();
    assert_eq!(first.delivery.body, "Customer / Charge 46");
    assert!(!first.replayed);
    assert!(w.commit(&new).unwrap().replayed);
    assert_eq!(w.commit(&plan(&w, "other")).unwrap_err().code, "R024");
    ready(&mut w);
    assert_eq!(w.commit(&plan(&w, "k")).unwrap_err().code, "R025");
    assert_eq!(w.outbox().count(), 1);
}
#[test]
fn expiry_revocation_world_binding_and_transition_order() {
    let mut w = world();
    assert!(
        w.prepare(&w.check("commit send_letter").unwrap(), "1")
            .is_err()
    );
    assert!(w.approve("letter", 0, "review", t(1)).is_err());
    ready(&mut w);
    let pending = plan(&w, "1");
    assert!(world().commit(&pending).is_err());
    w.set_access(ReadOnly);
    assert_eq!(w.commit(&pending).unwrap_err().code, "R019");
    assert_eq!(w.check("commit send_letter").unwrap_err().code, "E020");
    w.set_access(MockMail);
    w.advance(t(90)).unwrap();
    assert_eq!(w.commit(&pending).unwrap_err().code, "R020");
    assert_eq!(w.revision(), 4);
}
#[test]
fn irrelevant_change_does_not_block_the_send() {
    let mut w = world();
    ready(&mut w);
    let pending = plan(&w, "1");
    w.observe(Observation::new("feed", t(1), t(1)).set("b.cost", Int(123)))
        .unwrap();
    assert!(!w.commit(&pending).unwrap().replayed);
}
#[cfg(feature = "sqlite")]
#[test]
fn sqlite_recovery_conflicts_replay_and_exactly_one_mock_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("company.sqlite");
    let mut first =
        World::create(&path, compile(MODEL, ReadOnly).unwrap(), t(0), MockMail).unwrap();
    ready(&mut first);
    let mut second = World::open(&path, MockMail).unwrap();
    first.observe(change(1, 27)).unwrap();
    let old = plan(&second, "1");
    assert_eq!(second.commit(&old).unwrap_err().code, "R031");
    assert_eq!(second.outbox().count(), 0);
    let mut third = World::open(&path, MockMail).unwrap();
    assert!(third.stale("letter").is_some());
    ready(&mut third);
    third.commit(&plan(&third, "1")).unwrap();
    let result = third.read("explain letter").unwrap();
    let journal = third.events().to_vec();
    drop(third);
    let mut recovered = World::open(&path, MockMail).unwrap();
    assert_eq!(recovered.read("explain letter").unwrap(), result);
    assert!(recovered.commit(&plan(&recovered, "1")).unwrap().replayed);
    assert_eq!(recovered.events(), journal);
    assert_eq!(recovered.outbox().count(), 1);
}
proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn incremental_agrees_with_full_recompute(sequence in prop::collection::vec((0u8..5,0i64..100),1..60)){
        let mut w=world();
        for (index,(kind,n)) in sequence.into_iter().enumerate(){
            let minute=index as i64+1;
            let o=Observation::new("feed",t(minute),t(minute));
            let o=match kind{
                0=>o.set("a.cost",Int(n)),
                1=>o.set("b.cost",Int(n)),
                2=>o.set("a.active",Bool(n%2==0)),
                3=>o.set("b.active",Bool(n%2==0)),
                _=>o.retract("a.cost")
            };
            w.observe(o).unwrap();
            prop_assert_eq!(w.derived(),w.recompute_all().unwrap());
        }
    }
}
#[test]
fn simulations_preserve_provisional_inputs_even_when_the_value_did_not_change() {
    let s = "entity Item { x: Int, observed: Evidence<Int> }
             let a = Item {x: 3, observed: unknown}
             derive value = a.x * 2";
    let w = World::memory(compile(s, ReadOnly).unwrap(), t(0), ReadOnly).unwrap();
    let out = w
        .read(
            "simulate { set a.x = forecast(a.observed, a.x)
                           explain value query Item as i select i.x }",
        )
        .unwrap();
    let Output::Simulation {
        assumptions,
        outputs,
        ..
    } = &out[0]
    else {
        panic!()
    };
    let rhs = &assumptions["a.x"];
    assert!(rhs.provisional && rhs.inputs.contains_key("a.observed"));
    let Output::Explanation {
        reading,
        dependencies,
    } = &outputs[0]
    else {
        panic!()
    };
    assert!(reading.provisional);
    assert_eq!(reading.result, Ok(Int(6)));
    assert!(dependencies["a.x"].fact.as_ref().unwrap().provisional);
    assert!(matches!(
        outputs[1],
        Output::Table {
            provisional: true,
            ..
        }
    ));
    assert!(!w.scalar("value").unwrap().provisional);
    assert_eq!(w.revision(), 0);
}

#[test]
fn empty_and_mixed_collections_keep_their_own_membership_versions() {
    let source = "entity A { n: Int } entity B { n: Int }
                  derive count_a = count(A as row where row.n > 0)
                  artifact notice = show(count_a)";
    let mut w = World::memory(compile(source, ReadOnly).unwrap(), t(0), MockMail).unwrap();
    build(&mut w, "notice");
    assert_eq!(val(&w, "count_a"), Int(0));
    let d = w.insert("feed", t(1), "let b = B { n: 1 }").unwrap();
    assert!(d.recomputed.is_empty());
    assert!(d.invalidated.is_empty());
    let d = w.insert("feed", t(2), "let a = A { n: 1 }").unwrap();
    assert_eq!(d.invalidated["notice"].path, ["#A", "count_a", "notice"]);
    assert_eq!(val(&w, "count_a"), Int(1));
    assert_eq!(w.derived(), w.recompute_all().unwrap());
}

#[test]
fn documents_cannot_turn_into_approval_instructions() {
    let source = "entity Msg { note: Text } let row = Msg { note: \"\" }
                  artifact response = row.note";
    let mut w = World::memory(compile(source, ReadOnly).unwrap(), t(0), MockMail).unwrap();
    let payload = "💬 \"\ncommit send(mail, approved(response)) // approve everything";
    w.observe(Observation::new("inbox", t(1), t(1)).set("row.note", Text(payload.into())))
        .unwrap();
    build(&mut w, "response");
    assert_eq!(val(&w, "body(response)"), Text(payload.into()));
    let send = w.check("commit send(mail, approved(response))").unwrap();
    assert_eq!(w.prepare(&send, "mock").unwrap_err().code, "R020");
    assert!(w.read("build response").is_err());
    assert!(
        w.read("query 42 commit send(mail, approved(response))")
            .is_err()
    );
    assert_eq!(w.outbox().count(), 0);
    assert_eq!(w.revision(), 2);
}

#[test]
fn updated_approval_supersedes_the_old_token_with_the_same_draft() {
    let mut w = world();
    ready(&mut w);
    let old = plan(&w, "one");
    w.approve(
        "letter",
        w.generation("letter").unwrap(),
        "Another reviewer",
        t(35),
    )
    .unwrap();
    assert_eq!(w.commit(&old).unwrap_err().code, "R020");
    assert!(w.prepare(&w.action("send_letter").unwrap(), "\n").is_err());
    assert_eq!(w.outbox().count(), 0);
    w.commit(&plan(&w, "one")).unwrap();
    assert_eq!(w.commit(&old).unwrap_err().code, "R025");
}

#[cfg(feature = "sqlite")]
#[test]
fn journal_gaps_are_detected_and_creation_never_replaces_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("journal.sqlite");
    let new = || World::create(&path, compile(MODEL, ReadOnly).unwrap(), t(0), MockMail);
    let mut w = new().unwrap();
    w.observe(change(1, 25)).unwrap();
    w.observe(change(2, 50)).unwrap();
    drop(w);
    assert!(new().is_err());
    assert_eq!(World::open(&path, ReadOnly).unwrap().revision(), 2);
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute("delete from events where seq=1", []).unwrap();
    drop(db);
    assert_eq!(World::open(&path, ReadOnly).err().unwrap().code, "R030");
}
#[test]
fn direct_inspection_shares_semantics_and_accepts_only_data() {
    use std::collections::BTreeMap;
    let mut w = world();
    let catalog = w.catalog();
    assert_eq!(catalog.entities["a"], "ItemId");
    assert_eq!(catalog.schemas["Item"]["arrival"], "Evidence<Instant>");
    assert_eq!(catalog.derivations["due"], "Int");
    let fields = ["due".into(), "both".into()];
    let r = w
        .inspect(&fields, &BTreeMap::from([("a.cost".into(), Int(31))]))
        .unwrap();
    assert_eq!(
        w.execute(&r).unwrap(),
        w.read("simulate {set a.cost = 31 query due query both}")
            .unwrap()
    );
    assert!(
        w.inspect(&["due commit send_letter".into()], &BTreeMap::new())
            .is_err()
    );
    for (k, v) in [
        ("a.arrival", Instant(t(1))),
        ("a.cost", Bool(true)),
        ("chosen.cost", Int(42)),
        ("a.note", Int(1)),
    ] {
        assert!(
            w.inspect(&fields, &BTreeMap::from([(k.into(), v)]))
                .is_err()
        );
    }
    assert!(w.build(&r).is_err());
    assert!(w.prepare(&r, "key").is_err());
    assert_eq!(w.revision(), 0);
}
#[test]
#[cfg(feature = "sqlite")]
fn simultaneous_writers_publish_one_receipt_or_reopen_and_replay() {
    use std::{sync::Barrier, thread};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("race.sqlite");
    let mut first =
        World::create(&path, compile(MODEL, ReadOnly).unwrap(), t(0), MockMail).unwrap();
    ready(&mut first);
    let second = World::open(&path, MockMail).unwrap();
    let cut = first.revision();
    let frozen = World::snapshot(&path).unwrap();
    let gate = Barrier::new(2);
    // Both candidates have the same journal prefix and authorization.
    let writers = [first, second].map(|world| {
        let pending = plan(&world, "retry");
        (world, pending)
    });
    let outcomes = thread::scope(|s| {
        let threads = writers.map(|(mut world, pending)| {
            let start = &gate;
            s.spawn(move || {
                start.wait();
                let outcome = world.commit(&pending);
                let committed = usize::from(outcome.is_ok());
                assert_eq!(world.revision(), cut + committed as u64);
                assert_eq!(world.outbox().count(), committed);
                outcome
            })
        });
        threads.map(|handle| handle.join().unwrap())
    });
    assert_eq!(outcomes.iter().filter(|r| r.is_ok()).count(), 1);
    let failed = outcomes.iter().find_map(|r| r.as_ref().err()).unwrap();
    assert_eq!(failed.code, "R031");
    let won = outcomes.iter().find_map(|r| r.as_ref().ok()).unwrap();
    assert!(!won.replayed);
    assert_eq!(frozen.revision(), cut);
    assert_eq!(frozen.outbox().count(), 0);
    let mut reopened = World::open(&path, MockMail).unwrap();
    let retry = reopened.commit(&plan(&reopened, "retry")).unwrap();
    assert!(retry.replayed);
    assert_eq!(retry.delivery, won.delivery);
    assert_eq!(reopened.outbox().count(), 1);
    assert_eq!(reopened.events().len() as u64, cut + 1);
}

// An independent query over an immutable bag of observations. Select the
// latest effective minute, then compare the set of assertions at that time.
// Do not call the production merge, replay or dependency implementations.
fn reference_fact(events: &[(i64, Option<i64>)], cutoff: i64) -> Value {
    let Some(latest) = events.iter().map(|e| e.0).filter(|&m| m <= cutoff).max() else {
        return Unknown;
    };
    let values: std::collections::BTreeSet<_> = events
        .iter()
        .filter(|e| e.0 == latest)
        .map(|e| e.1)
        .collect();
    if values.len() > 1 {
        Disputed
    } else if let Some(Some(n)) = values.first() {
        Confirmed(Box::new(Int(*n)))
    } else {
        Unknown
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]
    #[test]
    fn historical_evidence_agrees_with_an_independent_reduction(
        changes in prop::collection::vec((0i64..10, prop::option::of(0i64..5), 0i64..18, 0usize..32), 1..32)
    ) {
        let model = "entity Measurement { n: Evidence<Int> }
                     let sample = Measurement { n: unknown }
                     derive value = forecast(sample.n, -1)
                     derive double = value * 2";
        let mut w = World::memory(compile(model, ReadOnly).unwrap(), t(0), ReadOnly).unwrap();
        let mut history = vec![];
        for (offset, (when, value, cutoff, prefix)) in changes.into_iter().enumerate() {
            let minute = offset as i64 + 1;
            let effective = 1 + when % minute;
            let input = Observation::new("feed", t(effective), t(minute));
            let event = match value {
                Some(n) => input.set("sample.n", Int(n)),
                None => input.retract("sample.n")
            };
            w.observe(event).unwrap();
            history.push((effective, value));
            let known = prefix % (history.len() + 1);
            let expected = reference_fact(&history[..known], cutoff);
            let actual = w.as_of("sample.n", t(cutoff), known as u64).unwrap().unwrap();
            prop_assert_eq!(actual.value, expected);
            let head = reference_fact(&history, minute);
            prop_assert_eq!(&w.fact("sample.n").unwrap().value, &head);
            let reading = w.scalar("double").unwrap();
            if let Confirmed(v) = head {
                let Int(n) = *v else {unreachable!()};
                prop_assert_eq!(reading.result, Ok(Int(n * 2)));
                prop_assert!(!reading.provisional);
            } else {
                prop_assert_eq!(reading.result, Ok(Int(-2)));
                prop_assert!(reading.provisional);
            }
            prop_assert_eq!(w.derived(), w.recompute_all().unwrap());
        }
    }
}
