//! Tests of the execution lifecycle: the implementation state, its scope,
//! acknowledgement, the progress monitor and the processes of commands.
//! The scenarios A to M use the mock provider. No test uses a real model.
//!
//! piton: ImplementationLifecycle

use serde_json::json;

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::provider::ProviderError;
use crate::tests::{run, spec_agent, spec_project};

fn write(path: &str, content: &str) -> serde_json::Value {
    json!({"changes": [{"op": "write", "path": path, "content": content}]})
}

/// A project with a specification and code. Its current specification
/// counts as implemented when the ledger starts.
fn code_project(name: &str) -> std::path::PathBuf {
    let root = spec_project(name);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
    root
}

/// The status of each handoff that ended.
fn statuses(events: &[AgentEvent]) -> Vec<String> {
    events.iter().filter_map(|e| if let AgentEvent::HandoffDone(h) = e { Some(h.status.clone()) } else { None }).collect()
}

fn open(agent: &crate::agent::Agent, root: &std::path::Path) -> Vec<String> {
    let current = agent.ctx.piton.clone().unwrap().snapshot();
    crate::ledger::Ledger::load(root).unwrap().map(|l| l.obligations(&current).into_iter().map(|o| crate::ledger::short(&o.key).to_string()).collect()).unwrap_or_default()
}

fn texts(mock: &Mock) -> Vec<String> {
    mock.requests.lock().unwrap().iter().map(crate::tests::request_text).collect()
}

const WINDOW: &str = "export anchor Window:\n    description: The main window.\n";
const WINDOW_ROW: &str = "export anchor Window:\n    description: The main window.\n\nexport anchor Row:\n    description: One task row.\n";

/// A: an ordinary application is implemented without a verification
/// phase: no evidence tool, no mandatory review, no runtime demand.
#[tokio::test]
async fn a_an_ordinary_app_needs_no_verification_phase() {
    let root = code_project("exec-a");
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window;\n")),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/window.rs"})),
        Mock::done("Implemented the window."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Window · checks passed"]);
    assert!(open(&agent, &root).is_empty());
    let requests = mock.requests.lock().unwrap();
    assert!(requests.iter().all(|r| !crate::tests::tool_names(r).contains(&"record_evidence".to_string())));
    assert!(requests.iter().all(|r| !r.system.contains("Your role: the independent reviewer")), "no review runs by default");
    let task = requests.iter().flat_map(|r| r.messages.iter()).map(|m| m.text()).find(|t| t.contains("# Implementation task")).unwrap();
    assert!(!task.contains("Done means"), "the task demands no runtime evidence");
}

/// B: a skip of the tests holds for the handoff, and after a renewal of
/// the context for the next handoff too.
#[tokio::test]
async fn b_skipped_tests_survive_the_handoff_and_a_renewal() {
    let root = code_project("exec-b");
    let steps = vec![
        Mock::tool("s0", "set_execution_brief", json!({"verification": "skip", "persistent": true})),
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window;\n")),
        Mock::done("Implemented; no tests, as asked."),
        Mock::text("Done."),
        // The renewal ends the earlier reads: the author reads again.
        Mock::tool("t0", "read", json!({"path": "spec/app.pi"})),
        Mock::tool("t1", "edit", write("spec/app.pi", WINDOW_ROW)),
        Mock::tool("t2", "begin_implementation", json!({})),
        Mock::tool("j1", "edit", write("src/row.rs", "pub struct Row;\n")),
        Mock::done("Implemented the row; no tests."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window, skip the tests from now on", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Window · tests skipped at your request"]);
    agent.renew_requested = true;
    let (end, events) = run(&mut agent, "and a row", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Row · tests skipped at your request"]);
    assert!(open(&agent, &root).is_empty(), "a skipped check does not prevent acknowledgement");
    assert!(texts(&mock).iter().any(|t| t.contains("the context was renewed") && t.contains("verification skip · persistent")), "the renewed context keeps the brief");
}

/// C: a visual application without a screenshot is acknowledged, and the
/// report keeps what the implementer could not observe.
#[tokio::test]
async fn c_a_visual_app_without_a_screenshot_is_acknowledged() {
    let root = code_project("exec-c");
    let spec = "export anchor Ripple:\n    description: A ring that is drawn where the user clicks; its centre stays transparent.\n";
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", spec)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/ripple.rs", "// piton: Ripple\npub fn paint() {}\n")),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/ripple.rs"})),
        Mock::done("Implemented the ripple. No display is available, so I could not take a screenshot; the appearance is unobserved."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a ripple", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Ripple · checks passed"]);
    assert!(open(&agent, &root).is_empty());
    assert!(texts(&mock).iter().any(|t| t.contains("could not take a screenshot")), "the author sees what stays unobserved");
}

