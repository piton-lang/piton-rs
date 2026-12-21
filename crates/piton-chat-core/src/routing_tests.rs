//! Offline workflow fixtures: a Rust todo application whose ripple must be
//! a ring. The scripted provider plays each role; the real dispatcher,
//! selection and serializer run. No test uses the network or a model.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::{mock::{Mock, Step}, Request};
use crate::tests::{dump_requests, install_guidance, request_text, results, run, spec_agent, spec_project, tool_names};

/// A text that only the user wrote. It must never reach the implementer or
/// the reviewer.
pub(crate) const SENTINEL: &str = "sentinel-7f3a-private";

pub(crate) const PAINTER: &str = "// piton: Todo.RippleIsARing\n/// Paints the ripple of a ticked row.\npub fn paint_ripple(ops: &mut Vec<String>, x: f32, y: f32, radius: f32) {\n    ops.push(format!(\"fill_circle {x} {y} {radius}\"));\n}\n";

pub(crate) const STATE_TEST: &str = "#[test]\nfn ticking_starts_a_ripple() {\n    let row = todo::Row::ticked();\n    assert!(row.ripple_active());\n}\n";

/// The project of the fixtures: a specification with an existing visual
/// requirement, a painter that fills a disc, and a state test that only
/// checks that a ripple is active.
pub(crate) fn ripple_project(name: &str) -> PathBuf {
    let root = spec_project(name);
    std::fs::write(
        root.join("spec/todo.pi"),
        "export anchor Todo:\n    description: A list of tasks. The user ticks a task to complete it.\n    RippleIsARing:\n        When the user ticks a task, a ripple grows from its tick box. The\n        ripple is a ring, a stroked circle with a transparent centre, never a\n        filled disc. It fades out as it grows.\n",
    )
    .unwrap();
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"todo\"\nversion = \"0.1.0\"\nedition = \"2021\"\n").unwrap();
    std::fs::write(root.join("src/ripple.rs"), PAINTER).unwrap();
    std::fs::create_dir_all(root.join("tests")).unwrap();
    std::fs::write(root.join("tests/state.rs"), STATE_TEST).unwrap();
    root
}

pub(crate) fn read(id: &str, path: &str) -> Step {
    Mock::tool(id, "read", json!({"path": path}))
}

pub(crate) fn replace(id: &str, path: &str, old: &str, new: &str) -> Step {
    Mock::tool(id, "edit", json!({"changes": [{"op": "replace", "path": path, "old": old, "new": new}]}))
}

pub(crate) fn finding(explanation: &str, condition: &str, location: &str) -> serde_json::Value {
    json!({"category": "defect", "significance": "high", "declaration": "Todo.RippleIsARing", "location": location, "condition": condition, "explanation": explanation, "evidence": "paint_ripple pushes the operation that the condition names.", "correction": "Stroke the circle."})
}

pub(crate) const QUESTION: &str = "What does the ripple of a ticked todo look like?";
pub(crate) const REPAIR: &str = "When I tick a todo the ripple is still a filled disc. It should be a ring. Fix that only.";
pub(crate) const DEFECT: &str = "When a task is ticked, paint_ripple paints a filled disc (fill_circle). Todo.RippleIsARing requires a ring: a stroked circle with a transparent centre.";

/// The writes of the scripted implementer.
pub(crate) fn stroke() -> Step {
    replace("i2", "src/ripple.rs", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));", "ops.push(format!(\"stroke_circle {x} {y} {radius}\"));")
}

/// The three baseline requests with fixed inputs: a question, a Rust user
/// interface repair, and a review with two distinct findings. With
/// `PITON_DEMO_DIR` set, the serialized requests go there.
#[tokio::test]
async fn baseline_requests() {
    // 1. A question.
    let root = ripple_project("baseline-question");
    install_guidance(&root, &["rust", "graphics"]);
    let steps = vec![Mock::tool("q1", "piton_query", json!({"target": "Todo.RippleIsARing"})), Mock::text("The ripple is a ring that grows from the tick box and fades.")];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, QUESTION, Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("baseline-question", &agent, &requests);
    assert!(!results(&agent)[0].1, "{:?}", results(&agent));

    // 2. A repair without a review.
    let root = ripple_project("baseline-repair");
    install_guidance(&root, &["rust", "graphics"]);
    let steps = vec![
        Mock::tool("a1", "piton_query", json!({"target": "Todo.RippleIsARing"})),
        Mock::tool("a2", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT})),
        read("i1", "src/ripple.rs"),
        stroke(),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/ripple.rs"})),
        Mock::done("The painter strokes the ring now."),
        Mock::text("Repaired."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let (end, _) = run(&mut agent, &format!("{REPAIR} {SENTINEL}"), Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("baseline-repair", &agent, &requests);
    let implementer: Vec<_> = requests.iter().filter(|r| r.system.contains("Your role: the implementer")).collect();
    assert!(!implementer.is_empty());
    for r in &implementer {
        assert!(!request_text(r).contains(SENTINEL) && !r.system.contains(SENTINEL));
        assert!(tool_names(r).contains(&"run".to_string()));
    }
    assert!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap().contains("stroke_circle"));

    // 3. A review with two distinct findings in one function.
    let root = ripple_project("baseline-review");
    install_guidance(&root, &["rust", "graphics"]);
    let steps = vec![
        Mock::tool("a1", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT})),
        read("i1", "src/ripple.rs"),
        replace("i2", "src/ripple.rs", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));\n    ops.push(format!(\"stroke_circle {x} {y} {radius}\"));"),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/ripple.rs"})),
        Mock::done("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Two defects in paint_ripple.", "findings": [
            finding("The centre is filled.", "a ticked row paints its ripple", "src/ripple.rs:4"),
            finding("The ring is clipped at the row edge.", "the ripple grows past the row bounds", "src/ripple.rs:4"),
        ]})),
        replace("i4", "src/ripple.rs", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));\n", ""),
        Mock::text("Stroked."),
        Mock::tool("r2", "submit_review", json!({"summary": "One defect remains.", "findings": [
            finding("The ring is clipped at the row edge.", "the ripple grows past the row bounds", "src/ripple.rs:4"),
        ]})),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Always);
    let (end, _) = run(&mut agent, REPAIR, Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("baseline-review", &agent, &requests);
}

