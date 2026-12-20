use proptest::prelude::*;
use sevra::{Access::ReadOnly, Moment, World, compile};

fn world(source: &str) -> World {
    let now = Moment::parse("2026-12-18T10:00:00Z").unwrap();
    World::memory(compile(source, ReadOnly).unwrap(), now, ReadOnly).unwrap()
}

#[test]
fn no_rounding_past_nanosecond_precision() {
    assert!(Moment::parse("2026-12-18T10:00:00.00000000001Z").is_err());
    assert!(Moment::parse("2026-12-18T10:00:00.00000000000Z").is_ok());
}

#[test]
fn oversized_inputs_output_and_payload_work_fail_closed() {
    assert_eq!(
        compile(&" ".repeat(128 * 1024 + 1), ReadOnly)
            .unwrap_err()
            .code,
        "E090"
    );
    let text = "A".repeat(16_000);
    let mut source = format!("entity R {{ n: Int }} derive large_text = \"{text}\" ");
    for i in 0..1100 {
        source.push_str(&format!("let r{i} = R {{ n:{i} }}\n"));
    }
    let w = world(&source);
    for request in [
        "query R as row select row.n",
        "query R as row select large_text",
        "query count(R as row where large_text == large_text)",
    ] {
        assert_eq!(w.read(request).unwrap_err().code, "R090");
    }
    assert_eq!(w.revision(), 0);
    assert_eq!(
        w.scalar("count(R as row where row.n >= 0)")
            .unwrap()
            .result
            .unwrap(),
        sevra::Value::Int(1100)
    );
}

#[test]
fn overflow_and_missing_calendar_coverage_are_unknown_to_the_caller() {
    let w = world("derive constant = 1");
    for expr in [
        "9223372036854775807 + 1",
        "1 / 0",
        "now() + 9223372036854775807m",
        r#"work_finish(now(), 9h, calendar(time("2026-12-18T09:00:00Z"), time("2026-12-18T17:00:00Z")))"#,
    ] {
        assert!(w.scalar(expr).unwrap().result.is_err());
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(192))]
    #[test]
    fn untrusted_text_does_not_panic(input in prop::collection::vec(any::<char>(),0..512)){
        let s:String=input.into_iter().collect();
        if let Ok(program) = compile(&s, ReadOnly)
        && let Ok(w) = World::memory(program,Moment::parse("2026-12-18T10:00:00Z").unwrap(),ReadOnly) {
            let _ = w.run();
        }
    }
}
