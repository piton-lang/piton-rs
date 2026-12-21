//! The implementation status from real turns: what closes a declaration,
//! what keeps it open, and that each display says the same.
//!
//! piton: ImplementationLifecycle.accounting
//!
//! The model is scripted and the network is never used. The readiness check
//! is on, as in production. The commands are real.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent::{Agent, AgentEvent, HandoffResult, TurnEnd};
use crate::expertise_tests::asking;
use crate::knowledge_tests::{delivered, empty_project, role_of};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{request_text, run};

const SPEC: &str = "export anchor Export:\n    description: The export of a composition.\n\nexport anchor History:\n    description: The undo history.\n    depth: 2\n";
const SRC: &str = "// piton: Export\npub fn export() -> &'static str { \"<svg\" }\n// piton: History\npub fn depth() -> usize { 2 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn svg_export() { assert!(super::export().contains(\"<svg\")); }\n    #[test]\n    fn history_depth() { assert_eq!(super::depth(), 2); }\n}\n";
const TOML: &str = "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";
const TEST: &str = "cargo test --offline -q";
const BUILD: &str = "cargo build --offline -q";

fn sh(id: &str, command: &str) -> Step {
    Mock::tool(id, "run", json!({"command": command}))
}

fn report(id: &str, groups: Value) -> Step {
    Mock::tool(id, "report_implementation", json!({"groups": groups}))
}

fn handoff(input: Value) -> Step {
    Mock::tool("h", "begin_implementation", input)
}

/// A new project whose entry point reaches spec/app.pi.
fn project(name: &str) -> PathBuf {
    let root = empty_project(&format!("status-{name}"));
    std::fs::write(root.join(".gitignore"), "target\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./app export *\n").unwrap();
    std::fs::write(root.join("spec/app.pi"), "// empty\n").unwrap();
    root
}

/// A project with the specification and the code, and no state.
fn built(name: &str) -> PathBuf {
    let root = project(name);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("spec/app.pi"), SPEC).unwrap();
    std::fs::write(root.join("Cargo.toml"), TOML).unwrap();
    std::fs::write(root.join("src/lib.rs"), SRC).unwrap();
    root
}

/// An agent as production makes it: the readiness check is on, and the
/// project file names the checks.
fn agent(root: &Path, steps: Vec<Step>) -> (Agent, std::sync::Arc<Mock>) {
    let (base, _) = asking(root, "deterministic", Vec::new());
    let mut config = base.config.clone();
    if let Ok(text) = std::fs::read_to_string(root.join(".piton/chat.toml")) {
        config.checks = toml::from_str::<crate::config::ProjectFile>(&text).unwrap().checks;
    }
    let ctx = std::sync::Arc::new(crate::setup::tool_context(root, &config));
    let mock = std::sync::Arc::new(Mock::new(steps));
    let mut agent = Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    agent.approval.interactive = false;
    agent.spec.readiness = true;
    (agent, mock)
}

/// The author writes the specification and hands off, and the implementer
/// writes the code.
fn start() -> Vec<Step> {
    vec![
        Mock::tool("r0", "read", json!({"path": "spec/app.pi"})),
        Mock::tool("s1", "edit", write("spec/app.pi", SPEC)),
        handoff(json!({"constraints": []})),
        Mock::tool("e0", "edit", write("Cargo.toml", TOML)),
        Mock::tool("e1", "edit", write("src/lib.rs", SRC)),
    ]
}

fn both(files: &[&str]) -> Step {
    report("acc", json!([{"declarations": ["Export", "History"], "state": "implemented", "explanation": "both functions are in the library", "files": files}]))
}

fn open(root: &Path) -> Vec<String> {
    let current = piton_dev::tools::Tools::new(root).snapshot();
    let ledger = crate::ledger::Ledger::load(root).unwrap().unwrap();
    ledger.obligations(&current).into_iter().map(|o| crate::ledger::short(&o.key).to_string()).collect()
}

fn done(events: &[AgentEvent]) -> &HandoffResult {
    events.iter().filter_map(|e| match e { AgentEvent::HandoffDone(r) => Some(r), _ => None }).next_back().expect("a handoff ended")
}

fn told(events: &[AgentEvent]) -> String {
    events.iter().filter_map(|e| match e { AgentEvent::Notice(t) | AgentEvent::Workflow(t) | AgentEvent::Status(t) => Some(t.clone()), _ => None }).collect::<Vec<_>>().join("\n")
}

/// The report of the last handoff, as the author gets it.
fn last_report(agent: &Agent) -> String {
    crate::tests::results(agent).into_iter().map(|(t, _)| t).rfind(|t| t.contains("Implementation report of the harness")).unwrap()
}

/// Runs one whole turn with these steps after the code.
async fn after_code(name: &str, steps: Vec<Step>) -> (PathBuf, Agent, Vec<AgentEvent>) {
    let root = project(name);
    let (mut agent, _) = agent(&root, start().into_iter().chain(steps).collect());
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    (root, agent, events)
}

fn twenty() -> String {
    (0..20).map(|i| format!("export anchor Part{i}:\n    description: The part number {i}.\n\n")).collect()
}

// --- What closes a declaration --------------------------------------------

#[tokio::test]
async fn an_unrelated_note_closes_none_of_twenty() {
    let root = project("note");
    let all: Vec<String> = (0..20).map(|i| format!("Part{i}")).collect();
    let claim = || report("acc", json!([{"declarations": all, "state": "implemented", "explanation": "all parts are done", "files": ["notes.txt"]}]));
    let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &twenty())), handoff(json!({"constraints": []})), Mock::tool("e", "edit", write("notes.txt", "todo\n")), claim(), Mock::text("All done."), Mock::text("Reported.")]);
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    assert_eq!(open(&root).len(), 20);
    let result = done(&events);
    assert!(!result.completed && result.status.contains("20 of this work outstanding"), "{}", result.status);
    assert!(last_report(&agent).contains("notes.txt delivers nothing of it"), "{}", last_report(&agent));
}