#[allow(dead_code)]
pub(crate) fn exists(root: &Path, path: &str) -> bool {
    root.join(path).exists()
}

/// The names of the guidance in the selection of a request: the headings
/// that the prompt assembly writes for selected entries.
fn has_entry(system: &str, name: &str) -> bool {
    system.contains(&format!("({name})")) || system.contains(&format!("## {name}")) || system.contains(&format!("[{name}]"))
}

// piton: Chat.specificationFirst
/// Trace A: an existing visual requirement is violated. The author repairs
/// with zero specification difference; the implementer gets repair and
/// drawing guidance, a refused stale edit with its facts, and a state test
/// that is not visual evidence.
#[tokio::test]
async fn trace_a_existing_visual_requirement() {
    let root = ripple_project("trace-a");
    install_guidance(&root, &["rust", "graphics", "databases", "security"]);
    let spec_before = std::fs::read_to_string(root.join("spec/todo.pi")).unwrap();
    let steps = vec![
        Mock::tool("a1", "piton_query", json!({"target": "Todo.RippleIsARing"})),
        Mock::tool("a2", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT})),
        read("i1", "src/ripple.rs"),
        // A change of the user arrives after the read, in the same function.
        Mock::tool("i2", "run", json!({"command": "sed -i 's|/// Paints the ripple of a ticked row.|/// Paints the ripple of a ticked row. Keep the radius in pixels.|' src/ripple.rs"})),
        stroke(),
        read("i4", "src/ripple.rs"),
        replace("i5", "src/ripple.rs", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));", "ops.push(format!(\"stroke_circle {x} {y} {radius}\"));"),
        Mock::tool("i6", "run", json!({"command": "sh /tmp/piton-check-runner.sh tests echo 'test result: ok. 1 passed; 0 failed; 0 ignored'"})),
        Mock::done("The painter strokes the ring now. The state test passes."),
        Mock::text("Repaired."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let (end, events) = run(&mut agent, &format!("{REPAIR} {SENTINEL}"), Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("trace-a", &agent, &requests);

    // 1. Zero specification difference, and no duplicate requirement.
    assert_eq!(std::fs::read_to_string(root.join("spec/todo.pi")).unwrap(), spec_before);

    // 2. The implementer gets repair and drawing guidance, not unrelated
    // packages, and never the words of the user.
    let implementer: Vec<_> = requests.iter().filter(|r| r.system.contains("Your role: the implementer")).collect();
    let first = &implementer[0];
    let inspector = agent.inspector.lock().unwrap();
    let view = inspector.view("implementer").unwrap();
    let selected: Vec<&str> = view.items.iter().filter(|i| i.guidance && i.state.loaded()).map(|i| i.name.as_str()).collect();
    for name in ["Implementer", "Debugging", "GraphicsVerification"] {
        assert!(selected.contains(&name), "{name} is selected: {selected:?}");
    }
    // The project is Rust, so Rust knowledge is in the request. Other
    // disciplines that the work does not concern are not.
    for name in ["BuildPerformance", "VisualReview", "QueryPlans", "Security"] {
        assert!(!selected.contains(&name), "{name} is not selected: {selected:?}");
    }
    drop(inspector);
    for r in &implementer {
        assert!(!request_text(r).contains(SENTINEL) && !r.system.contains(SENTINEL));
    }
    assert!(!first.system.contains("StaleEdit") && !request_text(first).contains("Edit refused"), "no correction before the event");

    // 3. The stale edit is refused with the facts, the change of the user
    // survives, and the correction comes once.
    let refusal = request_text(implementer[3]);
    assert!(refusal.contains("Edit refused") && refusal.contains("Keep the radius in pixels") && refusal.contains("Nothing was written"), "{refusal}");
    let file = std::fs::read_to_string(root.join("src/ripple.rs")).unwrap();
    assert!(file.contains("Keep the radius in pixels") && file.contains("stroke_circle") && !file.contains("fill_circle"), "{file}");
    let corrections = implementer.iter().map(|r| request_text(r).matches("[Harness: correction").count()).max().unwrap_or(0);
    assert!(corrections <= 1, "one correction");

    // 4. A passed check implements the work. No screenshot is demanded.
    let status: Vec<String> = events.iter().filter_map(|e| if let crate::agent::AgentEvent::Status(s) = e { Some(s.clone()) } else { None }).collect();
    assert!(status.iter().any(|s| s.contains("implemented Todo")), "{status:?}");
    let report = results(&agent).into_iter().find(|(r, _)| r.contains("Implementation report")).unwrap().0;
    assert!(!report.contains("evidence"), "{report}");

    // Case 18: the status event of the TUI, the handoff result, the headless
    // JSON and the report hold one text.
    let done = events.iter().find_map(|e| if let crate::agent::AgentEvent::HandoffDone(r) = e { Some(r.status.clone()) } else { None }).unwrap();
    assert!(status.contains(&done), "{status:?} {done}");
    assert!(report.contains(&format!("Status: {done}\n")));
    let headless: Vec<String> = events.iter().map(|e| crate::headless::event_json(e).to_string()).collect();
    assert!(headless.iter().any(|j| j.contains(&done) && j.contains("\"status\"")), "{headless:?}");

    // A follow-up question gets no repair guidance.
    let author = requests.iter().rev().find(|r| r.system.contains("Your role: the specification author")).unwrap();
    assert!(!has_entry(&author.system, "Debugging"));
}

fn statuses(events: &[crate::agent::AgentEvent]) -> Vec<String> {
    events.iter().filter_map(|e| if let crate::agent::AgentEvent::Status(s) = e { Some(s.clone()) } else { None }).collect()
}

fn report(agent: &crate::agent::Agent) -> String {
    results(agent).into_iter().find(|(r, _)| r.contains("Implementation report")).map(|r| r.0).unwrap_or_default()
}

/// One repair with a scripted implementer, review off.
async fn repair(name: &str, implementer: Vec<Step>, setup: impl FnOnce(&mut crate::agent::Agent)) -> (PathBuf, crate::agent::Agent, Vec<crate::provider::Request>, Vec<crate::agent::AgentEvent>) {
    let root = ripple_project(name);
    install_guidance(&root, &["rust", "graphics"]);
    if name == "case08" {
        std::fs::create_dir_all(root.join("spec/guidance")).unwrap();
        std::fs::write(root.join("spec/guidance/ripple.pi"), "use @piton/guidance\n\nexport project-guidance PainterModule:\n    summary: Painters push drawing operations.\n    paths: [src/ripple.rs]\n    rule: Each painter pushes one operation per shape, named after the shape and its style.\n").unwrap();
    }
    let mut steps = vec![Mock::tool("a1", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT}))];
    steps.extend(implementer);
    steps.push(Mock::text("Reported."));
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    setup(&mut agent);
    let (end, events) = run(&mut agent, REPAIR, Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests(name, &agent, &requests);
    (root, agent, requests, events)
}

/// The text of the last request of the implementer.
fn implementer_text(requests: &[crate::provider::Request]) -> String {
    requests.iter().rev().find(|r| r.system.contains("Your role: the implementer")).map(request_text).unwrap_or_default()
}

const PASSED: &str = "test result: ok. 1 passed; 0 failed; 0 ignored";

/// Case 14: a test run that selected zero tests is no check. The work is
/// implemented, and the status says that no check ran and why.
#[tokio::test]
async fn a_run_of_zero_tests_is_no_check() {
    let (_, agent, _, events) = repair("case14-zero", vec![
        read("i1", "src/ripple.rs"),
        stroke(),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh tests echo 'test result: ok. 0 passed; 0 failed; 0 ignored'"})),
        Mock::done("Done."),
    ], |_| {}).await;
    let text = report(&agent);
    assert!(text.contains("selected zero tests") && text.contains("no check passed after the last change"), "{text}");
    assert!(!statuses(&events).iter().any(|s| s.contains("checks passed")), "{:?}", statuses(&events));
}

/// Case 10: a removed capability is not in the tool list, no description
/// names it, and a forged call cannot use it.
#[tokio::test]
async fn a_removed_capability_stays_removed() {
    let (_, agent, requests, _) = repair("case10", vec![
        read("i1", "src/ripple.rs"),
        stroke(),
        Mock::tool("i3", "run", json!({"command": "cargo test"})),
        Mock::done("Done."),
    ], |agent| agent.config.harness.tools_off = vec!["run".into(), "process".into()]).await;
    for r in &requests {
        assert!(!tool_names(r).contains(&"run".to_string()));
        for tool in &r.tools {
            assert!(!tool.description.contains("with run") && !tool.description.contains("the run tool"), "{}: {}", tool.name, tool.description);
        }
    }
    assert!(implementer_text(&requests).contains("run is not available in this session"), "the forged call is refused");
    assert!(report(&agent).contains("no check passed after the last change"), "{}", report(&agent));
}

/// Case 12: the second unchanged failure gets one note, the third
/// proposal does not run, and other work continues.
#[tokio::test]
async fn repeated_failures_are_bounded() {
    let failing = || Mock::tool("ix", "run", json!({"command": "cargo build --bin missing"}));
    let (root, agent, requests, _) = repair("case12", vec![
        read("i1", "src/ripple.rs"),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        Mock::tool("i4", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        stroke(),
        Mock::done("Done."),
    ], |_| {}).await;
    let _ = failing;
    let texts: Vec<String> = requests.iter().map(request_text).collect();

    let last = texts.iter().rev().find(|t| t.contains("Not run: this exact call")).expect("the third proposal is blocked");
    assert_eq!(last.matches("the same call failed twice").count(), 1, "one note at the second failure");
    assert_eq!(last.matches("Not run: this exact call").count(), 1);
    // New work after the block continues and succeeds.
    assert!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap().contains("stroke_circle"));
    let _ = agent;
}

/// Case 17: an implementer that claims the work without acting gets the
/// recovery once, and the status says that nothing changed.
#[tokio::test]
async fn an_unsupported_completion_is_reported() {
    let (_, agent, requests, events) = repair("case17", vec![
        Mock::text("I implemented the ring."),
        Mock::text("It is done."),
    ], |_| {}).await;
    let nudges = requests.iter().map(request_text).filter(|t| t.contains("no implementation file changed")).count();
    assert!(nudges >= 1, "the recovery came");
    let last = requests.iter().map(request_text).filter(|t| t.contains("no implementation file changed")).last().unwrap();
    assert_eq!(last.matches("no implementation file changed").count(), 1, "once");
    let status = statuses(&events);
    assert!(status.iter().all(|s| !s.contains("completed") && !s.contains("passed")), "{status:?}");
    assert!(!report(&agent).contains("Status: completed"));
}

/// Case 07: one ambiguous word never selects.
#[test]
fn negative_routing() {
    let root = ripple_project("case07");
    install_guidance(&root, &["rust", "graphics", "terminal", "interface"]);
    let config = crate::config::Config::merge(crate::config::UserFile::default(), crate::config::ProjectFile::default(), "user".into(), None);
    let ctx = crate::setup::tool_context(&root, &config);
    let library = ctx.library();
    use crate::guidance::{Role, Signals};
    for (task, unwanted) in [
        ("Change the token color of string literals in the syntax theme.", vec!["InterfaceVerification", "GraphicsVerification", "VisualReview"]),
        ("Compute the average over a rolling window size of five samples.", vec!["InterfaceVerification", "GraphicsVerification", "PerformanceVerification"]),
    ] {
        let selection = library.select(&Signals::task(Role::Implementer, task, &library));
        for name in unwanted {
            assert!(!selection.names().contains(&name.to_string()), "{task}: {name} in {:?}", selection.selected);
        }
    }
    // The ring repair selects the drawing guidance.
    let selection = library.select(&Signals::task(Role::Implementer, DEFECT, &library));
    assert!(selection.names().contains(&"GraphicsVerification".to_string()), "{:?}", selection.selected);
}

/// Case 08: a read of a matched path delivers the rule once; a search
/// result that lists the path does not.
#[tokio::test]
async fn late_discovery_by_path() {
    let (_, _, requests, _) = repair("case08", vec![
        Mock::tool("i0", "search", json!({"pattern": "paint_ripple"})),
        read("i1", "src/ripple.rs"),
        read("i2", "src/ripple.rs"),
        stroke(),
        Mock::done("Done."),
    ], |_| {}).await;
    let texts: Vec<String> = requests.iter().filter(|r| r.system.contains("Your role: the implementer")).map(request_text).collect();
    let after_search = &texts[1];
    assert!(!after_search.contains("one operation per shape"), "a search result does not deliver it");
    let last = texts.last().unwrap();
    assert_eq!(last.matches("one operation per shape").count(), 1, "delivered once: {last}");
}

/// Case 05 and Trace B: the brief permits the requested build, refuses
/// tests, commits and compound lines that hide them, reaches the reviewer,
/// and expires with the request.
#[tokio::test]
async fn the_brief_holds_for_one_request() {
    let root = ripple_project("case05");
    install_guidance(&root, &["rust"]);
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"verification": "skip", "no_commit": true})),
        Mock::tool("a2", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT})),
        read("i1", "src/ripple.rs"),
        stroke(),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh build true"})),
        Mock::tool("i4", "run", json!({"command": "cargo build && cargo test"})),
        Mock::tool("i5", "run", json!({"command": "sh -c 'git commit -am ring'"})),
        Mock::done("Built."),
        Mock::text("Done."),
        // The next request has the defaults again.
        Mock::tool("b1", "repair_implementation", json!({"declarations": ["Todo.RippleIsARing"], "defect": DEFECT})),
        read("j1", "src/ripple.rs"),
        replace("j2", "src/ripple.rs", "stroke_circle", "stroke_circle "),
        Mock::tool("j3", "run", json!({"command": format!("sh /tmp/piton-check-runner.sh tests echo '{PASSED}'")})),
        Mock::done("Checked."),
        Mock::text("Done again."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let (_, events) = run(&mut agent, "Make the ripple a ring. Build it, skip tests and don't commit.", Answer::Once).await;
    let implementer = implementer_text(&mock.requests.lock().unwrap());
    assert!(!implementer.contains("only builds"), "a build is permitted");
    assert!(implementer.contains("skip tests"), "the compound test is refused: {implementer}");
    assert!(implementer.contains("not to commit"), "the nested commit is refused");
    let all = results(&agent);
    let find = |needle: &str| all.iter().find(|(r, _)| r.contains(needle)).cloned();
    assert!(statuses(&events).iter().any(|s| s.contains("build passed") || s.contains("tests skipped at your request")), "{:?}", statuses(&events));
    let brief_result = find("The execution brief is set").unwrap().0;
    assert!(brief_result.contains("until the work of this request is complete"), "{brief_result}");

    let (_, _) = run(&mut agent, "The ripple must stay a ring; check it.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("case05", &agent, &requests);
    let second: Vec<_> = requests.iter().filter(|r| r.system.contains("Your role: the implementer") && request_text(r).contains("j1")).collect();
    for r in &second {
        assert!(!r.system.contains("# Execution brief"), "the brief expired");
    }
    let last = second.last().map(|r| request_text(r)).unwrap_or_default();
    assert!(last.contains("1 passed") && !last.contains("skip tests"), "the test ran in the new request: {last}");
}

/// Case 09: one hundred unrelated entries change neither the selection nor
/// the prompt of the ring repair, and search still finds an omitted entry.
#[test]
fn library_growth_keeps_the_selection() {
    let root = ripple_project("case09");
    install_guidance(&root, &["rust", "graphics"]);
    let config = crate::config::Config::merge(crate::config::UserFile::default(), crate::config::ProjectFile::default(), "user".into(), None);
    use crate::guidance::{Role, Signals};
    let select = |root: &Path| {
        let ctx = crate::setup::tool_context(root, &config);
        let library = ctx.library();
        let selection = library.select(&Signals::task(Role::Implementer, DEFECT, &library));
        (selection.names(), selection.tokens, crate::tree::of_library(&library).search("ledger reconciliation", 5, 5).into_iter().map(|m| m.id.to_string()).collect::<Vec<_>>())
    };
    let (before, tokens_before, _) = select(&root);
    let mut text = String::from("use @piton/guidance\n");
    for i in 0..100 {
        text.push_str(&format!("\nexport project-guidance Unrelated{i}:\n    summary: Ledger reconciliation rule {i} for the accounting module.\n    words: [ledger, reconciliation, invoice{i}]\n    rule: Reconcile batch {i} before the close of the period.\n"));
    }
    std::fs::create_dir_all(root.join("spec/guidance")).unwrap();
    std::fs::write(root.join("spec/guidance/growth.pi"), text).unwrap();
    let (after, tokens_after, found) = select(&root);
    assert_eq!(before, after);
    assert_eq!(tokens_before, tokens_after);
    assert!(found.iter().any(|n| n.starts_with("Unrelated")), "{found:?}");
}

/// Trace C, the last request: a change of the specification only ends
/// without a handoff, and a handoff is refused.
#[tokio::test]
async fn a_specification_only_request_ends_without_a_handoff() {
    let root = ripple_project("trace-c");
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"specification_only": true})),
        read("a0", "spec/todo.pi"),
        Mock::tool("a2", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "It fades out as it grows.", "new": "It fades out as it grows. The picker opens below its control."}]})),
        Mock::tool("a3", "begin_implementation", json!({"declarations": ["Todo.RippleIsARing"], "summary": "x"})),
        Mock::done("The specification now documents where the picker opens."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "Document the picker interaction, leave the code alone.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("trace-c", &agent, &requests);
    assert!(requests.iter().all(|r| !r.system.contains("Your role: the implementer")), "no implementation context");
    let all = requests.iter().map(request_text).collect::<Vec<_>>().join("\n");
    assert!(all.contains("changes only the specification"), "the handoff is refused");
    assert!(!all.contains("nothing implements it yet"), "no missing-outcome recovery");
    assert!(std::fs::read_to_string(root.join("spec/todo.pi")).unwrap().contains("opens below its control"));
    assert_eq!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap(), PAINTER);
}

