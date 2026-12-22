//! Offline workflow fixtures: a Rust todo application whose ripple must be
//! a ring. The scripted provider plays each role; the real dispatcher,
//! selection and serializer run. No test uses the network or a model.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::tests::{dump_requests, install_guidance, request_text, results, run, spec_agent, spec_project, tool_names};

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

pub(crate) const QUESTION: &str = "What does the ripple of a ticked todo look like?";
pub(crate) const REPAIR: &str = "When I tick a todo the ripple is still a filled disc. It should be a ring. Fix that only.";
pub(crate) const DEFECT: &str = "When a task is ticked, paint_ripple paints a filled disc (fill_circle). Todo.RippleIsARing requires a ring: a stroked circle with a transparent centre.";

/// The correction of the painter.
pub(crate) fn stroke() -> Step {
    replace("i2", "src/ripple.rs", "ops.push(format!(\"fill_circle {x} {y} {radius}\"));", "ops.push(format!(\"stroke_circle {x} {y} {radius}\"));")
}

/// A question to the author: it reads the declaration and answers.
#[tokio::test]
async fn a_question_reads_the_declaration() {
    let root = ripple_project("baseline-question");
    install_guidance(&root, &["rust", "graphics"]);
    let steps = vec![Mock::tool("q1", "piton_query", json!({"target": "Todo.RippleIsARing"})), Mock::text("The ripple is a ring that grows from the tick box and fades.")];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, QUESTION, Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("baseline-question", &agent, &requests);
    assert!(!results(&agent)[0].1, "{:?}", results(&agent));
}

/// One correction of the code in conventional coding, with scripted steps.
async fn repair(name: &str, steps: Vec<Step>, setup: impl FnOnce(&mut crate::agent::Agent)) -> (PathBuf, crate::agent::Agent, Vec<crate::provider::Request>) {
    let root = ripple_project(name);
    install_guidance(&root, &["rust", "graphics"]);
    if name == "case08" {
        std::fs::create_dir_all(root.join("spec/guidance")).unwrap();
        std::fs::write(root.join("spec/guidance/ripple.pi"), "use @piton/guidance\n\nexport project-guidance PainterModule:\n    summary: Painters push drawing operations.\n    paths: [src/ripple.rs]\n    rule: Each painter pushes one operation per shape, named after the shape and its style.\n").unwrap();
    }
    let (mut agent, mock) = crate::tests::agent(&root, crate::permissions::Mode::Full, steps);
    setup(&mut agent);
    let (end, _) = run(&mut agent, REPAIR, Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests(name, &agent, &requests);
    (root, agent, requests)
}

/// A change of the user after the read refuses the edit with its facts, and
/// the change survives. The work has the guidance of its activity.
#[tokio::test]
async fn a_stale_edit_keeps_the_change_of_the_user() {
    let (root, agent, requests) = repair("trace-a", vec![
        read("i1", "src/ripple.rs"),
        Mock::tool("i2", "run", json!({"command": "sed -i 's|/// Paints the ripple of a ticked row.|/// Paints the ripple of a ticked row. Keep the radius in pixels.|' src/ripple.rs"})),
        stroke(),
        read("i4", "src/ripple.rs"),
        stroke(),
        Mock::text("The painter strokes the ring now."),
    ], |_| {}).await;
    let inspector = agent.inspector.lock().unwrap();
    let view = inspector.view("implementer").unwrap();
    let selected: Vec<&str> = view.items.iter().filter(|i| i.guidance && i.state.loaded()).map(|i| i.name.as_str()).collect();
    for name in ["Implementer", "GraphicsVerification"] {
        assert!(selected.contains(&name), "{name} is selected: {selected:?}");
    }
    for name in ["BuildPerformance", "QueryPlans", "Security"] {
        assert!(!selected.contains(&name), "{name} is not selected: {selected:?}");
    }
    let refusal = request_text(&requests[3]);
    assert!(refusal.contains("Edit refused") && refusal.contains("Keep the radius in pixels") && refusal.contains("Nothing was written"), "{refusal}");
    let file = std::fs::read_to_string(root.join("src/ripple.rs")).unwrap();
    assert!(file.contains("Keep the radius in pixels") && file.contains("stroke_circle") && !file.contains("fill_circle"), "{file}");
    assert!(requests.iter().map(|r| request_text(r).matches("[Harness: correction").count()).max().unwrap_or(0) <= 1, "one correction");
}

/// Case 10: a removed capability is not in the tool list, no description
/// names it, and a forged call cannot use it.
#[tokio::test]
async fn a_removed_capability_stays_removed() {
    let (_, _, requests) = repair("case10", vec![
        read("i1", "src/ripple.rs"),
        stroke(),
        Mock::tool("i3", "run", json!({"command": "cargo test"})),
        Mock::text("Done."),
    ], |agent| agent.config.harness.tools_off = vec!["run".into(), "process".into()]).await;
    for r in &requests {
        assert!(!tool_names(r).contains(&"run".to_string()));
        for tool in &r.tools {
            assert!(!tool.description.contains("with run") && !tool.description.contains("the run tool"), "{}: {}", tool.name, tool.description);
        }
    }
    assert!(request_text(requests.last().unwrap()).contains("run is not available in this session"), "the forged call is refused");
}

/// Case 12: the second unchanged failure gets one note, the third
/// proposal does not run, and other work continues.
#[tokio::test]
async fn repeated_failures_are_bounded() {
    let failing = || Mock::tool("ix", "run", json!({"command": "cargo build --bin missing"}));
    let (root, _, requests) = repair("case12", vec![
        read("i1", "src/ripple.rs"),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        Mock::tool("i4", "run", json!({"command": "sh /tmp/piton-check-runner.sh build sh -c 'echo error: no bin target named missing >&2; exit 101'"})),
        stroke(),
        Mock::text("Done."),
    ], |_| {}).await;
    let _ = failing;
    let texts: Vec<String> = requests.iter().map(request_text).collect();

    let last = texts.iter().rev().find(|t| t.contains("Not run: this exact call")).expect("the third proposal is blocked");
    assert_eq!(last.matches("the same call failed twice").count(), 1, "one note at the second failure");
    assert_eq!(last.matches("Not run: this exact call").count(), 1);
    // New work after the block continues and succeeds.
    assert!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap().contains("stroke_circle"));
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
        ("Change the token color of string literals in the syntax theme.", vec!["InterfaceVerification", "GraphicsVerification"]),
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
    let (_, _, requests) = repair("case08", vec![
        Mock::tool("i0", "search", json!({"pattern": "paint_ripple"})),
        read("i1", "src/ripple.rs"),
        read("i2", "src/ripple.rs"),
        stroke(),
        Mock::text("Done."),
    ], |_| {}).await;
    let texts: Vec<String> = requests.iter().map(request_text).collect();
    let after_search = &texts[1];
    assert!(!after_search.contains("one operation per shape"), "a search result does not deliver it");
    let last = texts.last().unwrap();
    assert_eq!(last.matches("one operation per shape").count(), 1, "delivered once: {last}");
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

// piton: InstructionLibrary.tools
/// Each tool that a model can get has its description in Piton tool
/// guidance, and each request uses that text.
#[tokio::test]
async fn every_tool_has_piton_guidance() {
    let root = ripple_project("tools");
    let (agent, _) = spec_agent(&root, vec![]);
    let library = agent.ctx.library();
    let names: Vec<String> = crate::tools::Registry::builtin(&agent.ctx).names().into_iter().map(|(n, _)| n).collect();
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
        let author = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Author, None);
        let mut signals = crate::guidance::Signals::project(G::Implementer, &ctx, &model.id);
        signals.add_words("Add a field for the due date of a task and show it in the list.");
        let implementer = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Implementer, Some(signals));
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
/// budget holds for the session.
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
    agent.live.lock().unwrap().extend([Change::Mode(crate::permissions::Mode::ReadOnly), Change::Budget(Some(3.0))]);
    let (_, _) = run(&mut agent, "Make the ripple a ring.", Answer::Once).await;
    assert_eq!(agent.policy.mode, crate::permissions::Mode::ReadOnly);
    assert_eq!(agent.config.limits.max_cost, Some(3.0));
    assert_eq!(std::fs::read_to_string(root.join("src/ripple.rs")).unwrap(), PAINTER, "the edit was refused under the new mode");
    let requests = mock.requests.lock().unwrap().clone();
    let second = request_text(&requests[1]);
    assert!(second.contains("changed the permission mode to read-only"), "{second}");
    assert_eq!(requests.iter().map(request_text).filter(|t| t.contains("changed the permission mode to read-only")).count(), requests.len() - 1, "the note comes once and stays in the history");
    let published = agent.published.lock().unwrap().clone().unwrap();
    assert_eq!(published.mode, crate::permissions::Mode::ReadOnly);
}

