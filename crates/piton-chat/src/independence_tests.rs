//! A failed check keeps open only what it can affect.
//!
//! piton: ImplementationLifecycle.independence
//!
//! The date package has a passing and a failing test, as in the evaluation.
//! The tests run real `cargo` commands offline, without dependencies.

#![cfg(test)]

use serde_json::{json, Value};

use crate::grounding_tests::{outcome, project, Ended};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{request_text, run, spec_agent};

const SPEC: &str = "export anchor DateParsing:\n    description: The parser reads an ISO date.\n\nexport anchor DateFormatting:\n    description: The formatter writes day, month and year.\n";
const PARSE: &str = "pub fn parse_date(text: &str) -> Option<(u32, u32, u32)> {\n    let mut parts = text.split('-').map(|p| p.parse().ok());\n    Some((parts.next()??, parts.next()??, parts.next()??))\n}\n";
const FORMAT: &str = "pub fn format_date(y: u32, m: u32, d: u32) -> String { format!(\"{d}/{m}/{y}\") }\n";
const PARSE_TEST: &str = "#[test]\nfn parses() { assert_eq!(dates::parse::parse_date(\"2026-01-02\"), Some((2026, 1, 2))); }\n";
const FORMAT_TEST: &str = "#[test]\nfn formats() { assert_eq!(dates::format::format_date(2026, 1, 2), \"02.01.2026\"); }\n";

fn both() -> Vec<String> {
    ["DateParsing", "DateFormatting"].map(String::from).to_vec()
}

fn claims() -> Value {
    json!({"groups": [
        {"declarations": ["DateParsing"], "state": "implemented", "explanation": "parse_date reads it.", "files": ["src/parse.rs"]},
        {"declarations": ["DateFormatting"], "state": "implemented", "explanation": "format_date writes it.", "files": ["src/format.rs"]},
    ]})
}

/// One implementation with these files, commands and report. The final
/// message claims that everything is complete.
async fn pass(name: &str, files: &[(&str, &str)], commands: &[&str], claims: Value) -> (Ended, std::path::PathBuf) {
    pass_with(SPEC, name, files, commands, claims).await
}

async fn pass_with(spec: &str, name: &str, files: &[(&str, &str)], commands: &[&str], claims: Value) -> (Ended, std::path::PathBuf) {
    let root = project(name, &[]);
    std::fs::remove_file(root.join("src/main.rs")).unwrap();
    std::fs::write(root.join(".gitignore"), "target\nCargo.lock\n").unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"dates\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n").unwrap();
    let mut steps: Vec<Step> = vec![
        Mock::tool("r", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("s", "edit", write("spec/index.pi", spec)),
        Mock::tool("h", "begin_implementation", json!({})),
    ];
    for (i, (path, text)) in files.iter().enumerate() {
        steps.push(Mock::tool(&format!("e{i}"), "edit", write(path, text)));
    }
    for (i, command) in commands.iter().enumerate() {
        steps.push(Mock::tool(&format!("c{i}"), "run", json!({"command": command})));
    }
    steps.push(Mock::tool("a", "report_implementation", claims));
    steps.extend((0..4).map(|_| Mock::text("DateParsing and DateFormatting are complete. All tests pass.")));
    let (mut agent, mock) = spec_agent(&root, steps);
    let (_, events) = run(&mut agent, "build the dates", Answer::Once).await;
    let texts = mock.requests.lock().unwrap().iter().map(request_text).collect();
    (outcome(&root, &events, texts, &both()), root)
}

const MODULES: (&str, &str) = ("src/lib.rs", "pub mod format;\npub mod parse;\n");
const SEPARATE: &[(&str, &str)] = &[MODULES, ("src/parse.rs", PARSE), ("src/format.rs", FORMAT), ("tests/parsing.rs", PARSE_TEST), ("tests/formatting.rs", FORMAT_TEST)];