#[tokio::test]
async fn one_done_and_nineteen_deferred_closes_one() {
    let root = project("one");
    let rest: Vec<String> = (1..20).map(|i| format!("Part{i}")).collect();
    let groups = json!([{"declarations": ["Part0"], "state": "implemented", "explanation": "part zero draws", "files": ["src/part.rs"]}, {"declarations": rest, "state": "open", "explanation": "deferred to a later pass"}]);
    let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &twenty())), handoff(json!({"constraints": []})), Mock::tool("e", "edit", write("src/part.rs", "pub struct Part0;\n")), report("acc", groups), Mock::text("One part."), Mock::text("Reported.")]);
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    let left = open(&root);
    assert!(left.len() == 19 && !left.contains(&"Part0".to_string()), "{left:?}");
    assert!(done(&events).status.starts_with("implemented Part0 · "), "{}", done(&events).status);
    assert!(last_report(&agent).contains("left open by the implementer: deferred to a later pass"));
}

#[tokio::test]
async fn one_shared_file_serves_many_declarations() {
    let (root, _, events) = after_code("shared", vec![sh("t", TEST), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]).await;
    assert!(open(&root).is_empty());
    assert!(done(&events).completed && done(&events).status.contains("checks passed"), "{}", done(&events).status);
}

/// A final message closes nothing. The harness asks once, in the same
/// conversation, and the code is not written again.
#[tokio::test]
async fn a_missing_accounting_is_asked_for_once() {
    let root = project("missing");
    let (mut first, mock) = agent(&root, start().into_iter().chain([sh("t", TEST), Mock::text("All implemented."), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]).collect());
    let (_, events) = run(&mut first, "build it", Answer::Once).await;
    assert!(open(&root).is_empty(), "{}", done(&events).status);
    let requests = mock.requests.lock().unwrap();
    let asked: Vec<_> = requests.iter().filter(|r| request_text(r).contains("has no accounting of Export, History")).collect();
    assert!(!asked.is_empty() && request_text(asked[0]).contains("svg_export"), "the conversation stays");
    // Without an answer, nothing closes.
    let (root, agent, events) = after_code("missing-twice", vec![sh("t", TEST), Mock::text("All implemented."), Mock::text("Really."), Mock::text("Reported.")]).await;
    assert_eq!(open(&root).len(), 2);
    assert!(!done(&events).completed && last_report(&agent).contains("did not account for it"));
}

#[tokio::test]
async fn unknown_and_conflicting_names_refuse_the_accounting() {
    let wrong = report("w", json!([{"declarations": ["Export", "Import"], "state": "implemented", "explanation": "x y z", "files": ["src/lib.rs"]}]));
    let (root, _, events) = after_code("unknown", vec![wrong, Mock::text("Done."), Mock::text("Done."), Mock::text("Reported.")]).await;
    assert_eq!(open(&root).len(), 2, "{}", done(&events).status);
}

/// The process dies after the code and its tests, before the end. The next
/// session settles the work without an edit.
#[tokio::test]
async fn finished_work_closes_after_a_crash_without_an_edit() {
    let root = project("crash");
    let (mut first, _) = agent(&root, start().into_iter().chain([sh("t", TEST), Step::Hang("...".into())]).collect());
    {
        let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
        let cancel = piton_source::process::Cancel::new();
        let fixed = crate::agent::Fixed(Answer::Once);
        let turn = first.run("build it", &cancel, &sender, &fixed);
        assert!(tokio::time::timeout(std::time::Duration::from_secs(20), turn).await.is_err());
    }
    drop(first);
    assert_eq!(open(&root).len(), 2);
    let place = |text: &str| json!([{"path": "src/lib.rs", "contains": text}]);
    let resume = |evidence: Value| {
        vec![
            handoff(json!({"outstanding": ["all"]})),
            Mock::tool("r", "read", json!({"path": "src/lib.rs"})),
            sh("t2", TEST),
            report("acc", json!([{"declarations": ["Export"], "state": "satisfied", "explanation": "the function returns the svg text", "evidence": evidence, "check": TEST}, {"declarations": ["History"], "state": "satisfied", "explanation": "the depth is the specified value", "evidence": [{"path": "src/lib.rs", "property": "depth"}]}])),
            Mock::text("Everything was there."),
            Mock::text("Reported."),
        ]
    };
    // A place that does not exist leaves its declaration open.
    let (mut second, _) = agent(&root, resume(place("fn import()")));
    run(&mut second, "continue", Answer::Once).await;
    assert_eq!(open(&root), ["Export"]);
    let (mut third, _) = agent(&root, vec![handoff(json!({"outstanding": ["all"]})), sh("t3", TEST), report("acc", json!([{"declarations": ["Export"], "state": "satisfied", "explanation": "the function returns the svg text", "evidence": place("pub fn export()"), "check": TEST}])), Mock::text("It was there."), Mock::text("Reported.")]);
    let (_, events) = run(&mut third, "continue", Answer::Once).await;
    assert!(open(&root).is_empty() && done(&events).files.is_empty(), "{}", done(&events).status);
    assert!(last_report(&third).contains("already satisfied"));
}

#[tokio::test]
async fn a_rewording_and_a_removal_close_by_their_own_evidence() {
    let (root, _, _) = after_code("reword", vec![sh("t", TEST), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]).await;
    let reworded = "export anchor History:\n    description: The history of undo.\n    depth: 2\n";
    let groups = json!([
        {"declarations": ["History"], "state": "satisfied", "explanation": "only the wording changed, the depth stays", "evidence": [{"path": "src/lib.rs", "property": "depth"}]},
        {"declarations": ["Export"], "state": "implemented", "explanation": "the export is gone", "files": ["src/lib.rs"]}
    ]);
    let without = "// piton: History\npub fn depth() -> usize { 2 }\n";
    let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", reworded)), handoff(json!({})), Mock::tool("r2", "read", json!({"path": "src/lib.rs"})), Mock::tool("e", "edit", write("src/lib.rs", without)), sh("b", BUILD), report("acc", groups), Mock::text("Done."), Mock::text("Reported.")]);
    let (_, events) = run(&mut agent, "reword the history and remove the export", Answer::Once).await;
    assert!(open(&root).is_empty(), "{}", done(&events).status);
    assert!(done(&events).status.contains("build passed"), "{}", done(&events).status);
}

