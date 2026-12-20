#![cfg(feature = "cli")]
use serde_json::json;
use sevra::experiment::{
    self, Arm, Completion, Failure, Fixture, Identity, Options, Prompt, Provider, Rates, Stop,
    Usage,
};
use std::fs;

#[test]
fn both_interfaces_exercise_the_same_repair_and_semantic_checks() {
    for arm in [Arm::Direct, Arm::Language] {
        let mut options = Options {
            arm,
            ..Options::default()
        };
        let a = experiment::run(&mut Fixture, &options).unwrap();
        assert_eq!(
            (
                a.first_valid,
                a.first_correct,
                a.repaired,
                a.correct,
                a.calls
            ),
            (5, 5, 1, 6, 7)
        );
        let b = experiment::run(&mut Fixture, &options).unwrap();
        assert_eq!(
            serde_json::to_string(&a).unwrap(),
            serde_json::to_string(&b).unwrap()
        );
        assert_eq!(a.inference_calls, 0);
        assert_eq!(a.cash_spend_usd, Some(0.0));
        assert_eq!(a.usage.total(), 0);
        options.repairs = 0;
        let c = experiment::run(&mut Fixture, &options).unwrap();
        assert_eq!((c.completed, c.correct, c.calls), (6, 5, 6));
        assert!(
            experiment::prompts(arm, 42)
                .iter()
                .all(|p| !p.text.contains("reference")
                    && !p.text.contains("test input")
                    && !p.text.contains("commit deliver"))
        );
    }
}

#[derive(Default)]
struct Meter {
    calls: usize,
    fail: Option<Failure>,
    unknown: bool,
    program: Option<&'static str>,
}
impl Provider for Meter {
    fn identity(&self) -> Identity {
        Identity {
            provider: "test double".into(),
            model: "meter".into(),
            effort: "fixed".into(),
            client: "test".into(),
        }
    }
    fn generate(&mut self, prompt: &Prompt) -> Completion {
        self.calls += 1;
        let result = if let Some(failure) = self.fail {
            Err(failure)
        } else if let Some(program) = self.program {
            Ok(json!({"program":program}))
        } else {
            Fixture.generate(prompt).result
        };
        Completion {
            result,
            usage: (!self.unknown).then_some(Usage {
                input_tokens: 200,
                cached_input_tokens: 100,
                output_tokens: 50,
                reasoning_output_tokens: 10,
            }),
        }
    }
}

#[test]
fn no_blind_retry_and_no_double_charge_on_resume() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("study.jsonl");
    let mut meter = Meter::default();
    assert!(experiment::run(&mut meter, &Options::default()).is_err());
    assert_eq!(meter.calls, 0);
    let mut options = Options {
        checkpoint: Some(path.clone()),
        max_calls: 2,
        rates: Some(Rates(2., 1., 6.)),
        ..Options::default()
    };
    let a = experiment::run(&mut meter, &options).unwrap();
    assert_eq!(a.stop, Stop::Calls);
    assert_eq!(meter.calls, 2);
    assert_eq!(a.usage.total(), 500);
    assert_eq!(a.api_equivalent_usd, Some(0.0012));
    assert_eq!(a.cash_spend_usd, None);
    assert_eq!(a.subscription_allowance_used, None);
    options.max_calls = 12;
    options.resume = true;
    let b = experiment::run(&mut meter, &options).unwrap();
    assert_eq!(b.cached_calls, 2);
    assert_eq!(meter.calls, 7);
    assert_eq!(b.usage.total(), 1750);
    assert_eq!(b.correct, 6);
    let c = experiment::run(&mut meter, &options).unwrap();
    assert_eq!(meter.calls, 7);
    assert_eq!(c.cached_calls, 7);
    assert_eq!(b.usage, c.usage);
    options.arm = Arm::Direct;
    assert!(experiment::run(&mut meter, &options).is_err());
    options.arm = Arm::Language;
    let data = fs::read_to_string(&path).unwrap();
    let mut records = data.lines().collect::<Vec<_>>();
    records.pop();
    fs::write(&path, records.join("\n") + "\n").unwrap();
    assert!(experiment::run(&mut meter, &options).is_err());
    assert_eq!(meter.calls, 7);
}

#[test]
fn stops_after_tokens_errors_or_missing_counters_and_counts_failed_calls() {
    let dir = tempfile::tempdir().unwrap();
    for (idx, stop) in [
        Stop::Tokens,
        Stop::Provider(Failure::Quota),
        Stop::UnknownUsage,
        Stop::Provider(Failure::Timeout),
    ]
    .into_iter()
    .enumerate()
    {
        let mut meter = Meter {
            fail: if let Stop::Provider(kind) = stop {
                Some(kind)
            } else {
                None
            },
            unknown: stop == Stop::UnknownUsage,
            ..Default::default()
        };
        let options = Options {
            stop_tokens: 100,
            checkpoint: Some(dir.path().join(format!("{idx}.jsonl"))),
            ..Default::default()
        };
        let report = experiment::run(&mut meter, &options).unwrap();
        assert_eq!(report.stop, stop);
        assert_eq!(meter.calls, 1);
        assert_eq!(report.inference_calls, 1);
        assert_eq!(report.usage.total(), if meter.unknown { 0 } else { 250 });
        assert_eq!(report.unknown_usage_calls, usize::from(meter.unknown));
    }
}
#[test]
fn proposals_cannot_escalate_effects_and_semantic_errors_receive_no_gold_feedback() {
    let dir = tempfile::tempdir().unwrap();
    for (idx, program) in ["commit deliver", "query true query false query false"]
        .into_iter()
        .enumerate()
    {
        let options = Options {
            checkpoint: Some(dir.path().join(format!("{idx}.jsonl"))),
            limit: 1,
            repairs: 2,
            ..Default::default()
        };
        let mut meter = Meter {
            program: Some(program),
            ..Default::default()
        };
        let a = experiment::run(&mut meter, &options).unwrap();
        assert_eq!(a.correct, 0);
        if idx == 0 {
            assert_eq!(meter.calls, 3);
            assert_eq!(a.first_valid, 0);
            assert_eq!(a.attempts[0].diagnostic.as_ref().unwrap()["code"], "E020");
        } else {
            assert_eq!(meter.calls, 1);
            assert_eq!(a.first_valid, 1);
            assert!(a.attempts[0].diagnostic.is_none());
        }
    }
}

#[test]
fn live_study_without_opt_in_stops_before_invoking_a_provider() {
    let proc = std::process::Command::new(env!("CARGO_BIN_EXE_sevra-lang"))
        .args(["study", "--provider", "codex-chatgpt"])
        .output()
        .unwrap();
    assert!(!proc.status.success());
    assert!(
        String::from_utf8(proc.stderr)
            .unwrap()
            .contains("--allow-subscription-usage")
    );
}