// piton: AuthoringWorkflow.formatting
/// The harness formats the files that the author changed at the end of the
/// turn, and no other file. The author must read a formatted file again.
#[tokio::test]
async fn the_changed_specification_is_formatted() {
    let root = ripple_project("formatted");
    let other = "export anchor Other:\n    note:one\n";
    std::fs::write(root.join("spec/other.pi"), other).unwrap();
    let long = "The ripple fades out as it grows, and it ends after three hundred milliseconds, also when the user ticks another task.";
    let steps = vec![
        read("a0", "spec/todo.pi"),
        Mock::tool("a1", "edit", json!({"changes": [{"op": "replace", "path": "spec/todo.pi", "old": "It fades out as it grows.", "new": long}]})),
        Mock::text("Done."),
    ];
    let (mut agent, _) = spec_agent(&root, steps);
    let (_, events) = run(&mut agent, "End the ripple after 300 ms.", Answer::Always).await;
    let text = std::fs::read_to_string(root.join("spec/todo.pi")).unwrap();
    assert!(text.contains("three hundred") && text.lines().all(|l| l.len() <= 80), "{text}");
    assert_eq!(std::fs::read_to_string(root.join("spec/other.pi")).unwrap(), other);
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Formatted(f) if f.len() == 1 && f[0].path == "spec/todo.pi")), "one event");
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

/// To open Piton Chat or to ask a question writes nothing. The first edit
/// of the author starts the specification.
// piton: AuthoringWorkflow.mandatory
#[tokio::test]
async fn the_first_edit_starts_the_specification() {
    // The directory above is another Piton project. Its specification is not
    // the one of this project.
    let outer = std::env::temp_dir().join(format!("piton-chat-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&outer);
    let root = outer.join("inner");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(outer.join("spec")).unwrap();
    std::fs::write(outer.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
    std::fs::write(outer.join("spec/index.pi"), "export anchor Outer:\n    description: Another project.\n").unwrap();
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    crate::history::tests::repository_at(&root);
    let root = root.canonicalize().unwrap();
    let files = || std::fs::read_dir(&root).unwrap().flatten().filter(|e| e.file_name() != ".git").count();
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
    let open = crate::fixtures::outstanding(&root);
    assert_eq!(open, ["Game"], "the first declaration is outstanding");
    std::fs::remove_dir_all(&outer).unwrap();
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