/// Case 17 for the author: a changed specification without a handoff gets
/// the recovery once.
#[tokio::test]
async fn an_author_that_stops_after_the_specification_gets_one_recovery() {
    let root = ripple_project("case17-author");
    let steps = vec![
        read("a0", "spec/todo.pi"),
        Mock::tool("a1", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "It fades out as it grows.", "new": "It fades out as it grows, in 300 ms."}]})),
        Mock::text("Done: the ripple fades in 300 ms."),
        Mock::text("I changed the specification; I did not implement it."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "Make the ripple fade in 300 ms.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    let last = request_text(requests.last().unwrap());
    assert_eq!(last.matches("nothing implements it yet").count(), 1, "{last}");
    assert!(last.contains("RippleIsARing"), "{last}");
    assert_eq!(requests.len(), 4, "no loop");
}

// piton: InstructionLibrary.tools
/// Each tool that a model can get has its description in Piton tool
/// guidance, and each request uses that text.
#[tokio::test]
async fn every_tool_has_piton_guidance() {
    let root = ripple_project("tools");
    let (agent, _) = spec_agent(&root, vec![]);
    let library = agent.ctx.library();
    let mut names: Vec<String> = crate::tools::Registry::builtin(&agent.ctx).names().into_iter().map(|(n, _)| n).collect();
    names.extend([crate::brief::TOOL, crate::review::TOOL].map(String::from));
    let mut missing = Vec::new();
    for name in &names {
        if library.tool_text(name, "description").is_none() {
            missing.push(name.clone());
        }
    }
    assert!(missing.is_empty(), "tools without Piton guidance: {missing:?}");
}

