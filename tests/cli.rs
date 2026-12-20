#![cfg(feature = "cli")]
use serde_json::Value;
use std::process::Command;

fn invoke(args: &[&str], success: bool) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_sevra-lang"))
        .arg("--json")
        .args(args)
        .output()
        .unwrap();
    assert_eq!(
        out.status.success(),
        success,
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(if success { &out.stdout } else { &out.stderr }).unwrap()
}
#[test]
fn cli_diagnostics_and_persistent_time_travel() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("cli.sqlite");
    let db = path.to_str().unwrap();
    let e = invoke(
        &["check", "--mock-mail", "examples/unapproved.world"],
        false,
    );
    assert_eq!(e["code"], "E021");
    assert!(e["location"]["line"].is_number());
    let init = [
        "init",
        "examples/assistant.world",
        "--db",
        db,
        "--now",
        sevra::assistant::INITIAL,
    ];
    assert_eq!(invoke(&init, true)["revision"], 0);
    assert_eq!(invoke(&init, false)["code"], "R030");
    let result = invoke(&["observe", "--db", db, "examples/delay.json"], true);
    assert_eq!(result["proposals"].as_array().unwrap().len(), 2);
    let then = invoke(
        &["read", "--db", db, "--revision", "0", "query at_risk"],
        true,
    );
    let now = invoke(&["read", "--db", db, "query at_risk"], true);
    assert_eq!(then[0]["reading"]["result"]["Ok"]["value"], false);
    assert_eq!(now[0]["reading"]["result"]["Ok"]["value"], true);
    assert_eq!(
        invoke(&["history", "--db", db], true)["events"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        invoke(&["read", "--db", db, "commit deliver"], false)["code"],
        "E020"
    );
}
#[test]
fn cli_demo_reopens_and_local_suite_agrees() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("demo.sqlite");
    let db = path.to_str().unwrap();
    let demo = invoke(&["demo", "stale-plan", "--offline", "--db", db], true);
    assert_eq!(demo["blocked"]["code"], "R021");
    assert_eq!(demo["outbox"], 1);
    assert_eq!(demo["replay"]["replayed"], true);
    let eval = invoke(
        &[
            "eval",
            "--suite",
            "local",
            "--offline",
            "--seed",
            "42",
            "--jobs",
            "4",
        ],
        true,
    );
    assert_eq!(eval["passed"], 20);
    assert_eq!(eval["inference_calls"], 0);
}
#[test]
fn second_domain_uses_the_same_cli() {
    let sql = invoke(&["run", "examples/inventory.world"], true);
    assert_eq!(sql[0]["rows"][0][0]["value"], "filters");
    assert_eq!(sql[2]["reading"]["provisional"], true);
    assert_eq!(sql[3]["changes"]["proposals"][0], "Review the filter order");
}