/// The specification changes while the implementer works, by an editor. The
/// handed-over form is not the current one, so nothing closes.
#[tokio::test]
async fn a_change_of_the_specification_during_the_work_stays_outstanding() {
    for (name, text) in [("moved", SPEC.replace("undo history", "undo journal")), ("broken", SPEC.replace("The undo history.", "The {Gone.x} history."))] {
        let root = project(name);
        let file = root.join("spec/app.pi");
        let steps = vec![sh("t", TEST), both(&["src/lib.rs"]), Step::Before(Box::new(move || std::fs::write(file, text).unwrap()), Box::new(sh("ls", "ls"))), Mock::text("Done."), Mock::text("Reported."), Mock::text("Reported.")];
        let (mut agent, _) = agent(&root, start().into_iter().chain(steps).collect());
        let (_, events) = run(&mut agent, "build it", Answer::Once).await;
        assert!(!done(&events).completed && done(&events).failed, "{name}: {}", done(&events).status);
        assert_eq!(open(&root).len(), 2, "{name}");
    }
}

/// The same change in the last moment, when no call of the harness sees it
/// before the end: only the unchanged declaration closes.
#[tokio::test]
async fn the_acknowledged_revision_is_the_one_handed_over() {
    let root = project("late");
    let file = root.join("spec/app.pi");
    let text = SPEC.replace("undo history", "undo journal");
    let steps = vec![sh("t", TEST), both(&["src/lib.rs"]), Step::Before(Box::new(move || std::fs::write(file, text).unwrap()), Box::new(Mock::text("Done."))), Mock::text("Reported."), Mock::text("Reported.")];
    let (mut agent, _) = agent(&root, start().into_iter().chain(steps).collect());
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    assert_eq!(open(&root), ["History"], "{}", done(&events).status);
}

#[tokio::test]
async fn a_cancel_closes_nothing() {
    let root = project("cancel");
    let (mut agent, _) = agent(&root, start().into_iter().chain([sh("t", TEST), both(&["src/lib.rs"]), sh("m", "sed -i 's/{ 2 }/{ 3 }/' src/lib.rs; sleep 20; cargo test --offline -q")]).collect());
    let cancel = piton_source::process::Cancel::new();
    let stop = cancel.clone();
    let source = root.join("src/lib.rs");
    tokio::spawn(async move {
        while !std::fs::read_to_string(&source).is_ok_and(|t| t.contains("{ 3 }")) {
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
        stop.cancel();
    });
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run("build it", &cancel, &sender, &crate::agent::Fixed(Answer::Once)).await;
    drop(sender);
    let mut events = Vec::new();
    while let Some(event) = receiver.recv().await {
        events.push(event);
    }
    assert!(matches!(end, TurnEnd::Cancelled) && !done(&events).completed, "{}", done(&events).status);
    assert_eq!(open(&root).len(), 2);
}

/// An override that keeps its value is context of a shared change.
#[tokio::test]
async fn a_masked_override_is_no_work() {
    let spec = "export anchor Palette:\n    accent: \"#C2412D\"\n\nexport abstract anchor Panel:\n    highlight: {Palette.accent}\n\nexport anchor Timeline extends Panel:\n    description: The timeline.\n\nexport anchor Alert extends Panel:\n    description: The alert.\n    highlight: \"#FF0000\"\n\nexport anchor History:\n    description: The undo history.\n";
    let root = built("masked");
    std::fs::write(root.join("spec/app.pi"), spec).unwrap();
    let changed = spec.replace("#C2412D", "#2D6CC2");
    let (mut agent, mock) = agent(&root, vec![Mock::text("Hello."), Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &changed)), handoff(json!({})), Mock::tool("e", "edit", write("src/c.rs", "pub const ACCENT: &str = \"#2D6CC2\";\n")), Mock::done("Done."), Mock::text("Reported.")]);
    run(&mut agent, "hello", Answer::Once).await;
    let (_, events) = run(&mut agent, "make the accent blue", Answer::Once).await;
    let scope = events.iter().find_map(|e| match e { AgentEvent::Handoff(h) => Some(h.clone()), _ => None }).unwrap();
    let mut keys: Vec<&str> = scope.changed.iter().map(|(k, _)| k.as_str()).chain(scope.affected.iter().map(String::as_str)).map(crate::ledger::short).collect();
    keys.sort();
    assert_eq!(keys, ["Palette", "Panel", "Timeline"]);
    let requests = mock.requests.lock().unwrap();
    let task = crate::handoff_tests::first_message(requests.iter().find(|r| role_of(r) == "implementer").unwrap());
    assert!(!task.lines().any(|l| l.starts_with("Affected") && l.contains("Alert")));
    assert!(open(&root).is_empty(), "{}", done(&events).status);
    assert_eq!(crate::ledger::Ledger::load(&root).unwrap().unwrap().unconfirmed(&piton_dev::tools::Tools::new(&root).snapshot()).iter().map(|k| crate::ledger::short(k).to_string()).collect::<Vec<_>>(), ["Alert", "History"]);
}

// --- State that is missing, damaged or unknown -----------------------------

#[tokio::test]
async fn a_damaged_state_refuses_the_handoff_and_stays_as_it_is() {
    for file in [".piton/chat/ledger.json", ".piton/baseline.json"] {
        let root = built(&format!("damage{}", file.len()));
        std::fs::create_dir_all(root.join(".piton/chat")).unwrap();
        // A valid ledger never takes the place of a damaged baseline.
        std::fs::write(root.join(".piton/chat/ledger.json"), "{\"version\":2,\"implemented\":{\"declarations\":{}}}").unwrap();
        let damaged = "{\"implemented\":{\"declarations\":{}},\"rec";
        std::fs::write(root.join(file), damaged).unwrap();
        let (mut agent, mock) = agent(&root, vec![Mock::text("Hello."), handoff(json!({"outstanding": ["all"]})), Mock::text("The state is damaged.")]);
        let (_, events) = run(&mut agent, "what is open?", Answer::Once).await;
        assert!(told(&events).contains("is damaged"), "{}", told(&events));
        assert!(request_text(&mock.requests.lock().unwrap()[0]).contains("is damaged"), "the author knows it");
        run(&mut agent, "build it", Answer::Once).await;
        let refusal = crate::tests::results(&agent).pop().unwrap().0;
        assert!(refusal.contains("Handoff refused") && refusal.contains(file) && refusal.contains("Restore it"), "{refusal}");
        assert_eq!(std::fs::read_to_string(root.join(file)).unwrap(), damaged, "the damaged file stays");
        assert!(crate::ledger::report(&root).unwrap_err().contains("is damaged"));
    }
}