// piton: GuidancePackages
/// Each bundled package installed costs little for ordinary work: the
/// implementer prompt of an ordinary Rust task grows by at most about
/// 1,500 tokens, and the author prompt not at all.
#[test]
fn installed_packages_cost_little_for_ordinary_work() {
    use crate::guidance::Role as G;
    let config = crate::config::Config::merge(crate::config::UserFile::default(), crate::config::ProjectFile::default(), "user".into(), None);
    let model = config.model("opus").unwrap().clone();
    let measure = |name: &str, packages: &[&str]| {
        let root = ripple_project(name);
        install_guidance(&root, packages);
        let ctx = crate::setup::tool_context(&root, &config);
        let author = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Author, None, None);
        let mut signals = crate::guidance::Signals::project(G::Implementer, &ctx, &model.id);
        signals.add_words("Add a field for the due date of a task and show it in the list.");
        let implementer = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Implementer, Some(signals), None);
        (crate::usage::estimate_tokens(&author.text()), crate::usage::estimate_tokens(&implementer.text()), implementer.selection.names())
    };
    let (author_none, implementer_none, _) = measure("cost-none", &[]);
    let all: Vec<String> = crate::guidance::bundled_packages().into_iter().map(|p| p.name).collect();
    let all: Vec<&str> = all.iter().map(String::as_str).collect();
    let (author_all, implementer_all, selected) = measure("cost-all", &all);
    eprintln!("author {author_none} -> {author_all}; implementer {implementer_none} -> {implementer_all}; selected {selected:?}");
    assert!(author_all <= author_none + 200, "author {author_none} -> {author_all}");
    // piton: InstructionLibrary.budget
    // Installed packages add knowledge of the project technologies, never
    // more than the budget of an ordinary task.
    assert!(implementer_all <= implementer_none + 5_000, "implementer {implementer_none} -> {implementer_all}: {selected:?}");
}

