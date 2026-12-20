#![cfg(feature = "cli")]
use sevra::evaluation::{Options, run};

#[test]
fn resumable_deterministic_benchmark() {
    let dir = tempfile::tempdir().unwrap();
    let mut args = Options {
        seed: 42,
        jobs: 2,
        limit: 7,
        checkpoint: Some(dir.path().join("out.jsonl")),
        resume: false,
    };
    assert_eq!(run(&args).unwrap().total, 7);
    assert!(run(&args).is_err());
    args.limit = 20;
    args.resume = true;
    let report = run(&args).unwrap();
    assert_eq!(report.passed, 20);
    assert_eq!(report.expected_sends, 6);
    assert_eq!(report.expected_blocks, 14);
    assert!(report.fresh_only_correct < report.sql_correct);
    assert_eq!(report, run(&Options::default()).unwrap());
    args.seed = 89;
    assert!(run(&args).is_err());
}
#[test]
fn benchmark_enforces_limits() {
    assert!(
        run(&Options {
            limit: 21,
            ..Options::default()
        })
        .is_err()
    );
    assert!(
        run(&Options {
            jobs: 0,
            ..Options::default()
        })
        .is_err()
    );
    assert!(sevra::evaluation::performance::run(0).is_err());
}
