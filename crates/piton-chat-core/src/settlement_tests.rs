//! Offline replay of the failed check of the PHASE run, with controls.
//!
//! piton: ExecutionReliability.checks
//!
//! The commands have the shapes of the recorded run: a script writes the
//! source and the same command line runs a filtered test. They run here in a
//! small package without dependencies. No recorded command runs.

#![cfg(test)]

use serde_json::{json, Value};

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::mock::Mock;
use crate::renewal_tests::{pondering, renewal_messages, write};
use crate::tests::{request_text, run, spec_agent, spec_project};

const SPEC: &str = "export anchor Export:\n    description: The export of a composition.\n\nexport anchor History:\n    description: The undo history.\n";

const SOURCE: &str = "// piton: Export\npub fn export() -> &'static str { \"<?xml?><svg\" }\n// piton: History\npub fn depth() -> usize { 2 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn svg_export() { assert!(super::export().contains(\"<svg\")); }\n    #[test]\n    fn history_depth() { assert_eq!(super::depth(), 2); }\n}\n";

fn package(name: &str) -> std::path::PathBuf {
    let root = spec_project(name);
    std::fs::remove_file(root.join("src/lib.rs")).unwrap();
    std::fs::write(root.join(".gitignore"), "target\n").unwrap();
    root
}

fn start() -> Vec<crate::provider::mock::Step> {
    vec![
        Mock::tool("s1", "edit", write("spec/app.pi", SPEC)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("e0", "edit", write("Cargo.toml", "[package]\nname = \"replay\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n")),
        Mock::tool("e1", "edit", write("src/lib.rs", SOURCE)),
    ]
}

fn sh(id: &str, command: &str) -> crate::provider::mock::Step {
    Mock::tool(id, "run", json!({"command": command}))
}

/// The status, the ledger event and the end record of the last handoff.
fn end(events: &[AgentEvent], session: &std::path::Path) -> (String, Value, Value) {
    let status = events.iter().rev().find_map(|e| if let AgentEvent::HandoffDone(r) = e { Some(r.status.clone()) } else { None }).expect("a handoff ended");
    let log = std::fs::read_to_string(session).unwrap();
    let detail = |kind: &str| {
        log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).filter(|v| v["kind"] == kind).next_back().map(|v| v["detail"].clone()).unwrap_or(Value::Null)
    };
    (status, detail("ledger"), detail("implementation_end"))
}

async fn replay(name: &str, calls: Vec<crate::provider::mock::Step>, replies: usize) -> (String, Value, Value, Vec<String>, std::path::PathBuf) {
    let root = package(name);
    let mut steps = start();
    steps.extend(calls);
    for i in 0..replies {
        let text = format!("Reply {i}.");
        steps.push(if i == 0 { Mock::done(&text) } else { Mock::text(&text) });
    }
    let (mut agent, mock) = spec_agent(&root, steps);
    let session = crate::continuation_tests::record(&mut agent, &root);
    let (result, events) = run(&mut agent, "build the package", Answer::Once).await;
    assert_eq!(result, TurnEnd::Done);
    let (status, ledger, record) = end(&events, &session);
    let texts: Vec<String> = mock.requests.lock().unwrap().iter().map(request_text).collect();
    if std::env::var_os("PITON_SHOW").is_some() {
        println!("{}", texts.last().map(String::as_str).unwrap_or(""));
        println!("{record:#}");
    }
    (status, ledger, record, texts, root)
}

/// The sequence of r494 to r529: the source writes are in shell commands,
/// a filtered test fails, the next command corrects it and passes the same
/// filter, and the complete suite and the build pass.
#[tokio::test]
async fn the_phase_sequence_settles() {
    let break_it = "sed -i 's/contains(\"<svg\")/starts_with(\"<svg\")/' src/lib.rs\ncargo test svg_export -- --nocapture 2>&1 | grep -E '^test |^error|panicked' | head -5";
    let repair = "sed -i 's/starts_with(\"<svg\")/contains(\"<svg\")/' src/lib.rs\ncargo test svg_export -- --nocapture 2>&1 | sed -n '/running 1 test/,/test result/p' | head -20";
    let (status, ledger, record, texts, root) = replay(
        "settle-phase",
        vec![sh("r522", break_it), sh("r523", repair), sh("r529", "cargo test 2>&1 | grep -E 'test result|^error' | head -10; cargo build 2>&1 | tail -1")],
        2,
    )
    .await;
    assert!(texts.iter().any(|t| t.contains("hid the failure of the check")), "the failure is real");
    assert_eq!(status, "implemented Export, History · checks passed");
    assert_eq!((ledger["acknowledged_count"].as_u64(), ledger["outstanding"].as_u64()), (Some(2), Some(0)));
    assert!(texts.iter().all(|t| !t.contains("the work is not settled")), "no more work is asked for");
    assert!(texts.last().unwrap().contains("2 acknowledged in this attempt, 0 of this work outstanding"));
    assert!(record["totals"]["first_check_ms"].is_u64() && record["totals"]["last_change_ms"].is_u64() && record["totals"]["first_live_process_ms"].is_null());
    let open = crate::ledger::report(&root).unwrap();
    assert!(open.contains("No declaration is outstanding") && open.contains("1 unconfirmed: Board"), "{open}");
    crate::handoff_tests::save("settlement-phase.md", &format!("# Settlement replay\n\nstatus: {status}\nledger: {ledger:#}\n\n{open}\n"));
}