/// D: a check that fails after the last change keeps the declaration
/// outstanding, with the failure as its last attempt.
#[tokio::test]
async fn d_a_compile_failure_stays_outstanding() {
    let root = code_project("exec-d");
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window\n")),
        Mock::tool("i2", "run", json!({"command": "echo 'error: expected `;`' >&2; sh /tmp/piton-check-runner.sh test -f src/missing.rs"})),
        Mock::done("The build fails."),
        Mock::text("The build still fails."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["failed: a check is outstanding: sh /tmp/piton-check-runner.sh test -f src/missing.rs · 1 of this work outstanding"]);
    assert_eq!(open(&agent, &root), ["Window"]);
    let current = agent.ctx.piton.clone().unwrap().snapshot();
    let ledger = crate::ledger::Ledger::load(&root).unwrap().unwrap();
    let last = ledger.obligations(&current)[0].last.clone().unwrap();
    assert_eq!(last.outcome, crate::ledger::Outcome::Failed);
}

/// E: a network failure interrupts the implementation. A later message
/// resumes the work without an edit of the specification.
#[tokio::test]
async fn e_interrupted_work_resumes_without_a_specification_edit() {
    let root = code_project("exec-e");
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW_ROW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window;\n")),
        // The failure outlasts the retries.
        Step::Fail(ProviderError::Protocol("error decoding response body".into())),
        Step::Fail(ProviderError::Protocol("error decoding response body".into())),
        Step::Fail(ProviderError::Network("connection reset by peer".into())),
        Step::Fail(ProviderError::Protocol("error decoding response body".into())),
        Step::Fail(ProviderError::Protocol("error decoding response body".into())),
        // The second message.
        Mock::tool("t0", "piton_outstanding", json!({})),
        Mock::tool("t1", "begin_implementation", json!({"outstanding": ["Window", "Row"]})),
        Mock::tool("j1", "edit", write("src/row.rs", "pub struct Row;\n")),
        Mock::tool("j2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/row.rs && sh /tmp/piton-check-runner.sh test -f src/window.rs"})),
        // The window is there since the interrupted handoff. It needs no edit.
        Mock::tool("acc", "report_implementation", json!({"groups": [
            {"declarations": ["Row"], "state": "implemented", "explanation": "the new struct", "files": ["src/row.rs"]},
            {"declarations": ["Window"], "state": "satisfied", "explanation": "the struct exists", "evidence": [{"path": "src/window.rs", "symbol": "Window"}]}]})),
        Mock::text("Implemented the window and the row."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "a window with task rows", Answer::Once).await;
    assert_ne!(end, TurnEnd::Done, "the first message ends with the failure");
    assert_eq!(open(&agent, &root).len(), 2, "both declarations stay outstanding");
    let current = agent.ctx.piton.clone().unwrap().snapshot();
    let ledger = crate::ledger::Ledger::load(&root).unwrap().unwrap();
    assert!(ledger.obligations(&current).iter().all(|o| o.last.as_ref().is_some_and(|a| a.outcome == crate::ledger::Outcome::Interrupted)));

    let (end, events) = run(&mut agent, "continue", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("**2 outstanding**")), "piton_outstanding lists the ledger");
    assert_eq!(statuses(&events), ["implemented Row, Window · checks passed"]);
    assert!(open(&agent, &root).is_empty(), "the resumed handoff closes both");
}

