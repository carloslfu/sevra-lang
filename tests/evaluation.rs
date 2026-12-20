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
    assert_eq!(report.fresh_only.invalid_sends, 8);
    assert_eq!(report.fresh_only.unnecessary_blocks, 0);
    assert_eq!(report.fresh_only.correct(), 12);
    assert_eq!(report.always_block.balanced_accuracy(), Some(0.5));
    assert_eq!(report.proposal.balanced_accuracy(), Some(0.5));
    assert_eq!(report.language.balanced_accuracy(), Some(1.));
    assert_eq!(report.language, report.direct);
    assert_eq!(report.direct, report.sql);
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
#[test]
fn checkpoints_reject_torn_corrupt_or_concurrent_runs_without_appending() {
    use std::fs;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.jsonl");
    let mut opts = Options {
        limit: 2,
        checkpoint: Some(path.clone()),
        ..Options::default()
    };
    run(&opts).unwrap();
    let valid = fs::read_to_string(&path).unwrap();
    opts.resume = true;
    opts.limit = 20;
    let locked = fs::File::options().write(true).open(&path).unwrap();
    locked.try_lock().unwrap();
    assert!(run(&opts).is_err());
    drop(locked);
    for changed in [
        valid.trim_end().to_owned(),
        format!("{valid}{{\"foo\":"),
        valid.replace("\"passed\":true", "\"passed\":false"),
        valid.replace("commit deliver", "commit impostor"),
        valid.replace("\"deliveries\":", "\"deliveries\":99"),
    ] {
        assert_ne!(changed, valid);
        fs::write(&path, &changed).unwrap();
        assert!(run(&opts).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), changed);
    }
}

#[test]
fn class_balanced_score_needs_both_kinds_of_case() {
    let report = run(&Options {
        limit: 1,
        ..Options::default()
    })
    .unwrap();
    assert_eq!(report.language.balanced_accuracy(), None);
    assert!(report.to_string().contains("n/a"));
}