/// A narrow test and a build never settle an independent failure. The
/// counts of the ledger, the status and the report agree.
#[tokio::test]
async fn an_independent_failure_stays() {
    let (status, ledger, _, texts, root) = replay(
        "settle-independent",
        vec![sh("a", "sed -i 's/{ 2 }/{ 3 }/' src/lib.rs; cargo test 2>&1 | tail -5"), sh("b", "cargo test svg_export"), sh("c", "cargo build"), sh("d", "grep -rn depth src | grep -v test")],
        3,
    )
    .await;
    assert_eq!(status, "failed: a check is outstanding: cargo test · 2 of this work outstanding");
    assert_eq!((ledger["acknowledged_count"].as_u64(), ledger["outstanding"].as_u64(), ledger["outstanding_of_work"].as_u64()), (Some(0), Some(2), Some(2)));
    let ask = texts.iter().find(|t| t.contains("the work is not settled")).expect("one request for the smallest check");
    assert!(ask.contains("Run on the current files: `cargo test`."), "{ask}");
    assert!(texts.last().unwrap().contains("Outstanding checks:") && texts.last().unwrap().contains("0 acknowledged in this attempt, 2 of this work outstanding"));
    let open = crate::ledger::report(&root).unwrap();
    assert!(open.contains("2 outstanding"), "{open}");
}

/// A change after a failure makes it stale. The harness asks for the one
/// check, the retry passes, and the work settles without another change.
#[tokio::test]
async fn a_scoped_retry_settles_a_stale_failure() {
    let mut calls = vec![
        sh("a", "sed -i 's/{ 2 }/{ 3 }/' src/lib.rs; cargo test history 2>&1 | tail -5"),
        sh("b", "sed -i 's/{ 3 }/{ 2 }/' src/lib.rs"),
        Mock::text("Finished."),
    ];
    calls.push(sh("c", "cargo test history"));
    let (status, ledger, record, texts, _) = replay("settle-retry", calls, 2).await;
    assert!(texts.iter().any(|t| t.contains("no check that covers it ran after the later changes") && t.contains("`cargo test history`")));
    assert_eq!(status, "implemented Export, History · checks passed");
    assert_eq!(ledger["outstanding"], 0);
    assert_eq!(record["checks"].as_array().unwrap().len(), 2);
}

/// A check before a write in the same command proves nothing about the new
/// files, and the harness asks for a clean check. It runs nothing itself.
#[tokio::test]
async fn a_write_after_the_check_is_stale_evidence() {
    let (status, _, _, texts, root) = replay("settle-mixed", vec![sh("a", "cargo test 2>&1 | tail -2; echo '// end' >> src/lib.rs")], 2).await;
    assert_eq!(status, "implemented Export, History · no check passed after the last change");
    assert!(texts.iter().all(|t| !t.contains("the work is not settled")), "no failure and no unclear check is open");
    assert_eq!(std::fs::read_to_string(root.join("src/lib.rs")).unwrap().matches("// end").count(), 1, "the command ran once");
}

/// A check that the user cancelled proves nothing: it settles no failure, it
/// adds no failure, and a later covering success settles the failure.
#[test]
fn a_cancelled_check_proves_nothing() {
    let mut settlement = crate::checks::Settlement::default();
    let mut done = |command: &str, failed: bool, cancelled: bool, rid: &str, step: usize| {
        settlement.record(&crate::checks::Finished { command, root: "/p", failed, cancelled, output: "", statuses: &[], wrote: false, rid, step });
        (settlement.open().iter().map(|c| c.rid.clone()).collect::<Vec<_>>(), settlement.passed_now())
    };
    assert_eq!(done("cargo build", true, true, "r0", 0), (vec![], false), "a cancelled check is no failure");
    assert_eq!(done("cargo test history", true, false, "r1", 1), (vec!["r1".to_string()], false));
    assert_eq!(done("cargo test", true, true, "r2", 2), (vec!["r1".to_string()], false), "a cancelled check settles nothing");
    assert_eq!(done("cargo test", false, false, "r3", 3), (vec![], true));
}

// piton: ExecutionReliability.optional
/// A capture, a failed text read of it and a program that examines it: the
/// renewed context keeps the capture, and the reader is no active error.
#[tokio::test]
async fn a_valid_capture_survives_a_reader_that_fails() {
    let root = package("settle-capture");
    let mut steps = start();
    steps.push(sh("b", "cargo build"));
    steps.push(sh("k", "printf '\\211PNG\\000\\001\\002' > shot.png"));
    steps.push(Mock::tool("r", "read", json!({"path": "shot.png"})));
    steps.push(sh("p", "python3 - <<'EOF'\n# check distinct colors\nprint(len(open('shot.png','rb').read()))\nEOF"));
    steps.push(sh("g", "grep -rn nothing_like_this src | grep -v test"));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::done("The capture shows the window."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = crate::renewal_tests::agent(&root, steps, "openai", 20_000, 30_000);
    let session = crate::continuation_tests::record(&mut agent, &root);
    let (result, events) = run(&mut agent, "build the package", Answer::Once).await;
    assert_eq!(result, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    let text = renewal_messages(&requests).last().unwrap().clone();
    assert!(text.contains("Last capture: shot.png, after the last change; a program examined it; the model did not see the image"), "{text}");
    assert!(!text.contains("Active error") && !text.contains("Settle the outstanding check"), "{text}");
    assert!(requests.iter().map(request_text).any(|t| t.contains("The capture itself did not fail")));
    let (_, _, record) = end(&events, &session);
    let totals = &record["totals"];
    assert!(totals["renewals"].as_u64().unwrap() >= 1 && totals["first_capture_ms"].is_u64(), "{totals}");
    assert!(totals["first_build_ms"].is_u64() && totals["first_launch_ms"].is_null() && totals["first_live_process_ms"].is_null(), "a build is no launch and no window: {totals}");
}
