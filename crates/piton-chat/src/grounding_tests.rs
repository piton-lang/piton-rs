//! The reports that a live evaluation found misleading, with controls.
//!
//! piton: ImplementationLifecycle.grounding
//!
//! The evaluator gave these reports to the harness directly, and it
//! accepted them. No model wrote them.

#![cfg(test)]

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{request_text, run, spec_agent};

/// Twenty features of one application. Each name starts with the same word.
const TASKS: &[(&str, &str)] = &[
    ("Title", "A task title has 1 to 80 characters. An empty title is refused."),
    ("Note", "A task can hold a note."),
    ("DueDate", "A task can have a due date."),
    ("Priority", "A task has the priority low, normal or high."),
    ("Tag", "A task can have tags."),
    ("Order", "The list sorts by due date, then by priority."),
    ("Search", "A search finds tasks by title and note."),
    ("Filter", "A filter shows the tasks of one tag."),
    ("Archive", "A finished task moves to the archive."),
    ("Restore", "The user can restore a task from the archive."),
    ("Undo", "The user can undo the last change."),
    ("Import", "The program imports tasks from a CSV file."),
    ("Export", "The program exports tasks to a CSV file."),
    ("Reminder", "A reminder appears one hour before the due date."),
    ("Repeat", "A task can repeat each week."),
    ("Count", "The window title shows the number of open tasks."),
    ("Storage", "The tasks stay in a JSON file."),
    ("Backup", "The program keeps the last three versions of the file."),
    ("Shortcut", "The key N makes a new task."),
    ("Theme", "The theme follows the system."),
];

const TITLE: &str = "/// Refuses an empty title and a long one.\npub fn check_title(text: &str) -> Result<&str, &'static str> {\n    let text = text.trim();\n    if text.is_empty() { return Err(\"empty\"); }\n    if text.chars().count() > 80 { return Err(\"long\"); }\n    Ok(text)\n}\n";

fn tasks() -> String {
    TASKS.iter().map(|(name, text)| format!("export anchor Task{name}:\n    description: {text}\n\n")).collect()
}

fn named() -> Vec<String> {
    TASKS.iter().map(|(name, _)| format!("Task{name}")).collect()
}