#[tokio::test]
async fn a_readme_and_a_manifest_implement_nothing() {
    let root = project("readme");
    std::fs::write(root.join("spec/app.pi"), SPEC).unwrap();
    std::fs::write(root.join("README.md"), "# App\n").unwrap();
    std::fs::write(root.join("Cargo.toml"), TOML).unwrap();
    let (mut agent, _) = agent(&root, vec![Mock::text("Hello.")]);
    run(&mut agent, "hello", Answer::Once).await;
    assert_eq!(open(&root), ["Export", "History"]);
}

/// Existing code is neither implemented nor outstanding. It can be handed
/// off by name, and nothing calls it complete before that.
#[tokio::test]
async fn existing_code_is_unconfirmed_until_someone_confirms_it() {
    let root = built("unconfirmed");
    let groups = json!([{"declarations": ["Export"], "state": "satisfied", "explanation": "the function returns the svg text", "evidence": [{"path": "src/lib.rs", "contains": "pub fn export()"}]}]);
    let (mut agent, mock) = agent(&root, vec![Mock::text("Hello."), handoff(json!({"outstanding": ["all"]})), handoff(json!({"outstanding": ["Export"]})), report("acc", groups), Mock::text("It is there."), Mock::text("Reported.")]);
    run(&mut agent, "what is open?", Answer::Once).await;
    let text = crate::ledger::report(&root).unwrap();
    assert!(text.contains("2 unconfirmed: Export, History") && !text.contains("Nothing is outstanding"), "{text}");
    assert!(request_text(&mock.requests.lock().unwrap()[0]).contains("2 declarations are unconfirmed"));
    let (_, events) = run(&mut agent, "confirm the export", Answer::Once).await;
    assert!(done(&events).completed, "{}", done(&events).status);
    let text = crate::ledger::report(&root).unwrap();
    assert!(text.contains("1 unconfirmed: History"), "{text}");
}

/// A missing import in another file: the project does not check, so no
/// handoff starts and nothing is recorded.
#[tokio::test]
async fn an_error_of_the_specification_blocks_the_handoff() {
    let root = built("import");
    std::fs::write(root.join("spec/index.pi"), "from ./app export *\nfrom ./gone import Gone\n").unwrap();
    let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &SPEC.replace("undo history", "undo journal"))), handoff(json!({})), Mock::text("It does not compile.")]);
    run(&mut agent, "reword it", Answer::Once).await;
    let refusal = crate::tests::results(&agent).pop().unwrap().0;
    assert!(refusal.contains("Handoff refused") && refusal.contains("gone"), "{refusal}");
    let text = crate::ledger::report(&root).unwrap();
    assert!(text.contains("The specification has 1 error"), "{text}");
}

// --- One owner of the checks -----------------------------------------------