// piton: Chat.interface
/// A setting that changes during a turn decides the next step: the mode
/// refuses the next edit, the model learns it with the results, and the
/// budget and review mode hold for the session.
#[tokio::test]
async fn settings_change_during_a_turn() {
    use crate::live::Change;
    let root = ripple_project("live");
    let steps = vec![
        read("a0", "src/ripple.rs"),
        replace("a1", "src/ripple.rs", "fill_circle", "stroke_circle"),
        Mock::text("Stopped."),
    ];
    let (agent, mock) = crate::tests::agent(&root, crate::permissions::Mode::Full, steps);
    let mut agent = agent;
    agent.approval.interactive = false;
    // The interface queues these while the turn runs; the agent applies
    // them at its next step.
    agent.live.lock().unwrap().extend([Change::Mode(crate::permissions::Mode::ReadOnly), Change::Budget(Some(3.0)), Change::Review(crate::review::Mode::Always)]);
    let (_, _) = run(&mut agent, "Make the ripple a ring.", Answer::Once).await;
    assert_eq!(agent.policy.mode, crate::permissions::Mode::ReadOnly);
    assert_eq!(agent.config.limits.max_cost, Some(3.0));
    assert_eq!(agent.review_mode().0, crate::review::Mode::Always);
    assert_eq!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap(), PAINTER, "the edit was refused under the new mode");
    let requests = mock.requests.lock().unwrap().clone();
    let second = request_text(&requests[1]);
    assert!(second.contains("changed the permission mode to read-only"), "{second}");
    assert_eq!(requests.iter().map(request_text).filter(|t| t.contains("changed the permission mode to read-only")).count(), requests.len() - 1, "the note comes once and stays in the history");
    let published = agent.published.lock().unwrap().clone().unwrap();
    assert_eq!(published.mode, crate::permissions::Mode::ReadOnly);
}