/// F: a targeted request implements only its own change. The other
/// outstanding declaration stays, and the status counts it.
#[tokio::test]
async fn f_a_targeted_change_leaves_other_outstanding_work() {
    let root = code_project("exec-f");
    let steps = vec![
        // The first request changes the specification only.
        Mock::tool("s0", "set_execution_brief", json!({"specification_only": true})),
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::text("The window is specified."),
        // The second request adds a row and hands off only that.
        Mock::tool("t1", "edit", write("spec/app.pi", WINDOW_ROW)),
        Mock::tool("t2", "begin_implementation", json!({})),
        Mock::tool("j1", "edit", write("src/row.rs", "pub struct Row;\n")),
        Mock::tool("j2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/row.rs"})),
        Mock::done("Implemented the row."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "specify a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let (end, events) = run(&mut agent, "add a row and build it", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Row · checks passed · 1 other declaration outstanding"]);
    assert_eq!(open(&agent, &root), ["Window"]);
    let task = texts(&mock).into_iter().find(|t| t.contains("# Implementation task")).unwrap();
    assert!(!task.contains("Changed declarations: Window") && !task.contains("Window (added)"), "the window is not in the task");
}

/// G: a search loop through the cargo registry stops long before 90
/// calls. The declaration stays outstanding with the reason.
// piton: ProgressAwareness.interventions
#[tokio::test]
async fn g_a_registry_loop_stops_early() {
    let root = code_project("exec-g");
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)), Mock::tool("s2", "begin_implementation", json!({}))];
    for i in 0..30 {
        steps.push(Mock::tool(&format!("i{i}"), "run", json!({"command": "grep -rn 'fn show_viewport' src | head -5"})));
    }
    steps.push(Mock::done("The handoff stopped."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let status = statuses(&events).pop().unwrap();
    assert!(status.starts_with("stopped: repeated without progress"), "{status}");
    let calls = mock.requests.lock().unwrap().iter().filter(|r| r.system.contains("Your role: the implementer")).count();
    assert!(calls <= 16, "the monitor stops at the fourth intervention: {calls} requests");
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("gave the same result 3 times")), "the first note names the repetition");
    assert!(all.iter().any(|t| t.contains("Change the approach now")), "the second note asks for a change");
    assert_eq!(open(&agent, &root), ["Window"]);
    let current = agent.ctx.piton.clone().unwrap().snapshot();
    let last = crate::ledger::Ledger::load(&root).unwrap().unwrap().obligations(&current)[0].last.clone().unwrap();
    assert_eq!(last.outcome, crate::ledger::Outcome::Interrupted);
}

/// H: a long investigation that finds something new at each call is not
/// stopped, and gets no note.
#[tokio::test]
async fn h_a_productive_long_investigation_continues() {
    let root = code_project("exec-h");
    for i in 0..40 {
        std::fs::write(root.join(format!("src/part{i}.rs")), format!("pub fn part{i}() -> u32 {{ {i} }}\n")).unwrap();
    }
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)), Mock::tool("s2", "begin_implementation", json!({}))];
    for i in 0..40 {
        steps.push(Mock::tool(&format!("i{i}"), "read", json!({"path": format!("src/part{i}.rs")})));
    }
    steps.push(Mock::tool("i40", "edit", write("src/window.rs", "pub struct Window;\n")));
    steps.push(Mock::tool("i41", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/window.rs"})));
    steps.push(Mock::done("Implemented after a long read."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.limits.stall_calls = 60;
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(statuses(&events), ["implemented Window · checks passed"]);
    assert!(texts(&mock).iter().all(|t| !t.contains("This is the second pattern")), "no intervention");
}

/// I: the same compiler diagnostic three times in a row is a pattern,
/// although the file changed in between.
#[tokio::test]
async fn i_a_repeated_compiler_failure_is_named() {
    let root = code_project("exec-i");
    let check = json!({"command": "echo 'error[E0308]: mismatched types' >&2; sh /tmp/piton-check-runner.sh test -f src/never.rs"});
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)), Mock::tool("s2", "begin_implementation", json!({}))];
    for i in 0..3 {
        steps.push(Mock::tool(&format!("e{i}"), "edit", write("src/window.rs", &format!("pub struct Window{i};\n"))));
        steps.push(Mock::tool(&format!("c{i}"), "run", check.clone()));
    }
    steps.push(Mock::done("The build still fails."));
    steps.push(Mock::text("I cannot settle it."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(texts(&mock).iter().any(|t| t.contains("failed 3 times in a row with the same diagnostic")));
    assert_eq!(open(&agent, &root), ["Window"]);
}

/// J: the third intervention renews the context. The renewal keeps what
/// repeated as a failed approach, and does not reset the monitor.
#[tokio::test]
async fn j_a_renewal_keeps_the_failed_approach_and_the_level() {
    let root = code_project("exec-j");
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)), Mock::tool("s2", "begin_implementation", json!({}))];
    for i in 0..30 {
        steps.push(Mock::tool(&format!("i{i}"), "run", json!({"command": "ls src"})));
    }
    steps.push(Mock::done("Stopped."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Renewed(r) if matches!(r.trigger, crate::renewal::Trigger::Monitor(_)))) || !events.iter().any(|e| matches!(e, AgentEvent::Renewed(_))));
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("Repeated without progress, do not do it again")), "the renewed context names the failed approach");
    // The renewal did not reset the level: the next pattern stops.
    let status = statuses(&events).pop().unwrap();
    assert!(status.starts_with("stopped: repeated without progress"), "{status}");
}