#[tokio::test]
async fn a_failed_check_then_a_wider_pass_settles() {
    let broken = SRC.replace("{ 2 }", "{ 3 }");
    let fix = json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": "{ 3 }", "new": "{ 2 }"}]});
    let root = project("wider");
    let mut steps = start();
    steps.pop();
    steps.extend([Mock::tool("e1", "edit", write("src/lib.rs", &broken)), sh("t1", "cargo test --offline -q history"), Mock::tool("f", "edit", fix.clone()), sh("t2", TEST), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]);
    let (mut first, _) = agent(&root, steps);
    let (_, events) = run(&mut first, "build it", Answer::Once).await;
    assert!(open(&root).is_empty(), "{}", done(&events).status);
    assert_eq!((done(&events).tally.passed, done(&events).tally.failed), (1, 1));
    // A pass of another test keeps the failure.
    let root = project("other");
    let mut steps = start();
    steps.pop();
    steps.extend([Mock::tool("e1", "edit", write("src/lib.rs", &broken)), sh("t1", "cargo test --offline -q history"), sh("t2", "cargo test --offline -q svg"), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Done."), Mock::text("Reported.")]);
    let (mut second, _) = agent(&root, steps);
    let (_, events) = run(&mut second, "build it", Answer::Once).await;
    assert!(open(&root).len() == 2 && done(&events).failed, "{}", done(&events).status);
}

/// An editor or a background process changes the code after the test. The
/// test no longer counts for the final files, also when a build passes.
#[tokio::test]
async fn a_change_from_outside_makes_the_test_old() {
    let change = |root: &Path| {
        let file = root.join("src/lib.rs");
        move || std::fs::write(&file, SRC.replace("<svg", "<SVG")).unwrap()
    };
    let root = project("outside");
    let steps = vec![sh("t", TEST), both(&["src/lib.rs"]), Step::Before(Box::new(change(&root)), Box::new(Mock::text("Done."))), Mock::text("Reported.")];
    let (mut first, _) = agent(&root, start().into_iter().chain(steps).collect());
    let (_, events) = run(&mut first, "build it", Answer::Once).await;
    assert!(done(&events).status.contains("no check passed after the last change"), "{}", done(&events).status);

    let root = project("outside-build");
    let steps = vec![sh("t", TEST), Step::Before(Box::new(change(&root)), Box::new(sh("b", BUILD))), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")];
    let (mut second, _) = agent(&root, start().into_iter().chain(steps).collect());
    let (_, events) = run(&mut second, "build it", Answer::Once).await;
    assert!(done(&events).status.contains("build passed; tests not run again after the last change"), "{}", done(&events).status);
    assert!(last_report(&second).contains(&format!("`{TEST}`: passed, before the last change")));

    let writer = Mock::tool("bg", "run", json!({"command": "sleep 1; sed -i 's/<svg/<SVG/' src/lib.rs", "background": true}));
    let (_, _, events) = after_code("outside-bg", vec![sh("t", TEST), writer, sh("w", "sleep 2"), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]).await;
    assert!(done(&events).status.contains("no check passed after the last change"), "{}", done(&events).status);
}

/// A typo in an optional probe blocks nothing and is no failure. The report
/// still names it.
#[tokio::test]
async fn a_check_that_selects_nothing_does_not_block() {
    for (name, command) in [("package", "cargo test --offline -q -p nope"), ("feature", "cargo build --offline -q --features gui"), ("target", "cargo test --offline -q --test nope")] {
        let (root, agent, events) = after_code(name, vec![sh("w", command), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")]).await;
        assert!(open(&root).is_empty(), "{name}: {}", done(&events).status);
        let result = done(&events);
        assert_eq!((result.tally.failed, result.tally.not_run), (0, 1), "{name}");
        assert!(result.status.contains("1 check could not run") && result.status.contains("no check passed"), "{name}: {}", result.status);
        assert!(last_report(&agent).contains("it did not run"), "{name}");
    }
}

/// The project names its own script as a required check.
#[tokio::test]
async fn a_required_script_of_the_project_must_pass() {
    let config = "[[checks]]\ncommand = \"bash scripts/verify.sh\"\nkind = \"test\"\nrequired = true\n";
    let turn = |name: &str, script: &str, steps: Vec<Step>| {
        let root = project(name);
        std::fs::create_dir_all(root.join("scripts")).unwrap();
        std::fs::create_dir_all(root.join(".piton")).unwrap();
        std::fs::write(root.join("scripts/verify.sh"), script).unwrap();
        std::fs::write(root.join(".piton/chat.toml"), config).unwrap();
        let (agent, mock) = agent(&root, start().into_iter().chain(steps).collect());
        (root, agent, mock)
    };
    let ends = || [both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Done."), Mock::text("Reported.")];
    // It fails, and the suite of cargo does not settle it.
    let (root, mut agent, _) = turn("script-fails", "exit 1\n", [sh("v", "bash scripts/verify.sh"), sh("t", TEST)].into_iter().chain(ends()).collect());
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    assert!(open(&root).len() == 2 && done(&events).failed, "{}", done(&events).status);
    // It never ran: the harness asks for it, and the work stays open.
    let (root, mut agent, mock) = turn("script-unrun", "exit 0\n", [sh("t", TEST)].into_iter().chain(ends()).collect());
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    assert!(open(&root).len() == 2 && done(&events).failed, "{}", done(&events).status);
    assert!(mock.requests.lock().unwrap().iter().any(|r| request_text(r).contains("the project requires it")));
    // It passed.
    let (root, mut agent, _) = turn("script-passes", "exit 0\n", [sh("v", "./scripts/verify.sh || bash scripts/verify.sh"), sh("v2", "bash scripts/verify.sh")].into_iter().chain(ends()).collect());
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    assert!(open(&root).is_empty(), "{}", done(&events).status);
    // The user skips the tests of this operation.
    let root = project("script-skipped");
    std::fs::create_dir_all(root.join(".piton")).unwrap();
    std::fs::write(root.join(".piton/chat.toml"), config).unwrap();
    let (mut agent, _) = self::agent(&root, std::iter::once(Mock::tool("b", "set_execution_brief", json!({"verification": "skip"}))).chain(start()).chain(ends()).collect());
    let (_, events) = run(&mut agent, "build it, skip the tests", Answer::Once).await;
    assert!(open(&root).is_empty() && done(&events).status.contains("tests skipped at your request"), "{}", done(&events).status);
}

/// The event stream, the display and the report count the same runs.
#[tokio::test]
async fn every_display_counts_the_same_checks() {
    let root = project("counts");
    let steps = vec![sh("a", &format!("{TEST}; {BUILD}")), sh("b", "grep -rn test src | head -3"), both(&["src/lib.rs"]), Mock::text("Done."), Mock::text("Reported.")];
    let (mut agent, _) = agent(&root, start().into_iter().chain(steps).collect());
    let path = crate::continuation_tests::record(&mut agent, &root);
    let (_, events) = run(&mut agent, "build it", Answer::Once).await;
    let result = done(&events);
    assert_eq!((result.tally.tests, result.tally.builds, result.tally.passed, result.tally.failed), (1, 1, 2, 0));
    assert_eq!(result.checks.len(), 2);
    assert!(told(&events).contains("checks: 2 passed, 0 failed"), "{}", told(&events));
    assert_eq!(last_report(&agent).matches(": passed, on the final files").count(), 2);
    let log = std::fs::read_to_string(&path).unwrap();
    let end = log.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()).rfind(|v| v["kind"] == "implementation_end").unwrap();
    let detail: Value = end["detail"].as_str().and_then(|s| serde_json::from_str(s).ok()).unwrap_or(end["detail"].clone());
    assert_eq!((&detail["totals"]["tests"], &detail["totals"]["builds"], detail["checks"].as_array().unwrap().len()), (&json!(1), &json!(1), 2));
    assert_eq!(detail["tally"]["passed"], 2);
}

// --- The brief of unfinished work ------------------------------------------

#[tokio::test]
async fn a_brief_holds_until_its_work_is_complete() {
    let root = project("brief");
    let mut steps = vec![Mock::tool("b", "set_execution_brief", json!({"verification": "skip"}))];
    steps.extend(start());
    steps.push(Step::Fail(crate::provider::ProviderError::Protocol("boom".into())));
    let (mut first, _) = agent(&root, steps);
    let path = crate::continuation_tests::record(&mut first, &root);
    run(&mut first, "Build it. Skip tests this time.", Answer::Once).await;
    drop(first);

    let next = SPEC.replace("undo history", "undo journal");
    let (mut second, mock) = agent(
        &root,
        vec![
            handoff(json!({"outstanding": ["all"]})),
            sh("t", TEST),
            Mock::tool("r", "read", json!({"path": "src/lib.rs"})),
            report("acc", json!([{"declarations": ["Export", "History"], "state": "satisfied", "explanation": "both functions are there", "evidence": [{"path": "src/lib.rs", "contains": "pub fn export()"}, {"path": "src/lib.rs", "contains": "pub fn depth()"}]}])),
            Mock::text("Done."),
            Mock::text("Reported."),
            Mock::tool("r3", "read", json!({"path": "spec/app.pi"})),
            Mock::tool("s", "edit", write("spec/app.pi", &next)),
            handoff(json!({})),
            sh("t4", TEST),
            report("acc2", json!([{"declarations": ["History"], "state": "open", "explanation": "not started"}])),
            Mock::text("Later."),
            Mock::text("Reported."),
        ],
    );
    second.resume(crate::session::load(&path).unwrap());
    let (_, events) = run(&mut second, "continue", Answer::Once).await;
    {
        let requests = mock.requests.lock().unwrap();
        assert!(request_text(&requests[0]).contains("the execution brief of the unfinished work still holds"));
        let implementer = requests.iter().find(|r| role_of(r) == "implementer").unwrap();
        assert!(implementer.system.contains("Tests: skipped by request"));
        assert!(requests.iter().any(|r| request_text(r).contains("the user asked to skip tests for this operation")), "the test did not run");
    }
    assert!(open(&root).is_empty() && done(&events).status.contains("tests skipped at your request"), "{}", done(&events).status);
    // The work is complete, so later work runs its tests.
    let before = mock.requests.lock().unwrap().len();
    run(&mut second, "reword the history", Answer::Once).await;
    assert!(second.workflow.brief.is_none());
    let requests = mock.requests.lock().unwrap();
    let later = requests[before..].iter().find(|r| role_of(r) == "implementer").unwrap();
    assert!(!later.system.contains("Tests: skipped by request"));
    let spec: String = ["spec/app.pi", "spec/index.pi"].iter().map(|f| std::fs::read_to_string(root.join(f)).unwrap()).collect();
    assert!(!spec.to_lowercase().contains("skip"), "the brief never enters the specification");
}

#[tokio::test]
async fn a_brief_ends_when_the_next_handoff_takes_other_work() {
    let root = built("brief-other");
    let journal = SPEC.replace("undo history", "undo journal");
    let png = journal.replace("The export of", "The PNG export of");
    let late = report("acc", json!([{"declarations": ["History"], "state": "open", "explanation": "deferred"}]));
    let (mut agent, mock) = agent(
        &root,
        vec![
            Mock::tool("b", "set_execution_brief", json!({"verification": "skip"})),
            Mock::tool("r", "read", json!({"path": "spec/app.pi"})),
            Mock::tool("s", "edit", write("spec/app.pi", &journal)),
            handoff(json!({})),
            late,
            Mock::text("Later."),
            Mock::text("Reported."),
            Mock::tool("r2", "read", json!({"path": "spec/app.pi"})),
            Mock::tool("s2", "edit", write("spec/app.pi", &png)),
            handoff(json!({})),
            Mock::tool("e", "edit", write("src/png.rs", "pub fn export_png() {}\n")),
            Mock::done("Done."),
            Mock::text("Reported."),
        ],
    );
    run(&mut agent, "Reword the history. Skip tests this time.", Answer::Once).await;
    assert!(agent.workflow.brief.is_some());
    let before = mock.requests.lock().unwrap().len();
    run(&mut agent, "Export as PNG", Answer::Once).await;
    assert!(agent.workflow.brief.is_none());
    let requests = mock.requests.lock().unwrap();
    assert!(!requests[before..].iter().find(|r| role_of(r) == "implementer").unwrap().system.contains("Tests: skipped by request"));
    assert_eq!(open(&root), ["History"]);
}

// --- The requirements of the user ------------------------------------------

const STACK: &str = "Build a native Rust application with egui/eframe. Documents stay in memory only, never on disk. Use one reusable colour palette.";

/// One request with a specification and a mapping. Returns the refusal, or
/// `None` when the handoff went through, with what the user saw.
async fn ready(name: &str, request: &str, spec: &str, constraints: Value) -> (Option<String>, String) {
    let root = project(&format!("ready-{name}"));
    let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("a", "edit", write("spec/app.pi", spec)), handoff(json!({"constraints": constraints})), Mock::tool("e", "edit", write("src/main.rs", "fn main() {}\n")), Mock::done("Done."), Mock::text("Reported.")]);
    let (_, events) = run(&mut agent, request, Answer::Once).await;
    let refusal = crate::tests::results(&agent).into_iter().map(|(t, _)| t).find(|t| t.contains("Handoff refused"));
    (refusal, told(&events))
}

fn rust() -> Value {
    json!({"constraint": "Rust", "declaration": "App.stack", "value": "Rust"})
}

fn app(stack: &str) -> String {
    format!("export anchor App:\n    description: A native notes application.\n    stack: {stack}\n")
}

#[tokio::test]
async fn an_explicit_stack_needs_an_affirmative_declaration() {
    let good = app("Rust with egui and eframe.");
    let (refusal, _) = ready("good", STACK, &good, json!([rust()])).await;
    assert!(refusal.is_none(), "{refusal:?}");
    for (name, spec, constraints, why) in [
        ("empty", "export anchor App:\n    description: A native notes application.\n".to_string(), json!([]), "no declaration affirms it"),
        ("negated", app("Not Rust and not egui or eframe. Use Electron."), json!([rust()]), "does not affirm the value Rust"),
        ("waived", "export anchor App:\n    description: A native notes application.\n".to_string(), json!([{"constraint": "Rust", "durable": false, "why": "x"}]), "without a reason in words"),
        ("argued", "export anchor App:\n    description: A native notes application.\n".to_string(), json!([{"constraint": "Rust", "durable": false, "why": "another language is easier here"}]), "cannot be exempt"),
        ("conflict", format!("{good}\nexport anchor Shell:\n    description: The window is an Electron shell.\n    built: Built with Electron and TypeScript.\n"), json!([rust()]), "builds on"),
        ("excluded", format!("{good}\nexport anchor Core:\n    description: The core of the application.\n    rule: Do not use Rust here.\n"), json!([rust()]), "excludes it, while App affirms it"),
        ("valueless", good.clone(), json!([rust(), {"constraint": "Documents stay in memory", "declaration": "App"}]), "has no `value`"),
    ] {
        let (refusal, _) = ready(name, STACK, &spec, constraints).await;
        let refusal = refusal.unwrap_or_else(|| panic!("{name}: the handoff went through"));
        assert!(refusal.contains(why), "{name}: {refusal}");
    }
}

#[tokio::test]
async fn comparisons_and_names_of_colours_ask_for_nothing() {
    let spec = app("Rust with egui.");
    let (refusal, _) = ready("compared", "Build a native Rust application with egui. It should feel faster than Electron and React apps.", &spec, json!([rust()])).await;
    assert!(refusal.is_none(), "{refusal:?}");
    let (refusal, _) = ready("palette", "Build a native Rust application with egui. The default is the Bone & Ink palette.", &spec, json!([rust()])).await;
    assert!(refusal.is_none(), "{refusal:?}");
    let exclusion = "Build a native Rust application with egui. Do not use tokio.";
    let (refusal, _) = ready("silent", exclusion, &spec, json!([rust()])).await;
    assert!(refusal.unwrap().contains("the user excludes tokio"));
    let (refusal, _) = ready("held", exclusion, &app("Rust with egui, without tokio."), json!([rust()])).await;
    assert!(refusal.is_none(), "{refusal:?}");
    // A name that is no clear requirement can be exempt, and the user sees it.
    let (refusal, seen) = ready("shown", "Build a native Rust application with egui. Mention React once.", &spec, json!([rust(), {"constraint": "React", "durable": false, "why": "only a word in the text of the window"}])).await;
    assert!(refusal.is_none(), "{refusal:?}");
    assert!(seen.contains("\"React\" is not written in the specification"), "{seen}");
}

/// A later request in an existing project gets the same check, without a
/// mapping of what the project already had.
#[tokio::test]
async fn a_new_request_in_an_existing_project_is_checked() {
    for (name, text, refused) in [("later-vague", "The history exports its steps.", true), ("later-good", "The history exports its steps with tokio.", false)] {
        let root = built(name);
        let (mut agent, _) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &SPEC.replace("The undo history.", text))), handoff(json!({})), Mock::text("Reported."), Mock::text("Reported."), Mock::text("Reported.")]);
        run(&mut agent, "Export the steps. Use tokio for it.", Answer::Once).await;
        let refusal = crate::tests::results(&agent).into_iter().any(|(t, _)| t.contains("the user names tokio"));
        assert_eq!(refusal, refused, "{name}");
    }
}