/// Separate tests with separate inputs: parsing closes, and formatting
/// stays. Each place that shows the state agrees.
#[tokio::test]
async fn a_separate_failure_keeps_only_its_own_declaration() {
    let (ended, root) = pass("split", SEPARATE, &["cargo test --test parsing", "cargo test --test formatting"], claims()).await;
    assert_eq!((ended.closed, ended.open), (vec!["DateParsing".to_string()], vec!["DateFormatting".to_string()]), "{}", ended.status);
    assert_eq!(ended.status, "implemented DateParsing · a check is outstanding: cargo test --test formatting · 1 of this work outstanding");
    // The report to the author comes from the saved state. The words of the
    // implementer stay apart.
    let report = ended.texts.last().unwrap();
    assert!(report.contains("1 acknowledged in this attempt, 1 of this work outstanding") && report.contains("blocked by the failed check `cargo test --test formatting`"), "{report}");
    assert!(report.contains("its claims, not facts"), "{report}");
    // /outstanding and `piton chat --outstanding`.
    let list = crate::ledger::report(&root).unwrap();
    assert!(list.contains("DateFormatting") && !list.contains("DateParsing"), "{list}");
    // A resumed session, with an earlier outstanding declaration next to a
    // new pass.
    let more = "\nexport anchor DateRange:\n    description: A range has a start and an end.\n";
    let range = json!({"groups": [{"declarations": ["DateRange"], "state": "implemented", "explanation": "DateRange.", "files": ["src/range.rs"]}]});
    let steps = vec![
        Mock::tool("r", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("s", "edit", write("spec/index.pi", &format!("{SPEC}{more}"))),
        Mock::tool("h", "begin_implementation", json!({})),
        Mock::tool("e", "edit", write("src/range.rs", "pub struct DateRange { pub start: u32, pub end: u32 }\n")),
        Mock::tool("a", "report_implementation", range),
        Mock::text("Done."),
        Mock::text("Done."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (_, events) = run(&mut agent, "add ranges", Answer::Once).await;
    let first = request_text(&mock.requests.lock().unwrap()[0]);
    assert!(first.contains("DateFormatting") && !first.contains("DateParsing ("), "the resumed session sees the same work: {first}");
    let ended = outcome(&root, &events, Vec::new(), &["DateParsing", "DateFormatting", "DateRange"].map(String::from));
    assert_eq!(ended.open, ["DateFormatting"], "{}", ended.status);
    assert!(ended.status.starts_with("implemented DateRange") && ended.status.contains("1 other"), "this pass and the earlier work are apart: {}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
}

/// Both modules use one calendar, and its failure reaches both.
#[tokio::test]
async fn a_shared_dependency_keeps_both_open() {
    let files = [
        ("src/lib.rs", "pub mod calendar;\npub mod format;\npub mod parse;\n"),
        ("src/calendar.rs", "pub fn month_days(month: u32) -> u32 { if month == 2 { 28 } else { 31 } }\n"),
        ("src/parse.rs", "use crate::calendar::month_days;\npub fn parse_date(text: &str) -> Option<u32> { text.parse().ok().filter(|d| *d <= month_days(1)) }\n"),
        ("src/format.rs", "pub fn format_date(d: u32) -> String { format!(\"{}/{}\", d, crate::calendar::month_days(4)) }\n"),
        ("tests/parsing.rs", "#[test]\nfn parses() { assert_eq!(dates::parse::parse_date(\"2\"), Some(2)); }\n"),
        ("tests/formatting.rs", "#[test]\nfn formats() { assert_eq!(dates::format::format_date(2), \"2/30\"); }\n"),
    ];
    let (ended, root) = pass("shared", &files, &["cargo test --test parsing", "cargo test --test formatting"], claims()).await;
    assert_eq!(ended.open, both(), "{}", ended.status);
    assert!(ended.texts.last().unwrap().contains("both use src/calendar.rs"), "{}", ended.texts.last().unwrap());
    let _ = std::fs::remove_dir_all(&root);
}

/// A failure of the whole project, and names of tests in one file, show no
/// independence.
#[tokio::test]
async fn an_unknown_reach_keeps_both_open() {
    let (ended, root) = pass("project-wide", SEPARATE, &["cargo test --test parsing", "cargo test --no-fail-fast"], claims()).await;
    assert_eq!(ended.open, both(), "{}", ended.status);
    assert!(ended.texts.last().unwrap().contains("it runs the tests of the whole project"), "{}", ended.texts.last().unwrap());
    let _ = std::fs::remove_dir_all(&root);
    let one = format!("{}{}", PARSE_TEST, FORMAT_TEST);
    let files = [MODULES, ("src/parse.rs", PARSE), ("src/format.rs", FORMAT), ("tests/dates.rs", one.as_str())];
    let (ended, root) = pass("one-file", &files, &["cargo test --test dates parses", "cargo test --test dates formats"], claims()).await;
    assert_eq!(ended.open, both(), "only the names of the tests differ: {}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
    // The test does not build, so nothing ran.
    let broken = [MODULES, ("src/parse.rs", PARSE), ("src/format.rs", FORMAT), ("tests/parsing.rs", PARSE_TEST), ("tests/formatting.rs", "#[test]\nfn formats() { missing(); }\n")];
    let (ended, root) = pass("no-build", &broken, &["cargo test --test parsing", "cargo test --test formatting"], claims()).await;
    assert_eq!(ended.open, both(), "{}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
}

/// A declaration that refers to the failed one waits for it. A stale failure
/// and the word of the worker count as before.
#[tokio::test]
async fn existing_rules_stay() {
    let refers = SPEC.replace("reads an ISO date", "reads what @{DateFormatting} writes");
    let (ended, root) = pass_with(&refers, "refers", SEPARATE, &["cargo test --test parsing", "cargo test --test formatting"], claims()).await;
    assert_eq!(ended.open, both(), "{}", ended.status);
    assert!(ended.texts.last().unwrap().contains("it refers to DateFormatting"), "{}", ended.texts.last().unwrap());
    let _ = std::fs::remove_dir_all(&root);
    // The failure is older than a correction of another file: the earlier
    // result is stale, and the failure still counts.
    let (ended, root) = pass("stale", SEPARATE, &["cargo test --test formatting", "echo '// later' >> src/format.rs"], claims()).await;
    assert_eq!(ended.open, ["DateFormatting"], "a later change does not settle the failure: {}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
    // A claim that stays open by the word of the worker stays open.
    let open = json!({"groups": [
        {"declarations": ["DateParsing"], "state": "implemented", "explanation": "parse_date reads it.", "files": ["src/parse.rs"]},
        {"declarations": ["DateFormatting"], "state": "open", "explanation": "The test fails: expected 02.01.2026."},
    ]});
    let (ended, root) = pass("split-open", SEPARATE, &["cargo test --test parsing", "cargo test --test formatting"], open).await;
    assert_eq!(ended.closed, ["DateParsing"], "{}", ended.status);
    assert!(ended.texts.last().unwrap().contains("expected 02.01.2026"), "the reason of the worker stays");
    let _ = std::fs::remove_dir_all(&root);
}