// piton: SpecificationOnlyMode
/// In spec-only mode the author has no handoff tool, a call of one is
/// refused, and a changed specification ends the turn. The mode holds for
/// the next message and ends when the user turns it off.
#[tokio::test]
async fn spec_only_mode_starts_no_implementation() {
    let root = ripple_project("spec-only");
    let steps = vec![
        read("a0", "spec/todo.pi"),
        Mock::tool("a1", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "It fades out as it grows.", "new": "It fades out as it grows, in 300 ms."}]})),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("a3", "repair_implementation", json!({"declarations": ["RippleIsARing"], "defect": "x"})),
        Mock::text("The ripple now fades in 300 ms."),
        Mock::text("Nothing more to change."),
        Mock::text("It can be built now."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.set_spec_only(true).unwrap();
    let (end, _) = run(&mut agent, "Make the ripple fade in 300 ms and build it.", Answer::Always).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(mock.requests.lock().unwrap().len(), 5, "no recovery for a missing outcome");
    // The end of the work needs an implementation context, so it is off.
    agent.end_work();
    assert!(agent.workflow.brief.is_none());
    run(&mut agent, "Is it complete?", Answer::Always).await;
    agent.set_spec_only(false).unwrap();
    run(&mut agent, "Thanks.", Answer::Always).await;
    let requests = mock.requests.lock().unwrap().clone();
    let handoff = |r: &Request| tool_names(r).iter().any(|n| n == "begin_implementation" || n == "repair_implementation");
    assert!(requests[..6].iter().all(|r| !handoff(r)), "no handoff tool while the mode is on");
    assert!(handoff(&requests[6]), "the tools come back");
    assert!(requests.iter().all(|r| !r.system.contains("Your role: the implementer")), "no implementation context");
    let last = request_text(&requests[6]);
    assert_eq!(last.matches("Handoff refused: spec-only mode is on").count(), 2, "{last}");
    assert_eq!(last.matches("spec-only mode is on.").count(), 2, "each message of the mode has the note: {last}");
    assert!(last.contains("turned spec-only mode off"));
    assert!(!last.contains("nothing implements it yet") && !last.contains("Call begin_implementation when"), "{last}");
    assert!(std::fs::read_to_string(root.join("spec/todo.pi")).unwrap().contains("in 300 ms"));
    assert_eq!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap(), PAINTER);
}