/// The user answers the question of the author, and the exemption holds.
#[tokio::test]
async fn an_answered_question_can_change_a_requirement() {
    let root = project("answered");
    let spec = app("A web page with plain scripts.");
    let map = json!({"constraints": [{"constraint": "egui", "durable": false, "why": "the user chose a web page instead"}, {"constraint": "Rust", "durable": false, "why": "the user chose a web page instead"}]});
    let (mut agent, _) = agent(&root, vec![Mock::text("egui and Rust do not run in your wiki. Shall I drop Rust and egui and write a web page?"), Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("a", "edit", write("spec/app.pi", &spec)), handoff(map), Mock::tool("e", "edit", write("index.html", "<p>A web page with plain scripts.</p>\n")), Mock::done("Done."), Mock::text("Reported.")]);
    run(&mut agent, "Build a notes page for my wiki in Rust with egui.", Answer::Once).await;
    let (_, events) = run(&mut agent, "yes, do that", Answer::Once).await;
    assert!(done(&events).completed, "{:?}", crate::tests::results(&agent).last());
    assert!(told(&events).contains("the user chose a web page instead"));
}

/// Each declaration that holds a constraint is in the task of later work,
/// also when the first one is larger than the whole share.
#[tokio::test]
async fn an_oversized_constraint_hides_no_other() {
    let root = project("oversized");
    let rules: String = (0..3000).map(|i| format!("    rule{i}: RULE-{i} keeps the state of the document consistent in every frame and never blocks input.\n")).collect();
    let spec = |play: &str| format!("export anchor Rules:\n    description: Documents stay in memory.\n{rules}\nexport anchor Stack:\n    description: STACK-MARK Rust with egui.\n\nexport anchor Play:\n    description: PLAY-MARK {play}\n");
    let map = json!({"constraints": [{"constraint": "Documents stay in memory", "declaration": "Rules", "value": "stay in memory"}, {"constraint": "Rust", "declaration": "Stack", "value": "Rust"}]});
    let play = json!({"changes": [{"op": "replace", "path": "spec/app.pi", "old": "PLAY-MARK the playback.", "new": "PLAY-MARK the playback loops."}]});
    let code = |id: &str, text: &str| Mock::tool(id, "edit", write(&format!("src/{id}.rs"), text));
    let (mut agent, mock) = agent(&root, vec![Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("s", "edit", write("spec/app.pi", &spec("the playback."))), handoff(map), code("one", "pub struct Play;\n"), Mock::done("Done."), Mock::text("Reported."), Mock::tool("r2", "search", json!({"pattern": "PLAY-MARK"})), Mock::tool("s2", "read", json!({"path": "spec/app.pi", "offset": 3000, "limit": 20})), Mock::tool("s3", "edit", play), handoff(json!({})), code("two", "pub struct Loop;\n"), Mock::done("Done."), Mock::text("Reported.")]);
    run(&mut agent, "Build it in Rust. Documents stay in memory.", Answer::Once).await;
    let task = {
        let requests = mock.requests.lock().unwrap();
        crate::handoff_tests::first_message(requests.iter().find(|r| role_of(r) == "implementer").unwrap_or_else(|| panic!("{:?}", crate::tests::results(&agent).last())))
    };
    assert!(task.contains("RULE-0 ") && task.contains("STACK-MARK") && task.contains("PLAY-MARK"), "{}", task.len());
    assert!(!task.contains("RULE-2999 "), "the large one is cut");
    // Later work names each constraint with its value.
    let before = mock.requests.lock().unwrap().len();
    run(&mut agent, "the playback loops", Answer::Once).await;
    let requests = mock.requests.lock().unwrap();
    let request = requests[before..].iter().find(|r| role_of(r) == "implementer").unwrap_or_else(|| panic!("{:?}", crate::tests::results(&agent).last()));
    let task = crate::handoff_tests::first_message(request);
    assert!(task.contains("`Rules` (stay in memory), `Stack` (Rust)") && task.contains("PLAY-MARK the playback loops"), "{task}");
    assert!(!task.contains("Earlier attempts"), "completed work is no attempt");
}

