//! The one-request discovery of expertise, from the request of a user to
//! the guidance that each role gets.
//!
//! piton: InstructionLibrary.assistance
//!
//! The mock provider gives the answer of the model. Thus the tests show
//! what the harness sends, validates, keeps and delivers. They do not show
//! how well a real model chooses.

#![cfg(test)]

use std::path::Path;

use serde_json::json;

use crate::guidance::{Role, Signals};
use crate::knowledge_tests::{delivered, empty_project, lacks, role_of, rust_project};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::provider::Request;
use crate::renewal_tests::write;
use crate::tests::{dump_requests, request_text, run, spec_agent, spec_project};

pub(crate) const PHASE: &str = "Build PHASE, a polished native procedural motion editor in Rust and egui/eframe. Animate repeated shapes through time and repetition index. Include a Bone & Ink palette, an editable inspector, a timeline, SVG export and PNG sequences. Get a working animated composition on screen quickly. Use Rust and egui/eframe.";

const PHASE_SPEC: &str = "export anchor Phase:\n    description: PHASE is a native procedural motion editor, built in Rust with egui and eframe.\n    playback: The composition animates repeated shapes through time and repetition index.\n    palette: The default palette is Bone and Ink.\n    inspector: The inspector edits the parameters of the selected layer.\n    export: The editor exports SVG and PNG sequences.\n";

fn answer(primary: &[&str], supporting: &[&str]) -> Step {
    let list = |ids: &[&str]| ids.iter().map(|id| json!({"id": id, "reason": format!("UNIQUE-REASON for {id}")})).collect::<Vec<_>>();
    Mock::text(&json!({"primary": list(primary), "supporting": list(supporting), "priorities": ["Get a working animated composition on screen quickly"], "unavailable": []}).to_string())
}

fn phase_answer() -> Step {
    answer(&["rust/RustEngineering", "egui/EguiDevelopment", "interface/Animation", "graphics/Rendering"], &["desktop/DesktopApplications", "interface/VisualDesign", "interface/InteractionDesign"])
}

/// A spec-first agent with a mode of selection.
pub(crate) fn asking(root: &Path, mode: &str, steps: Vec<Step>) -> (crate::agent::Agent, std::sync::Arc<Mock>) {
    let (base, _) = spec_agent(&root.to_path_buf(), Vec::new());
    let mut config = base.config.clone();
    config.harness.review.mode = Some(crate::review::Mode::Off);
    config.harness.guidance.selection = Some(mode.into());
    let ctx = std::sync::Arc::new(crate::setup::tool_context(root, &config));
    let mock = std::sync::Arc::new(Mock::new(steps));
    let mut agent = crate::agent::Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    agent.approval.interactive = false;
    (agent, mock)
}

pub(crate) fn discoveries(requests: &[Request]) -> usize {
    requests.iter().filter(|r| r.system.contains("You choose the knowledge that an agent needs")).count()
}

fn entries(agent: &crate::agent::Agent, role: &str) -> crate::guidance::Selection {
    agent.inspector.lock().unwrap().selections.get(role).cloned().unwrap_or_default()
}

const WRONG: &[&str] = &["TerminalUi", "TerminalLayout", "TerminalInputRouting", "TerminalStreaming", "CritiqueTerminalSession", "CritiqueAnimatedTaskList", "CritiqueBilingualMenu"];