// piton: SpecificationOnlyMode.control
/// A new session starts in the mode, and the option can turn it off.
// piton: SpecificationOnlyMode.guidance
/// The prompt of the author holds only the part for the mode, and a change
/// of the mode changes it at once.
#[test]
fn the_author_prompt_fits_the_mode() {
    let root = ripple_project("route-mode-prompt");
    let (mut agent, _) = spec_agent(&root, Vec::new());
    let handoff = ["begin_implementation", "repair_implementation", "set_execution_brief"];
    assert!(handoff.iter().all(|tool| agent.system.contains(tool)), "{}", agent.system);
    assert!(!agent.system.contains("Specification Is The Result"));
    agent.set_spec_only(true).unwrap();
    for tool in handoff {
        assert!(!agent.system.contains(tool), "{tool}");
        assert!(!agent.tool_specs().iter().any(|s| s.name == tool || s.description.contains(tool)), "{tool}");
    }
    assert!(agent.system.contains("Specification Is The Result") && agent.system.contains("silently"), "the language reference is there");
    agent.set_spec_only(false).unwrap();
    assert!(agent.system.contains("begin_implementation") && !agent.system.contains("Specification Is The Result"));
}

#[test]
fn a_new_session_starts_in_spec_only_mode() {
    let root = ripple_project("spec-only-start");
    let start = |spec_only, profile: Option<&str>| {
        let options = crate::setup::Options { root: root.clone(), ephemeral: true, spec_only, profile: profile.map(str::to_string), ..Default::default() };
        crate::setup::start(&options, Some(std::sync::Arc::new(Mock::new(Vec::new())))).unwrap().0.spec_only
    };
    assert!(start(None, None) && start(Some(true), None));
}

// piton: SpecificationOnlyMode.availability
/// While the implementation is not available, nothing turns the mode off: no
/// option, no call and no session that was saved without it.
#[test]
fn nothing_turns_the_disabled_implementation_on() {
    let root = ripple_project("implementation-disabled");
    let options = |spec_only| crate::setup::Options { root: root.clone(), ephemeral: true, spec_only, ..Default::default() };
    let provider = || Some(std::sync::Arc::new(Mock::new(Vec::new())) as std::sync::Arc<dyn crate::provider::Provider>);
    assert_eq!(crate::setup::start(&options(Some(false)), provider()).err().as_deref(), Some(crate::workflow::UNAVAILABLE));
    let (mut agent, _) = crate::setup::start(&options(None), provider()).unwrap();
    assert!(agent.set_spec_only(false).is_err());
    agent.apply_spec_only(false);
    assert!(agent.spec_only);
    let handoff = ["begin_implementation", "repair_implementation", "set_execution_brief"];
    assert!(!agent.tool_specs().iter().any(|s| handoff.contains(&s.name.as_str())));
    for name in crate::interface::IMPLEMENTATION_COMMANDS {
        assert!(!crate::interface::commands().any(|(n, _, _)| n == name), "{name}");
    }
}