/// The preview and the session select the same guidance for the same
/// message, and a preview of handed-off work says that it is synthetic.
// piton: GuidancePreview
#[tokio::test]
async fn the_preview_selects_as_the_session_does() {
    let root = built("preview");
    let request = "Draw the timeline with egui and animate each shape in Rust.";
    let (mut agent, _) = agent(&root, vec![Mock::text("Noted.")]);
    let library = agent.ctx.library();
    run(&mut agent, request, Answer::Once).await;
    let session = agent.inspector.lock().unwrap().selections.get("author").unwrap().names();
    let mut signals = crate::guidance::Signals::of_message(crate::guidance::Role::Author, &agent.ctx, &library, &agent.model.id, request, None);
    let real = agent.task_signals(crate::guidance::Role::Author, request);
    (signals.window, signals.working, signals.used, signals.reserve) = (real.window, real.working, real.used, real.reserve);
    signals.present = crate::inspect::present(&library, &agent.system, &[]);
    let shown = library.select(&signals).names();
    assert_eq!(shown, session);
    let options = |role| crate::preview::Options { role, text: false, assisted: false };
    let text = crate::preview::run(&root, request, &options(crate::guidance::Role::Implementer)).unwrap();
    assert!(text.starts_with("Synthetic: "), "{text}");
    assert!(!crate::preview::run(&root, request, &options(crate::guidance::Role::Author)).unwrap().contains("Synthetic"));
}

