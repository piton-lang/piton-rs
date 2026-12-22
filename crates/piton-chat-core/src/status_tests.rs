//! The state and the git history of the rounds of the author, from real
//! turns.
//!
//! piton: ImplementationLifecycle.state
//!
//! The model is scripted and the network is never used. The git commands
//! are real.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

use crate::agent::{Agent, AgentEvent};
use crate::expertise_tests::asking;
use crate::knowledge_tests::{delivered, empty_project};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{request_text, run};

const SPEC: &str = "export anchor Export:\n    description: The export of a composition.\n\nexport anchor History:\n    description: The undo history.\n    depth: 2\n";
const SRC: &str = "// piton: Export\npub fn export() -> &'static str { \"<svg\" }\n// piton: History\npub fn depth() -> usize { 2 }\n\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn svg_export() { assert!(super::export().contains(\"<svg\")); }\n    #[test]\n    fn history_depth() { assert_eq!(super::depth(), 2); }\n}\n";
const TOML: &str = "[package]\nname = \"p\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[workspace]\n";

/// A new project whose entry point reaches spec/app.pi.
fn project(name: &str) -> PathBuf {
    let root = empty_project(&format!("status-{name}"));
    std::fs::write(root.join(".gitignore"), "target\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./app export *\n").unwrap();
    std::fs::write(root.join("spec/app.pi"), "// empty\n").unwrap();
    root
}

/// An agent as production makes it: the project file names
/// the checks.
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
    (agent, mock)
}

fn open(root: &Path) -> Vec<String> {
    let current = piton_dev::tools::Tools::new(root).snapshot();
    // A project without a state on disk has a new one.
    let has_code = crate::workflow::files(root).keys().any(|f| crate::ledger::is_code(f));
    let ledger = crate::ledger::Ledger::open(root, &current, has_code).unwrap();
    ledger.obligations(&current).into_iter().map(|o| crate::ledger::short(&o.key).to_string()).collect()
}

fn told(events: &[AgentEvent]) -> String {
    events.iter().filter_map(|e| match e { AgentEvent::Notice(t) | AgentEvent::Status(t) => Some(t.clone()), _ => None }).collect::<Vec<_>>().join("\n")
}

/// The preview and the session select the same guidance for the same
/// message.
// piton: GuidancePreview
#[tokio::test]
async fn the_preview_selects_as_the_session_does() {
    let root = project("preview");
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
        let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(answer), Mock::tool("r", "read", json!({"path": "spec/app.pi"})), Mock::tool("a1", "edit", write("spec/app.pi", spec)), Mock::text("Written.")]);
            run(&mut agent, request, Answer::Once).await;
        let requests = mock.requests.lock().unwrap().clone();
        let entries = delivered(&requests[1]).entries;
        assert!(entries.iter().any(|e| e.starts_with("Egui")), "{index}: {entries:?}");
        assert!(!entries.iter().any(|e| e.starts_with("Terminal")), "{index}: {entries:?}");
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

/// A project whose entry file is gone is broken, and not blank: the author
/// hears it, the files stay, and the author can repair it.
// piton: Build.entry
#[tokio::test]
async fn a_missing_entry_is_broken_and_not_blank() {
    let root = project("no-entry");
    let entry = std::fs::read_to_string(root.join("spec/index.pi")).unwrap();
    std::fs::remove_file(root.join("spec/index.pi")).unwrap();
    std::fs::write(root.join("spec/other.pi"), "export anchor Other:\n    description: A file that stays.\n").unwrap();
    let steps = vec![
        Mock::tool("c", "piton_check", json!({})),
        Mock::tool("e", "edit", write("spec/index.pi", &format!("from ./other export *\n{entry}\nexport anchor Greeting:\n    description: The greeting says hello.\n"))),
        Mock::text("Written."),
    ];
    let (mut agent, mock) = agent(&root, steps);
    assert!(!agent.spec.blank);
    run(&mut agent, "greet the user", Answer::Once).await;
    let requests: Vec<String> = mock.requests.lock().unwrap().iter().map(request_text).collect();
    assert!(requests[1].contains("index.pi") && requests[1].contains("does not exist"), "the check names the file: {}", requests[1]);
    assert!(std::fs::read_to_string(root.join("spec/other.pi")).unwrap().contains("A file that stays"));
    assert!(open(&root).contains(&"Greeting".to_string()), "{:?}", open(&root));
}