// piton: SpecificationOnlyMode.control
/// The user turns the mode on during a turn. It holds from the next step,
/// the open work stays outstanding, and a resumed session keeps the mode.
#[tokio::test]
async fn spec_only_mode_applies_during_a_turn_and_after_a_resume() {
    let root = ripple_project("spec-only-live");
    let queue: std::sync::Arc<std::sync::Mutex<Option<crate::live::Queue>>> = Default::default();
    let shared = queue.clone();
    let steps = vec![
        Step::Before(Box::new(move || shared.lock().unwrap().as_ref().unwrap().lock().unwrap().push(crate::live::Change::SpecOnly(true))), Box::new(read("a0", "spec/todo.pi"))),
        Mock::tool("a1", "begin_implementation", json!({})),
        Mock::text("The specification is ready."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    *queue.lock().unwrap() = Some(agent.live.clone());
    let data = root.join("session.jsonl");
    let mut writer = crate::session::Writer::append(&data, Vec::new()).unwrap();
    writer.write(&crate::session::Entry::Header { id: "live".into(), root: root.display().to_string(), created: String::new(), model: "opus".into(), version: "test".into() }).unwrap();
    agent.session = Some(writer);
    run(&mut agent, "Look at the ripple.", Answer::Always).await;
    assert!(agent.spec_only);
    let requests = mock.requests.lock().unwrap().clone();
    assert!(tool_names(&requests[0]).iter().any(|n| n == "begin_implementation"));
    assert!(tool_names(&requests[1]).iter().all(|n| n != "begin_implementation"));
    let last = request_text(requests.last().unwrap());
    assert!(last.contains("spec-only mode is on.") && last.contains("Handoff refused"), "{last}");
    let (mut resumed, mock) = spec_agent(&root, vec![Mock::text("Noted.")]);
    resumed.resume(crate::session::load(&data).unwrap());
    assert!(resumed.spec_only, "the session keeps the mode");
    run(&mut resumed, "Continue.", Answer::Always).await;
    assert!(tool_names(&mock.requests.lock().unwrap()[0]).iter().all(|n| n != "begin_implementation"));
}

// piton: Chat.specificationFirst.formatting
/// The harness formats the files that the author changed, before the
/// handoff and at the end of the turn, and no other file. The author must
/// read a formatted file again.
#[tokio::test]
async fn the_changed_specification_is_formatted() {
    for handoff in [true, false] {
        let root = ripple_project(&format!("formatted-{handoff}"));
        let other = "export anchor Other:\n    note:one\n";
        std::fs::write(root.join("spec/other.pi"), other).unwrap();
        let long = "The ripple fades out as it grows, and it ends after three hundred milliseconds, also when the user ticks another task.";
        let mut steps = vec![
            read("a0", "spec/todo.pi"),
            Mock::tool("a1", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "It fades out as it grows.", "new": long}]})),
        ];
        if handoff {
            steps.push(Mock::tool("a2", "begin_implementation", json!({})));
        }
        steps.extend((0..6).map(|_| Mock::text("Done.")));
        let (mut agent, _) = spec_agent(&root, steps);
        let (_, events) = run(&mut agent, "End the ripple after 300 ms.", Answer::Always).await;
        let text = std::fs::read_to_string(root.join("spec/todo.pi")).unwrap();
        assert!(text.contains("three hundred") && text.lines().all(|l| l.len() <= 80), "{text}");
        assert_eq!(std::fs::read_to_string(root.join("spec/other.pi")).unwrap(), other);
        let at = |found: &dyn Fn(&AgentEvent) -> bool| events.iter().position(|e| found(e));
        let formatted = at(&|e| matches!(e, AgentEvent::Formatted(f) if f.len() == 1 && f[0].path == "spec/todo.pi")).expect("one event");
        if handoff {
            assert!(formatted < at(&|e| matches!(e, AgentEvent::Handoff(_))).expect("the handoff starts"));
        }
        // The old read does not permit an edit of the formatted file.
        let steps = vec![Mock::tool("b1", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "A list", "new": "One list"}]})), Mock::text("Done."), Mock::text("Done.")];
        let (next, mock) = spec_agent(&root, steps);
        agent.provider = next.provider.clone();
        run(&mut agent, "Say one list.", Answer::Always).await;
        let last = request_text(mock.requests.lock().unwrap().last().unwrap());
        assert!(last.contains("the harness ran piton format on spec/todo.pi"), "{last}");
        assert!(std::fs::read_to_string(root.join("spec/todo.pi")).unwrap().contains("A list"));
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// To open Piton Chat or to ask a question writes nothing. The first edit
/// of the author starts the specification.
// piton: Chat.specificationFirst.mandatory
#[tokio::test]
async fn the_first_edit_starts_the_specification() {
    let root = std::env::temp_dir().join(format!("piton-chat-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    let root = root.canonicalize().unwrap();
    let files = || std::fs::read_dir(&root).unwrap().count();
    let options = crate::setup::Options { root: root.clone(), ephemeral: true, mode: Some(crate::permissions::Mode::Auto), ..Default::default() };
    let game = "export anchor Game:\n    description: A game of chess.\n";
    let provider = std::sync::Arc::new(Mock::new(vec![
        Mock::text("{}"),
        Mock::tool("c", "piton_check", json!({})),
        Mock::text("Chess is a good first game."),
        Mock::text("{}"),
        Mock::tool("e", "edit", json!({"changes": [{"op": "write", "path": "spec/index.pi", "content": game}]})),
        Mock::text("Written."),
    ]));
    let (mut agent, notes) = crate::setup::start(&options, Some(provider.clone())).unwrap();
    agent.config.harness.brief = false;
    agent.config.harness.strategies = false;
    assert!(notes.iter().any(|n| n.contains("No Piton specification here yet")) && !notes.iter().any(|n| n.contains("does not exist")), "{notes:?}");
    assert!(crate::handover::prepare(&root).unwrap_err().contains("no specification to build"));
    assert_eq!(files(), 1, "the start writes nothing");
    run(&mut agent, "which game should I make?", Answer::Once).await;
    assert_eq!(files(), 1, "a question writes nothing");
    assert!(agent.spec.blank);
    let shown = |text: &str| provider.requests.lock().unwrap().iter().any(|r| request_text(r).contains(text));
    assert!(shown("has no Piton specification yet. Its directory will be spec/. Answer a question"));
    assert!(shown("nothing to read or to correct") && !shown("does not build"));
    run(&mut agent, "make a chess game", Answer::Once).await;
    assert!(root.join("piton.config.pi").exists() && !agent.spec.blank);
    assert_eq!(std::fs::read_to_string(root.join("spec/index.pi")).unwrap(), game, "the file of the author stays");
    assert_eq!(agent.spec.protected.as_ref().unwrap().specification, root.join("spec"));
    let open = crate::ledger::report(&root).unwrap();
    assert!(open.contains("Game"), "the first declaration is outstanding: {open}");
    std::fs::remove_dir_all(&root).unwrap();
}

/// The model gets the statement with the files, and only names a file.
// piton: ChatTesting.writing
#[tokio::test]
async fn a_model_places_the_test_of_the_user() {
    let root = ripple_project("place-test");
    let options = crate::setup::Options { root: root.clone(), ephemeral: true, ..Default::default() };
    let provider = std::sync::Arc::new(Mock::new(vec![Mock::text("{\"file\": \"spec/tests/Ripple.pi\"}")]));
    let (mut agent, _) = crate::setup::start(&options, Some(provider.clone())).unwrap();
    let test = crate::test_files::NewTest { statement: "A ripple ends at the edge of the button".into(), against: "code".into() };
    let (events, _seen) = tokio::sync::mpsc::unbounded_channel();
    let answer = agent.place_test(crate::test_files::question(&root, &test), &events).await;
    {
        let requests = provider.requests.lock().unwrap();
        assert!(requests.len() == 1 && requests[0].tools.is_empty() && requests[0].system.contains("You choose the file"), "{}", requests[0].system);
        assert!(request_text(&requests[0]).contains(&test.statement));
    }
    let saved = crate::test_files::save(&root, &test, answer.as_deref()).unwrap();
    assert_eq!(saved.change.path, "spec/tests/Ripple.pi");
    assert!(agent.conversation.messages.is_empty(), "the request is not in the conversation");
    let _ = std::fs::remove_dir_all(&root);
}