/// 1: the request of PHASE. One discovery sees each discipline, and the
/// author, the implementer and the reviewer get the knowledge of it.
#[tokio::test]
async fn phase_gets_its_disciplines_for_each_role() {
    let root = empty_project("exp-phase");
    let steps = vec![
        phase_answer(),
        Mock::tool("a0", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a1", "edit", write("spec/app.pi", PHASE_SPEC)),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Phase\nfn main() {}\n")),
        Mock::tool("i2", "run", json!({"command": "true"})),
        Mock::done("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    let path = crate::continuation_tests::record(&mut agent, &root);
    let _ = run(&mut agent, PHASE, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("exp-phase", &agent, &requests);
    assert_eq!(discoveries(&requests), 1, "one discovery for the whole task");
    let first = &requests[0];
    assert!(first.tools.is_empty() && first.messages.len() == 1, "no tools and no second step");
    let asked = first.messages[0].text();
    for id in ["rust/RustEngineering", "egui/EguiDevelopment", "interface/Animation", "graphics/Rendering", "desktop/DesktopApplications", "terminal/TerminalInterfaces", "databases/DataStorage", "core/SoftwareArchitecture", "core/Verification"] {
        assert!(asked.contains(&format!("+ {} (", id.rsplit('/').next().unwrap())), "{id} is in the map");
    }
    assert!(asked.contains("Use Rust and egui/eframe.") && asked.contains("no source code yet"));
    assert!(asked.len() < 90_000, "{} bytes", asked.len());
    for role in ["author", "implementer", "reviewer"] {
        let request = requests.iter().skip(1).find(|r| role_of(r) == role).unwrap_or_else(|| panic!("no {role}"));
        let d = delivered(request);
        eprintln!("PHASE {role}: ~{} tokens, {:?}", d.tokens, d.entries);
        assert!(lacks(&d, WRONG).is_empty(), "{role}: {:?}", d.entries);
        assert!(d.entries.iter().any(|e| e == "Egui"), "{role}: {:?}", d.entries);
        assert!(d.entries.iter().any(|e| e.contains("Motion") || e.contains("Animation") || e.contains("Frame")), "{role} motion: {:?}", d.entries);
        // The text of the model is in no request of a role.
        assert!(!request.system.contains("UNIQUE-REASON") && !request_text(request).contains("UNIQUE-REASON"), "{role}");
    }
    let implementer = delivered(requests.iter().find(|r| role_of(r) == "implementer").unwrap());
    assert!(implementer.entries.iter().any(|e| e == "Rust"), "{:?}", implementer.entries);
    // The ledger charges it once, and the session file keeps its origin.
    let ledger: Vec<_> = agent.ledger.by_role().into_iter().filter(|(r, _)| r == "guidance selection").collect();
    assert_eq!(ledger.first().map(|(_, t)| t.requests), Some(4), "two walks for the message and two for the handoff");
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains("\"kind\":\"discovery\"") && log.contains("UNIQUE-REASON for egui/EguiDevelopment"));
    let shown = crate::inspect::Inspector::summary(&entries(&agent, "implementer")).join("\n");
    assert!(shown.contains("primary EguiDevelopment: UNIQUE-REASON") && shown.contains("unknown cost") | shown.contains('$'), "{shown}");

    // A resumed session has the discovery again, without a request.
    let loaded = crate::session::load(&path).unwrap();
    let (mut resumed, mock) = asking(&root, "auto", vec![Mock::text("Noted.")]);
    resumed.resume(loaded);
    let _ = run(&mut resumed, "Now continue with the timeline.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(discoveries(&requests), 0, "the resumed task keeps its discovery");
    assert!(resumed.inspector.lock().unwrap().discovery[0].contains("reused"));
}

/// The deterministic selection of the same request, as the control: the
/// palette name matched the terminal framework `ink`.
#[tokio::test]
async fn the_palette_name_selects_no_terminal_knowledge() {
    let root = empty_project("exp-ink");
    let (agent, _) = asking(&root, "deterministic", vec![]);
    let library = agent.ctx.library();
    let mut signals = Signals::task(Role::Author, PHASE, &library);
    let before = library.select(&signals);
    let terminal = |s: &crate::guidance::Selection| s.disciplines.iter().any(|d| d.name == "TerminalInterfaces");
    eprintln!("without discovery: terminal {}, {:?}", terminal(&before), before.names());
    let value = json!({"primary": [{"id": "egui/EguiDevelopment"}]});
    signals.discovery = Some(crate::selector::validate(&library, &crate::tree::of_library(&library), &value, &signals).unwrap());
    let after = library.select(&signals);
    assert!(!terminal(&after), "{:?}", after.disciplines);
    assert!(!after.names().iter().chain(&after.catalogue).any(|n| WRONG.contains(&n.as_str())), "{:?} {:?}", after.names(), after.catalogue);
}

/// 2: a real Ink application and a real animated task list get their own
/// knowledge, and a discipline of the project that no built-in word knows
/// is found.
#[tokio::test]
async fn genuine_tasks_keep_their_knowledge() {
    let root = empty_project("exp-real-ink");
    let (mut agent, mock) = asking(&root, "auto", vec![answer(&["terminal/TerminalInterfaces", "typescript/TypeScriptEngineering"], &[]), Mock::text("Noted.")]);
    let _ = run(&mut agent, "Build a terminal dashboard with Ink and TypeScript that streams the output of several builds.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert!(delivered(&requests[1]).entries.iter().any(|e| e.starts_with("Terminal")), "{:?}", delivered(&requests[1]).entries);

    let root = empty_project("exp-real-list");
    let list_spec = "export anchor Tasks:\n    description: A small animated task list for the web.\n    motion: A completed task moves to the completed group, and the list closes the gap with motion.\n";
    let (mut agent, mock) = asking(&root, "auto", vec![answer(&["interface/VisualDesign", "interface/Animation"], &["interface/InteractionDesign"]), Mock::tool("a1", "edit", write("spec/app.pi", list_spec)), Mock::tool("a2", "begin_implementation", json!({})), Mock::done("Nothing yet."), Mock::text("Nothing."), Mock::text("Noted.")]);
    let _ = run(&mut agent, "Build a small animated task list for the web, where items move to their new place when they are completed, and review the motion of the animated list.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    let list = delivered(requests.iter().skip(1).find(|r| role_of(r) == "implementer").expect("a handoff"));
    assert!(list.entries.iter().any(|e| e == "Critique Animated Task List"), "{:?}", list.entries);

    // A discipline that only the project declares.
    let root = spec_project("exp-project");
    std::fs::write(root.join("spec/knowledge.pi"), "use @piton/guidance\n\nexport discipline TidalModelling:\n    summary: Tides and currents: harmonic constituents, datum planes and tide tables.\n    entries: [HarmonicConstituents]\n\nexport guidance HarmonicConstituents:\n    discipline: TidalModelling\n    summary: The harmonic constituents of a tide and their epochs.\n    roles: [author, implementer, reviewer]\n    knowledge: Keep the M2 and S2 constituents apart and name the datum of each height.\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "import ./knowledge\n").unwrap();
    let (mut agent, mock) = asking(&root, "auto", vec![answer(&["project/TidalModelling"], &[]), Mock::text("Noted.")]);
    let _ = run(&mut agent, "Build a planner that tells a small harbour when a deep ship can leave over the sandbank, and redesign its calendar around that.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert!(requests[0].messages[0].text().contains("+ TidalModelling (1 items): Tides and currents"), "{}", requests[0].messages[0].text());
    assert!(delivered(&requests[1]).entries.iter().any(|e| e == "Harmonic Constituents"), "{:?}", delivered(&requests[1]).entries);
}

/// 3: a message of two words and the deterministic mode ask nothing, and
/// each failure leaves the deterministic selection with its reason.
#[tokio::test]
async fn small_work_is_free_and_failures_fall_back() {
    let root = rust_project("exp-small");
    for (mode, text) in [("auto", "Hello there"), ("deterministic", PHASE)] {
        let (mut agent, mock) = asking(&root, mode, vec![Mock::text("Noted.")]);
        let _ = run(&mut agent, text, Answer::Once).await;
        assert_eq!(discoveries(&mock.requests.lock().unwrap()), 0, "{mode}: {text}");
        eprintln!("{mode} {text:?}: {:?}", agent.inspector.lock().unwrap().discovery);
    }
    let failures: Vec<(&str, Step, &str)> = vec![
        ("malformed", Mock::text("I would use Rust here."), "no JSON object"),
        ("invented", answer(&["magic/Wand"], &[]), "names nothing of the tree"),
        ("offline", Step::Fail(crate::provider::ProviderError::Network("refused".into())), "refused"),
        ("no key", Step::Fail(crate::provider::ProviderError::Credentials("OPENAI_API_KEY is not set".into())), "is not set"),
    ];
    for (name, step, why) in failures {
        let root = empty_project(&format!("exp-{}", name.replace(' ', "-")));
        let (mut agent, mock) = asking(&root, "auto", vec![step, Mock::text("Noted."), Mock::text("Noted.")]);
        let (end, _) = run(&mut agent, PHASE, Answer::Once).await;
        assert!(matches!(end, crate::agent::TurnEnd::Done), "{name}: {end:?}");
        let requests = mock.requests.lock().unwrap().clone();
        assert_eq!(discoveries(&requests), 1, "{name}: no retry");
        let line = agent.inspector.lock().unwrap().discovery[0].clone();
        assert!(line.contains("fallback") && line.contains(why), "{name}: {line}");
        assert!(!delivered(&requests[1]).entries.is_empty(), "{name}: the deterministic selection serves");
        let ledger = agent.ledger.by_role().into_iter().find(|(r, _)| r == "guidance selection");
        assert_eq!(ledger.map(|(_, t)| t.requests), Some(2), "{name}: each walk once");
    }
}

/// An exhausted cost budget asks nothing.
#[tokio::test]
async fn a_spent_budget_asks_nothing() {
    let root = empty_project("exp-budget");
    let (mut agent, mock) = asking(&root, "auto", vec![Mock::text("Noted.")]);
    agent.config.limits.max_cost = Some(0.01);
    agent.ledger.push(crate::usage::Record { model: "opus".into(), usage: Default::default(), estimated: false, outcome: crate::usage::Outcome::Completed, elapsed_ms: 1, first_event_ms: None, cost: Some(0.02), role: None, handoff: None });
    let _ = run(&mut agent, PHASE, Answer::Once).await;
    assert_eq!(discoveries(&mock.requests.lock().unwrap()), 0);
    assert!(agent.inspector.lock().unwrap().discovery[0].contains("cost budget"), "{:?}", agent.inspector.lock().unwrap().discovery);
}

/// A cancel of the user during the discovery stops the turn, and no
/// request of a role follows.
#[tokio::test]
async fn a_cancel_stops_the_turn() {
    let root = empty_project("exp-cancel");
    let (mut agent, mock) = asking(&root, "auto", vec![Step::Hang(String::new()), Mock::text("Noted.")]);
    let cancel = piton_source::process::Cancel::new();
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let stop = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        stop.cancel();
    });
    let end = agent.run(PHASE, &cancel, &sender, &crate::agent::Fixed(Answer::Once)).await;
    assert!(matches!(end, crate::agent::TurnEnd::Cancelled), "{end:?}");
    assert_eq!(mock.requests.lock().unwrap().len(), 1);
    assert!(agent.conversation.messages.iter().any(|m| m.text().contains("Build PHASE")), "the request of the user stays");
}

/// A provider that never answers costs the time limit and nothing more.
#[tokio::test]
async fn a_timeout_falls_back() {
    let root = empty_project("exp-timeout");
    let (agent, _) = asking(&root, "auto", vec![]);
    let library = agent.ctx.library();
    let signals = Signals::task(Role::Author, PHASE, &library);
    let mock = Mock::new(vec![Step::Hang(String::new())]);
    let call = crate::selector::Call { provider: &mock, model: "mock".into(), max_tokens: 512, params: Default::default(), options: Default::default(), cancel: piton_source::process::Cancel::new(), timeout: std::time::Duration::from_millis(30) };
    let answer = crate::selector::discover(&call, &library, &crate::tree::of_library(&library), &signals, crate::selector::Task::Message(PHASE)).await;
    assert!(matches!(&answer.end, crate::selector::End::Fallback(why) if why.contains("no answer")));
    assert!(!call.cancel.is_cancelled());
}

/// The specification wins: a technology that the discovery chose and that
/// the specification does not name selects nothing for the implementer, and
/// a new task asks again while a follow-up does not.
#[tokio::test]
async fn the_specification_wins_and_a_new_task_asks_again() {
    let root = empty_project("exp-conflict");
    let steps = vec![
        answer(&["react/ReactDevelopment", "rust/RustEngineering"], &["interface/VisualDesign"]),
        Mock::tool("a1", "edit", write("spec/app.pi", PHASE_SPEC)),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Phase\nfn main() {}\n")),
        Mock::done("Done."),
        Mock::text("Reported."),
        Mock::text("Noted."),
        answer(&["databases/DataStorage"], &[]),
        Mock::text("Noted."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    let _ = run(&mut agent, PHASE, Answer::Once).await;
    let selection = entries(&agent, "implementer");
    assert_eq!(selection.unconfirmed, ["ReactDevelopment"]);
    assert!(!selection.disciplines.iter().any(|d| d.name == "ReactDevelopment"), "{:?}", selection.disciplines);
    let _ = run(&mut agent, "Continue.", Answer::Once).await;
    assert_eq!(discoveries(&mock.requests.lock().unwrap()), 1, "a follow-up reuses it");
    let _ = run(&mut agent, "Design a new storage layer with PostgreSQL: a schema for compositions and revisions, migrations, transactions for concurrent edits, and queries that list the recent projects of a person quickly.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(discoveries(&requests), 2, "another task asks");
    assert!(agent.task_discovery().unwrap().choices().all(|c| c.name == "DataStorage"));
}