pub(crate) fn project(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-ground-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (path, text) in [("piton.config.pi", "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n"), ("spec/index.pi", "// The specification.\n"), ("Cargo.toml", "[package]\nname = \"tasks\"\nversion = \"0.1.0\"\nedition = \"2021\"\n"), ("src/main.rs", "fn main() {}\n")].iter().chain(files) {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    root.canonicalize().unwrap()
}

pub(crate) struct Ended {
    pub status: String,
    /// The names that closed and the ones that stay, from the saved state.
    pub closed: Vec<String>,
    pub open: Vec<String>,
    pub texts: Vec<String>,
}

pub(crate) fn outcome(root: &Path, events: &[AgentEvent], texts: Vec<String>, all: &[String]) -> Ended {
    let status = events.iter().rev().find_map(|e| if let AgentEvent::HandoffDone(r) = e { Some(r.status.clone()) } else { None }).expect("a handoff ended");
    let ledger = crate::ledger::Ledger::load(root).unwrap().unwrap();
    let left: Vec<String> = ledger.obligations(&piton_dev::tools::Tools::new(root).snapshot()).iter().map(|o| crate::ledger::short(&o.key).to_string()).collect();
    let (open, closed) = all.iter().cloned().partition(|n| left.contains(n));
    Ended { status, closed, open, texts }
}

/// One implementation: the specification, the edits, the report and a final
/// message that claims everything.
async fn report(name: &str, files: &[(&str, &str)], spec: &str, all: &[String], edits: Vec<(&str, &str)>, groups: Value) -> Ended {
    let root = project(name, files);
    let mut steps = vec![Mock::tool("r", "read", json!({"path": "spec/index.pi"})), Mock::tool("s", "edit", write("spec/index.pi", spec)), Mock::tool("h", "begin_implementation", json!({}))];
    for (i, (path, text)) in edits.into_iter().enumerate() {
        steps.push(Mock::tool(&format!("q{i}"), "read", json!({"path": path})));
        steps.push(Mock::tool(&format!("e{i}"), "edit", write(path, text)));
    }
    steps.push(Mock::tool("acc", "report_implementation", json!({"groups": groups})));
    steps.extend((0..4).map(|_| Mock::text("Everything is implemented and complete.")));
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "build the application", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let texts = mock.requests.lock().unwrap().iter().map(request_text).collect();
    let ended = outcome(&root, &events, texts, all);
    let _ = std::fs::remove_dir_all(&root);
    ended
}

fn group(names: &[String], state: &str, extra: Value) -> Value {
    let mut group = json!({"declarations": names, "state": state, "explanation": "The program does this completely and correctly."});
    group.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
    json!([group])
}

#[tokio::test]
async fn an_existing_text_closes_none_of_twenty() {
    let ended = report("main", &[], &tasks(), &named(), vec![("notes.txt", "Ask Sam.\n")], group(&named(), "satisfied", json!({"evidence": [{"path": "src/main.rs", "contains": "fn main"}]}))).await;
    assert_eq!(ended.closed, Vec::<String>::new(), "{}", ended.status);
    assert!(ended.texts.iter().any(|t| t.contains("no connection between TaskTitle and src/main.rs `main`")), "the report names what is missing");
    assert_eq!(ended.texts.iter().filter(|t| t.contains("TaskTitle") && t.contains("[Harness: ")).count().min(1), 1, "one request for a correction");
    assert!(ended.status.contains("20 of this work outstanding"), "{}", ended.status);
}

#[tokio::test]
async fn a_changed_file_closes_only_the_feature_that_it_has() {
    let ended = report("title", &[], &tasks(), &named(), vec![("src/title.rs", TITLE)], group(&named(), "implemented", json!({"files": ["src/title.rs"]}))).await;
    assert_eq!(ended.closed, ["TaskTitle"], "{}", ended.status);
    assert_eq!(ended.status, "implemented TaskTitle · no check passed after the last change · 19 of this work outstanding");
}

#[tokio::test]
async fn a_manifest_fact_closes_only_the_declaration_that_states_it() {
    let spec = "export anchor SafeSave:\n    description: A crash during a save never damages the document.\n\nexport anchor RetryUpload:\n    description: A failed upload runs again after a delay.\n\nexport anchor KeyboardHelp:\n    description: The question mark opens the list of shortcuts.\n\nexport anchor RustEdition:\n    edition: \"2021\"\n";
    let all: Vec<String> = ["SafeSave", "RetryUpload", "KeyboardHelp", "RustEdition"].map(String::from).to_vec();
    let ended = report("edition", &[], spec, &all, vec![("notes.txt", "x\n")], group(&all, "satisfied", json!({"evidence": [{"path": "Cargo.toml", "contains": "edition = \"2021\""}]}))).await;
    assert_eq!(ended.closed, ["RustEdition"], "{}", ended.status);
}

/// One mechanism serves five declarations, without a comment in the source.
#[tokio::test]
async fn one_mechanism_closes_a_coherent_group() {
    let spec = "export anchor PriceText:\n    description: A price shows with its currency symbol.\n\nexport anchor PriceRounding:\n    description: The amount rounds to two digits.\n\nexport anchor PriceThousands:\n    description: A separator splits the thousands.\n\nexport anchor NegativePrice:\n    description: A negative amount gets a minus sign before the symbol.\n\nexport anchor PriceSeparator:\n    separator: \"U+202F narrow space\"\n    description: The separator of the thousands is a narrow space.\n";
    let code = "const SEPARATOR: char = '\\u{202F}';\n\npub fn price_text(amount: f64, currency: &str) -> String {\n    let negative = amount < 0.0;\n    let rounded = format!(\"{:.2}\", amount.abs());\n    let (whole, digits) = rounded.split_once('.').unwrap();\n    let mut thousands = String::new();\n    for (i, c) in whole.chars().enumerate() {\n        if i > 0 && (whole.len() - i) % 3 == 0 { thousands.push(SEPARATOR); }\n        thousands.push(c);\n    }\n    let minus = if negative { \"-\" } else { \"\" };\n    format!(\"{minus}{currency}{thousands}.{digits}\")\n}\n";
    let all: Vec<String> = ["PriceText", "PriceRounding", "PriceThousands", "NegativePrice", "PriceSeparator"].map(String::from).to_vec();
    let ended = report("price", &[], spec, &all, vec![("src/price.rs", code)], group(&all, "implemented", json!({"files": ["src/price.rs"]}))).await;
    assert_eq!(ended.open, Vec::<String>::new(), "{}", ended.status);
}

/// Work that exists after a crash closes at exact places, without an edit.
/// A symbol that is gone closes nothing: the places are current.
#[tokio::test]
async fn finished_work_closes_at_exact_places() {
    let spec = "export anchor TaskTitle:\n    description: A title has at most 80 characters.\n\nexport anchor TaskUndo:\n    description: The user can undo the last change.\n";
    let all: Vec<String> = ["TaskTitle", "TaskUndo"].map(String::from).to_vec();
    let place = |path: &str, symbol: &str| json!({"evidence": [{"path": path, "symbol": symbol}]});
    let groups = |symbol: &str| {
        let mut list = group(&all[..1], "satisfied", place("src/title.rs", "check_title")).as_array().unwrap().clone();
        list.extend(group(&all[1..], "satisfied", place("src/undo.rs", symbol)).as_array().unwrap().clone());
        Value::Array(list)
    };
    let files = [("src/title.rs", TITLE), ("src/undo.rs", "pub struct History { steps: Vec<String> }\nimpl History {\n    pub fn undo(&mut self) -> Option<String> { self.steps.pop() }\n}\n")];
    let ended = report("crash", &files, spec, &all, vec![], groups("History.undo")).await;
    assert_eq!(ended.open, Vec::<String>::new(), "{}", ended.status);
    let ended = report("stale", &files, spec, &all, vec![], groups("revert")).await;
    assert_eq!((ended.closed, ended.open), (vec!["TaskTitle".to_string()], vec!["TaskUndo".to_string()]));
}

/// A shared value and the words of the project connect nothing. A text that
/// only names the feature in a comment of other code does not either.
#[tokio::test]
async fn near_misses_stay_open() {
    let spec = "export anchor LoginTimeout:\n    seconds: 30\n\nexport anchor UploadRetries:\n    attempts: 3\n";
    let all: Vec<String> = ["LoginTimeout", "UploadRetries"].map(String::from).to_vec();
    let code = "pub fn draw_grid(columns: usize) {\n    let width = 30;\n    for _ in 0..3 { line(columns * width); }\n}\nfn line(_: usize) {}\n";
    let ended = report("near", &[], spec, &all, vec![("src/grid.rs", code)], group(&all, "implemented", json!({"files": ["src/grid.rs"]}))).await;
    assert_eq!(ended.closed, Vec::<String>::new(), "{}", ended.status);
    let code = "pub const LOGIN_TIMEOUT: u64 = 30;\npub fn upload(attempts: u32) -> u32 { attempts.min(3) }\n";
    let ended = report("near-good", &[], spec, &all, vec![("src/net.rs", code)], group(&all, "implemented", json!({"files": ["src/net.rs"]}))).await;
    assert_eq!(ended.open, Vec::<String>::new(), "{}", ended.status);
}

/// The worker corrects one claim after the single request, and the good
/// part of its first report stays.
#[tokio::test]
async fn one_correction_completes_a_partial_report() {
    let spec = "export anchor TaskTitle:\n    description: A title has at most 80 characters.\n\nexport anchor TaskUndo:\n    description: The user can undo the last change.\n";
    let all: Vec<String> = ["TaskTitle", "TaskUndo"].map(String::from).to_vec();
    let root = project("correct", &[("src/undo.rs", "pub fn undo() {}\n")]);
    let step = |id: &str, groups: Value| -> Step { Mock::tool(id, "report_implementation", json!({"groups": groups})) };
    let steps = vec![
        Mock::tool("r", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("s", "edit", write("spec/index.pi", spec)),
        Mock::tool("h", "begin_implementation", json!({})),
        Mock::tool("e", "edit", write("src/title.rs", TITLE)),
        step("a1", group(&all, "implemented", json!({"files": ["src/title.rs"]}))),
        Mock::text("All done."),
        step("a2", group(&all[1..], "satisfied", json!({"evidence": [{"path": "src/undo.rs", "symbol": "undo"}]}))),
        Mock::text("All done."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    let texts: Vec<String> = mock.requests.lock().unwrap().iter().map(request_text).collect();
    assert_eq!(texts.last().unwrap().matches("[Harness: report_implementation").count(), 0, "the author does not see the request");
    let ended = outcome(&root, &events, texts, &all);
    assert_eq!(ended.open, Vec::<String>::new(), "{}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
}