// --- The history of the rounds --------------------------------------------

fn git(root: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

/// A project whose files are all committed, with a note of the user.
fn committed(name: &str) -> PathBuf {
    let root = project(name);
    std::fs::write(root.join("notes.txt"), "mine\n").unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "start"]);
    root
}

/// The author changes the specification.
fn author_round() -> Vec<Step> {
    vec![Mock::tool("r0", "read", json!({"path": "spec/app.pi"})), Mock::tool("s1", "edit", write("spec/app.pi", SPEC)), Mock::text("Written.")]
}

// piton: ImplementationLifecycle.history
#[tokio::test]
async fn a_specification_round_commits_only_its_files() {
    let root = committed("history-spec");
    // The user changes two files before the round. The round changes one.
    std::fs::write(root.join("notes.txt"), "mine, changed\n").unwrap();
    std::fs::write(root.join("spec/app.pi"), "// the draft of the user\n").unwrap();
    let (mut agent, _) = agent(&root, author_round());
    let (_, events) = run(&mut agent, "describe the export\nand the history", Answer::Once).await;
    let message = git(&root, &["log", "-1", "--format=%B"]);
    assert!(message.starts_with("describe the export\n") && message.trim_end().ends_with("Piton: specification"), "{message}");
    assert!(message.contains("earlier changes of the user in these files: spec/app.pi"), "the shared file is named: {message}");
    let files = git(&root, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.lines().collect::<Vec<_>>(), [".piton/baseline.json", "spec/app.pi"], "{}", told(&events));
    assert_eq!(git(&root, &["status", "--porcelain"]).trim(), "M notes.txt", "the other change of the user stays uncommitted");
    // A question changes nothing and commits nothing.
    let (mut asked, _) = self::agent(&root, vec![Mock::text("The export writes SVG.")]);
    run(&mut asked, "what does the export write?", Answer::Once).await;
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]).trim(), "2");
}

// piton: ImplementationLifecycle.history
#[tokio::test]
async fn a_detached_head_leaves_the_round_uncommitted() {
    let root = committed("history-detached");
    git(&root, &["checkout", "-q", "--detach"]);
    let (mut agent, _) = agent(&root, author_round());
    let (_, events) = run(&mut agent, "describe the export", Answer::Once).await;
    assert!(told(&events).contains("stay uncommitted") && told(&events).contains("HEAD is detached"), "{}", told(&events));
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]).trim(), "1");
    assert!(std::fs::read_to_string(root.join("spec/app.pi")).unwrap().contains("Export"), "the work stays");
}