/// The monitor level and the failed approaches stay over a renewal.
#[test]
fn j_the_monitor_keeps_its_level_over_a_renewal() {
    let mut monitor = crate::monitor::Monitor::default();
    monitor.level = 2;
    monitor.history = vec!["`ls src` gave the same result 3 times".into()];
    monitor.renewed(["src/a.rs".to_string()]);
    assert_eq!(monitor.level, 2);
    assert_eq!(monitor.history.len(), 1);
    let facts = crate::memory::Facts { objective: "Window".into(), patterns: monitor.history.clone(), ..Default::default() };
    let memory = crate::memory::Memory::default();
    let text = memory.render("implementer", &facts, std::path::Path::new("/nonexistent"), &Default::default());
    assert!(text.contains("Repeated without progress, do not do it again: `ls src`"), "{text}");
}

/// K: a process that a command left in the background stops with the
/// handoff. Unrelated processes stay.
// piton: ExecutionReliability.processes
#[tokio::test]
async fn k_processes_left_behind_stop_with_the_handoff() {
    let root = code_project("exec-k");
    let marker = format!("{}.{}", 300, std::process::id() % 997 + 1);
    let unrelated = std::process::Command::new("sleep").arg(format!("{marker}1")).spawn().unwrap();
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window;\n")),
        Mock::tool("i2", "run", json!({"command": format!("sleep {marker} > /dev/null 2>&1 & echo started")})),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/window.rs"})),
        Mock::done("Implemented."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    tokio::time::sleep(std::time::Duration::from_millis(500)).await;
    assert!(!running(&format!("sleep\0{marker}\0")), "the stray process stopped");
    assert!(running(&format!("sleep\0{marker}1\0")), "an unrelated process stays");
    let mut unrelated = unrelated;
    let _ = unrelated.kill();
    let _ = unrelated.wait();
}

/// True when a process runs whose command line contains `needle`. The
/// arguments of a command line end with NUL.
fn running(needle: &str) -> bool {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().any(|e| std::fs::read(e.path().join("cmdline")).is_ok_and(|c| String::from_utf8_lossy(&c).contains(needle)))
}

/// L: a long server specification gets no graphics guidance; a short
/// description of a visual effect still gets rendering guidance.
// piton: InstructionLibrary.selection
#[test]
fn l_long_server_and_graphics_specifications_select_by_statement() {
    let root = code_project("exec-l");
    crate::tests::install_guidance(&root, &["graphics", "networking", "rust"]);
    let (agent, _mock) = spec_agent(&root, vec![]);
    let library = agent.ctx.library();
    let select = |task: &str| -> Vec<String> {
        let signals = crate::preview::signals(&library, &agent.ctx, crate::guidance::Role::Implementer, task, 0);
        let selection = library.select(&signals);
        selection.selected.into_iter().map(|s| s.name).collect()
    };
    let mut server = String::new();
    let sentences = [
        "The server stores notes in a file and answers HTTP requests with a JSON body.",
        "Each response carries the status of the request and the time it took.",
        "A note that is only partially written stays in a temporary file until the write ends.",
        "The list endpoint returns the notes in pages of fifty.",
        "A frame of the access log holds one line for each request.",
        "The server shuts down when it gets a signal, after the open requests end.",
        "Clients can edit the title, the text and the tags of a note.",
        "The text of a note is plain and its size is at most one megabyte.",
    ];
    for i in 0..12 {
        for s in &sentences {
            server.push_str(&s.replace("note", &format!("note{i}")));
            server.push(' ');
        }
        server.push_str("\n\n");
    }
    assert!(server.split_whitespace().count() > 1000);
    let picked = select(&server);
    let graphics: Vec<&String> = picked.iter().filter(|n| library.get(n).is_some_and(|e| e.discipline.as_deref() == Some("Rendering"))).collect();
    assert!(graphics.is_empty(), "a server specification gets no graphics guidance: {picked:?}");
    let picked = select("A ring of light grows where the user clicks; its centre stays transparent and its edge fades as it is drawn.");
    assert!(picked.iter().any(|n| library.get(n).is_some_and(|e| e.discipline.as_deref() == Some("Rendering"))), "a visual description gets rendering guidance: {picked:?}");
    // Without a word of the rendering guidance, the description finds it.
    let picked = select("The sidebar is frosted glass: it blurs the content behind it, and its edge bends the light a little.");
    assert!(picked.iter().any(|n| library.get(n).is_some_and(|e| e.discipline.as_deref() == Some("Rendering"))), "a description of an effect gets rendering guidance: {picked:?}");
}

/// M: a repair acknowledges its governing declarations in the same state,
/// and the status counts the declarations that stay outstanding.
#[tokio::test]
async fn m_a_repair_updates_the_same_state_and_the_status_counts() {
    let root = code_project("exec-m");
    let steps = vec![
        // Two declarations, one handed off: the other stays outstanding.
        Mock::tool("s0", "set_execution_brief", json!({"specification_only": true})),
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::text("Specified."),
        Mock::tool("t1", "edit", write("spec/app.pi", WINDOW_ROW)),
        Mock::tool("t2", "begin_implementation", json!({})),
        Mock::tool("j1", "edit", write("src/row.rs", "// piton: Row\npub struct Row;\n")),
        Mock::tool("j2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/row.rs"})),
        Mock::done("Implemented the row."),
        Mock::text("Done."),
        // A repair of the row.
        Mock::tool("r1", "repair_implementation", json!({"declarations": ["Row"], "defect": "The row has no label; Row requires one task row."})),
        Mock::tool("k0", "read", json!({"path": "src/row.rs"})),
        Mock::tool("k1", "edit", write("src/row.rs", "// piton: Row\npub struct Row { pub label: String }\n")),
        Mock::tool("k2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/row.rs"})),
        Mock::done("Repaired."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    run(&mut agent, "specify a window", Answer::Once).await;
    let (_, events) = run(&mut agent, "add a row", Answer::Once).await;
    assert_eq!(statuses(&events), ["implemented Row · checks passed · 1 other declaration outstanding"]);
    let (end, events) = run(&mut agent, "repair the row", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let status = statuses(&events).pop().unwrap();
    assert!(status.starts_with("implemented Row") && status.ends_with("1 other declaration outstanding"), "{status}");
    assert_eq!(open(&agent, &root), ["Window"], "the repair changed nothing else");
    let current = agent.ctx.piton.clone().unwrap().snapshot();
    let ledger = crate::ledger::Ledger::load(&root).unwrap().unwrap();
    let row = ledger.last("Row").or_else(|| current.declarations.keys().find(|k| k.ends_with("#Row")).and_then(|k| ledger.last(k))).cloned();
    assert_eq!(row.map(|a| a.outcome), Some(crate::ledger::Outcome::Implemented), "the repair recorded its attempt");
}

/// A check is named by the words of its command, not by its files.
#[test]
fn a_check_is_named_by_its_words_not_its_files() {
    use crate::workflow::is_check;
    assert!(!is_check("cat test.txt"));
    assert!(!is_check("ls build/out"));
    assert!(is_check("cargo test"));
    assert!(is_check("npm run build:web"));
    assert!(is_check("cd app && cargo check"));
}

/// A read of a path outside the project counts as an outside source. The
/// temporary directory and the project do not.
// piton: ProgressAwareness.patterns
#[test]
fn outside_sources_are_paths_outside_the_project() {
    use crate::monitor::reads_outside;
    // The checkout can be below the temporary directory, so the paths are fixed.
    let root = std::path::PathBuf::from("/srv/work/project");
    let elsewhere = "/usr".to_string();
    assert!(reads_outside(&root, "grep", &json!({"path": elsewhere})));
    assert!(reads_outside(&root, "run", &json!({"command": format!("grep -r Window {elsewhere}")})));
    assert!(!reads_outside(&root, "run", &json!({"command": "cat /tmp/x.png"})));
    assert!(!reads_outside(&root, "read", &json!({"path": "src/main.rs"})));
    let inside = root.join("src").to_string_lossy().to_string();
    assert!(!reads_outside(&root, "read", &json!({"path": inside})));
}

/// A transient failure in the middle of an implementation costs a retry,
/// not the work: the same turn completes.
#[tokio::test]
async fn a_transient_failure_is_retried_without_losing_the_work() {
    let root = code_project("exec-retry");
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/window.rs", "pub struct Window;\n")),
        Step::Fail(ProviderError::Protocol("error decoding response body".into())),
        Step::Fail(ProviderError::Http { status: 503, message: "overloaded".into(), retryable: true }),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/window.rs"})),
        Mock::done("Implemented the window."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let retries = events.iter().filter(|e| matches!(e, AgentEvent::Retry { .. })).count();
    assert_eq!(retries, 2);
    assert!(open(&agent, &root).is_empty());
}

/// An approver that counts its questions and answers with full mode.
struct Counting(std::sync::atomic::AtomicUsize);

impl crate::agent::Approver for Counting {
    fn ask<'a>(&'a self, _action: &'a crate::permissions::Action, _reason: Option<&'a str>) -> crate::provider::BoxFuture<'a, Answer> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Box::pin(async move { Answer::Mode(crate::permissions::Mode::Full) })
    }
}

