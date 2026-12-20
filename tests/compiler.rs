use sevra::{Access, compile};
fn checked(source: &str) -> sevra::Result<sevra::Program> {
    compile(source, Access::MockMail)
}
#[test]
fn whole_assistant_is_checked() {
    compile(
        include_str!("../examples/assistant.world"),
        Access::ReadOnly,
    )
    .unwrap();
}
#[test]
fn paired_static_guarantees() {
    let base = r#"
        entity A { n: Int, arrived: Evidence<Instant> }
        entity B { owner: AId }
        let a = A { n: 1, arrived: unknown }
        let b = B { owner: a }
        derive valid = a.n > 0
        artifact note = show(a.n) when valid
        action deliver = send(mail, approved(note))
    "#;
    for (ok, bad, code) in [
        ("query a.n", "query a.amount", "E006"),
        ("query b.owner == a", "query b.owner == b", "E013"),
        ("query 1 + a.n", "query 1 + true", "E013"),
        ("query valid", "query missing", "E005"),
        (
            "query confirmed(a.arrived)",
            "query a.arrived > now()",
            "E022",
        ),
        ("query require(a.arrived)", "query show(a.arrived)", "E022"),
        ("derive q = 42", "derive q = r derive r = q", "E030"),
        ("let c = B { owner: a }", "let c = B { owner: b }", "E010"),
        ("let c = B { owner: a }", "let c = B {}", "E011"),
        (
            "let c = A { n: 1, arrived: unknown }",
            "let c = A { n: 1, arrived: now() }",
            "E022",
        ),
        (
            "query A as x select x.n",
            "query A as x where x.n select x.id",
            "E010",
        ),
        (
            "simulate { set a.n = 1 }",
            "simulate { set a.n = false }",
            "E010",
        ),
        (
            "simulate { query a.n }",
            "simulate { commit deliver }",
            "E034",
        ),
        (
            "simulate { query valid }",
            "simulate { commit send(mail, approved(note)) }",
            "E034",
        ),
        ("commit deliver", "commit send(mail, note)", "E021"),
        (
            "commit deliver",
            r#"commit send("mail", approved(note))"#,
            "E020",
        ),
        (
            "commit deliver",
            r#"commit send(mail, approved("note"))"#,
            "E021",
        ),
        ("build note", "build valid", "E021"),
        (
            "derive x = true",
            "derive x = confirmed(a.arrived) and approve(note)",
            "E033",
        ),
        ("query 1", "query (1 +", "E002"),
    ] {
        checked(&format!("{base}\n{ok}")).unwrap();
        let err = checked(&format!("{base}\n{bad}")).unwrap_err();
        assert_eq!(err.code, code, "{bad}: {err}");
        assert!(err.location.is_some(), "{err}");
        assert!(!err.suggested_repair.is_empty());
    }
}
#[test]
fn capability_cannot_be_created_with_source() {
    let src = r#"artifact memo = "ok" commit send(mail, approved(memo))"#;
    checked(src).unwrap();
    assert_eq!(compile(src, Access::ReadOnly).unwrap_err().code, "E020");
}
#[test]
fn exact_spans_and_cycle_path() {
    let e = checked("entity A { n: Int }\nlet a = A { n: false }").unwrap_err();
    assert_eq!(
        e.location.unwrap(),
        sevra::Location {
            line: 2,
            column: 16
        }
    );
    assert_eq!(e.expected.as_deref(), Some("Int"));
    assert_eq!(e.actual.as_deref(), Some("Bool"));
    let e = checked("derive a = b derive b = c derive c = a").unwrap_err();
    assert_eq!(e.path, ["a", "b", "c", "a"]);
}