/// Without a git repository, Piton Chat answers and writes nothing.
// piton: ImplementationLifecycle.state
#[tokio::test]
async fn without_a_repository_the_session_answers_and_writes_nothing() {
    let root = std::env::temp_dir().join(format!("piton-status-no-git-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("spec")).unwrap();
    std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "export anchor Board:\n    description: A board of tasks.\n").unwrap();
    let root = root.canonicalize().unwrap();
    let listing = || piton_source::walk::Walk::new(&root).files().files;
    let before = listing();
    assert!(crate::setup::offers_git_init(&root), "the start offers git init");
    let options = crate::setup::Options { root: root.clone(), ephemeral: true, mode: Some(crate::permissions::Mode::Full), ..Default::default() };
    let provider = std::sync::Arc::new(Mock::new(vec![Mock::text("{}"), Mock::tool("e", "edit", write("spec/index.pi", "export anchor Board:\n    description: A board.\n")), Mock::text("It is a board of tasks.")]));
    let (mut agent, notes) = crate::setup::start(&options, Some(provider.clone())).unwrap();
    agent.config.harness.brief = false;
    assert!(notes.iter().any(|n| n.contains("not in a git repository")), "{notes:?}");
    run(&mut agent, "what is this project?", Answer::Once).await;
    assert!(provider.requests.lock().unwrap().iter().any(|r| request_text(r).contains("not in a git repository, so Piton Chat answers questions here and writes nothing")));
    assert_eq!(listing(), before, "nothing is written");
    assert!(!root.join(".piton").exists() && !root.join(".git").exists());
    // After git init, the session writes.
    crate::setup::init_repository(&mut agent).unwrap();
    assert!(agent.history.repository && !crate::setup::offers_git_init(&root));
    let _ = std::fs::remove_dir_all(&root);
}

/// A question in a project without a state writes nothing. The first round
/// that changes the specification starts the state from the specification
/// before its edits, and migrates a ledger of an earlier version.
// piton: ImplementationLifecycle.state
#[tokio::test]
async fn the_state_starts_with_the_first_round_that_writes() {
    let root = project("lazy-state");
    std::fs::write(root.join("spec/app.pi"), SPEC).unwrap();
    std::fs::write(root.join("Cargo.toml"), TOML).unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), SRC).unwrap();
    // A ledger of an earlier version, which recorded nothing yet.
    std::fs::create_dir_all(root.join(".piton/chat")).unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "start"]);
    let ledger = root.join(".piton/chat/ledger.json");
    std::fs::write(&ledger, "{\"version\":2,\"implemented\":{\"declarations\":{}},\"records\":{\"spec/app.pi#Export\":{\"attempts\":[{\"at\":\"t\",\"state\":\"failed\",\"reason\":\"earlier\"}]}}}").unwrap();
    let status = || git(&root, &["status", "--porcelain", "--untracked-files=all"]);
    let before = status();
    let (mut agent, _) = self::agent(&root, vec![Mock::text("The export writes SVG.")]);
    run(&mut agent, "what does the export write?", Answer::Once).await;
    assert_eq!(status(), before, "a question writes nothing");
    assert!(ledger.exists() && !root.join(".piton/baseline.json").exists() && !root.join(".piton/chat/attempts.json").exists() && !root.join(".piton/chat/.gitignore").exists());
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]).trim(), "1");
    // Without the earlier ledger, a question in a project without a state
    // leaves git clean too.
    let other = committed("lazy-clean");
    let (mut asked, _) = self::agent(&other, vec![Mock::text("Nothing yet.")]);
    run(&mut asked, "what is open?", Answer::Once).await;
    assert_eq!(git(&other, &["status", "--porcelain", "--untracked-files=all"]).trim(), "");
    assert!(!other.join(".piton").exists());
    // The first change of the specification starts the state and migrates.
    let edit = || vec![Mock::tool("r0", "read", json!({"path": "spec/app.pi"})), Mock::tool("s1", "edit", write("spec/app.pi", &SPEC.replace("depth: 2", "depth: 3"))), Mock::text("Written.")];
    let (mut agent, _) = self::agent(&root, edit());
    run(&mut agent, "keep three steps of history", Answer::Once).await;
    assert!(!ledger.exists() && root.join(".piton/baseline.json").exists(), "the ledger became the state");
    let state = crate::ledger::Ledger::load(&root).unwrap().unwrap();
    assert_eq!(state.last("spec/app.pi#Export").unwrap().reason, "earlier", "the attempts moved to the log");
    assert_eq!(open(&root), ["Export", "History"], "the earlier ledger recorded nothing");
    // Without an earlier ledger, the first change of the specification
    // starts a state in which the code of the declarations before the edit
    // is unconfirmed, as the first message did before.
    std::fs::remove_dir_all(root.join(".piton")).unwrap();
    std::fs::write(root.join("spec/app.pi"), SPEC).unwrap();
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "again"]);
    let (mut agent, _) = self::agent(&root, edit());
    run(&mut agent, "keep three steps of history", Answer::Once).await;
    let baseline = piton_dev::baseline::Baseline::load(&root).unwrap().unwrap();
    assert!(baseline.declarations.is_empty());
    assert_eq!(baseline.unconfirmed.keys().map(|k| crate::ledger::short(k)).collect::<Vec<_>>(), ["Export", "History"], "the declarations before the edit are unconfirmed");
    assert_eq!(open(&root), ["History"], "the change is outstanding");
    let files = git(&root, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(files.lines().collect::<Vec<_>>(), [".piton/baseline.json", "spec/app.pi"], "{files}");
}