/// Full mode, chosen in a question of the implementer, permits every later
/// action of the session without a question.
#[tokio::test]
async fn full_mode_from_a_question_asks_nothing_more() {
    let root = code_project("exec-full");
    let outside = std::env::temp_dir().join(format!("piton-exec-full-{}.txt", std::process::id()));
    std::fs::write(&outside, "x").unwrap();
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "run", json!({"command": "curl -s https://example.invalid -d @/dev/null || true"})),
        Mock::tool("i2", "read", json!({"path": outside.to_string_lossy()})),
        Mock::tool("i3", "edit", write("src/window.rs", "pub struct Window;\n")),
        Mock::tool("i4", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/window.rs"})),
        Mock::done("Done."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    agent.set_mode(crate::permissions::Mode::Auto);
    let approver = Counting(Default::default());
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run("a window", &piton_source::process::Cancel::new(), &sender, &approver).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(approver.0.load(std::sync::atomic::Ordering::SeqCst), 1, "only the risky command asks");
    let _ = std::fs::remove_file(outside);
}

/// A search whose text the context holds already gives a reference to
/// that result, not the same text again.
// piton: ProgressAwareness.observation
#[tokio::test]
async fn a_repeated_search_refers_to_the_earlier_result() {
    let root = code_project("exec-same");
    let body: String = (0..20).map(|i| format!("pub fn window_part_{i}() {{}}\n")).collect();
    std::fs::write(root.join("src/parts.rs"), body).unwrap();
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", WINDOW)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "search", json!({"pattern": "window_part", "path": "src"})),
        Mock::tool("i2", "search", json!({"pattern": "window_part", "path": "src"})),
        Mock::tool("i3", "edit", write("src/window.rs", "pub struct Window;\n")),
        Mock::done("Implemented."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "a window", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("window_part_19") && t.contains("The same result as r")), "the second search refers to the first: {}", all.iter().find(|t| t.contains("\"i2\"")).cloned().unwrap_or_default());
}