/// Whatever the discovery answers, the requests hold the guidance of the
/// stack that the user named, and the name of a palette brings none.
// piton: InstructionLibrary.assistance
#[tokio::test]
async fn a_discovery_never_removes_the_required_stack() {
    let all: Vec<Value> = {
        let (agent, _) = asking(&project("discovery-all"), "auto", vec![]);
        crate::tree::of_library(&agent.ctx.library()).items().map(|i| json!({"id": i.id})).collect()
    };
    let spec = "export anchor Phase:\n    description: PHASE is a native motion editor in Rust with egui and eframe.\n    palette: The default palette is Bone & Ink.\n    playback: Shapes animate through time.\n";
    for (index, answer) in [
        "{\"primary\":[],\"supporting\":[]}".to_string(),
        "Rust I think".into(),
        "{\"primary\":[{\"id\":\"magic/X\"},{\"id\":\"interface/Animation\"}]}".into(),
        json!({"primary": all, "supporting": all}).to_string(),
    ]
    .iter()
    .enumerate()
    {
        let root = project(&format!("discovery{index}"));
        let request = "Build PHASE, a native motion editor in Rust with egui and eframe. Shapes animate through time on a canvas with a timeline. The default colour palette is Bone & Ink, and the interface feels calm and precise.";
        let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(answer), Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("a1", "edit", write("spec/app.pi", spec)), handoff(json!({"constraints": [{"constraint": "Rust", "declaration": "Phase", "value": "Rust"}]})), Mock::tool("i1", "edit", write("src/main.rs", "fn main() {}\n")), Mock::done("Done."), Mock::text("Reported.")]);
        agent.spec.readiness = true;
        run(&mut agent, request, Answer::Once).await;
        let requests = mock.requests.lock().unwrap().clone();
        for role in ["author", "implementer"] {
            let request = requests.iter().skip(1).find(|r| role_of(r) == role).unwrap_or_else(|| panic!("{index}: no {role}: {:?}", crate::tests::results(&agent).last()));
            let entries = delivered(request).entries;
            assert!(entries.iter().any(|e| e.starts_with("Egui")), "{index} {role}: {entries:?}");
            let rust = entries.iter().any(|e| e.contains("Rust") || e.contains("Ownership") || e.contains("Cargo"));
            assert!(rust || role == "author", "{index} {role}: {entries:?}");
            assert!(!entries.iter().any(|e| e.starts_with("Terminal")), "{index} {role}: {entries:?}");
        }
    }
    // A real Ink application gets the terminal guidance.
    for answer in ["{\"primary\":[{\"id\":\"graphics/Rendering\"}]}", "no"] {
        let root = project(&format!("discovery-ink{}", answer.len()));
        let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(answer), Mock::text("Noted.")]);
        run(&mut agent, "Build a terminal dashboard with Ink and TypeScript that streams the output of several builds.", Answer::Once).await;
        let entries = delivered(&mock.requests.lock().unwrap()[1]).entries;
        assert!(entries.iter().any(|e| e.starts_with("Terminal")), "{answer}: {entries:?}");
    }
}

/// A project whose entry file is gone. The user hears it at the start, no
/// ledger starts, and the files stay. The author can repair it, and then the
/// handoff works.
// piton: Build.entry
#[tokio::test]
async fn a_missing_entry_is_broken_and_not_blank() {
    let root = project("no-entry");
    let entry = std::fs::read_to_string(root.join("spec/index.pi")).unwrap();
    std::fs::remove_file(root.join("spec/index.pi")).unwrap();
    std::fs::write(root.join("spec/other.pi"), "export anchor Other:\n    description: A file that stays.\n").unwrap();
    let ledger = root.join(".piton/chat/ledger.json");
    let why = crate::ledger::report(&root).unwrap_err();
    assert!(why.contains("index.pi") && why.contains("entry"), "{why}");
    let steps = vec![
        Mock::tool("h", "begin_implementation", json!({})),
        Mock::tool("e", "edit", write("spec/index.pi", &format!("from ./other export *\n{entry}\nexport anchor Greeting:\n    description: The greeting says hello.\n"))),
        Mock::tool("h2", "begin_implementation", json!({"constraints": []})),
        Mock::tool("i", "edit", write("src/greeting.rs", "pub fn greeting() -> &'static str { \"hello\" }\n")),
        Mock::done("Done."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = agent(&root, steps);
    let (_, events) = run(&mut agent, "greet the user", Answer::Once).await;
    let requests: Vec<String> = mock.requests.lock().unwrap().iter().map(request_text).collect();
    assert!(requests[1].contains("index.pi") && requests[1].contains("does not exist"), "the refusal names the file: {}", requests[1]);
    assert!(std::fs::read_to_string(root.join("spec/other.pi")).unwrap().contains("A file that stays"));
    assert!(ledger.exists(), "the repaired project has its state");
    assert!(done(&events).status.contains("Greeting"), "{}", done(&events).status);
}
