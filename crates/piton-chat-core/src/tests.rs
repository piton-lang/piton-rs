//! Tests of the agent loop with the scripted provider. No test uses the
//! network or a real model.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use crate::agent::{Agent, AgentEvent, Fixed, TurnEnd};
use crate::config::{Config, ProjectFile, UserFile};
use crate::permissions::{Answer, Mode};
use crate::provider::mock::{Mock, Step};
use crate::provider::{Block, ProviderError, Role};
use piton_source::process::Cancel;

pub(crate) fn project(name: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("piton-chat-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn answer() -> u32 {\n    41\n}\n").unwrap();
    std::fs::write(root.join("src/other.rs"), "pub fn other() {}\n").unwrap();
    root.canonicalize().unwrap()
}

pub(crate) fn agent(root: &PathBuf, mode: Mode, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    let mut config = Config::merge(UserFile::default(), ProjectFile::default(), "user".into(), None);
    config.mode = mode;
    // These tests are about the loop: conventional coding.
    config.harness.guidance.selection = Some("deterministic".into());
    config.harness.spec_first = false;
    config.harness.brief = false;
    config.harness.strategies = false;
    let mock = Arc::new(Mock::new(steps));
    let ctx = Arc::new(crate::setup::tool_context(root, &config));
    let agent = Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    (agent, mock)
}

pub(crate) async fn run(agent: &mut Agent, text: &str, answer: Answer) -> (TurnEnd, Vec<AgentEvent>) {
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run(text, &Cancel::new(), &sender, &Fixed(answer)).await;
    drop(sender);
    let mut events = Vec::new();
    while let Some(event) = receiver.recv().await {
        events.push(event);
    }
    (end, events)
}

pub(crate) fn results(agent: &Agent) -> Vec<(String, bool)> {
    agent
        .conversation
        .messages
        .iter()
        .flat_map(|m| m.content.iter())
        .filter_map(|b| match b {
            Block::ToolResult { content, is_error, .. } => Some((content.clone(), *is_error)),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn read_then_checked_edit() {
    let root = project("edit");
    let replace = json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": "41", "new": "42"}]});
    let (mut agent, mock) = agent(
        &root,
        Mode::Ask,
        vec![
            // An edit before a read is refused.
            Mock::tool("t1", "edit", replace.clone()),
            Mock::tool("t2", "read", json!({"path": "src/lib.rs"})),
            Mock::tool("t3", "edit", replace.clone()),
            Mock::text("Done."),
        ],
    );
    let (end, events) = run(&mut agent, "Make it 42.", Answer::Deny).await;
    assert_eq!(end, TurnEnd::Done);
    let results = results(&agent);
    assert!(results[0].1 && results[0].0.contains("no current read"), "{:?}", results[0]);
    assert!(results[1].0.starts_with("[r2] 1  pub fn answer"), "{:?}", results[1]);
    assert!(!results[2].1, "{:?}", results[2]);
    assert_eq!(std::fs::read_to_string(root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 {\n    42\n}\n");
    assert_eq!(agent.conversation.changed_files, ["src/lib.rs"]);
    // The read of r2 shows an old state now.
    assert_eq!(agent.conversation.by_rid("r2").unwrap().superseded_by.as_deref(), Some("r3"));
    let done = events.iter().find_map(|e| match e {
        AgentEvent::ToolDone { name, output, .. } if name == "edit" && !output.is_error => Some(output.clone()),
        _ => None,
    });
    assert!(done.unwrap().changes[0].diff.contains("+    42"));
    // Each request sends the whole history; the last one has six messages.
    let requests = mock.requests.lock().unwrap();
    assert_eq!(requests.len(), 4);
    assert_eq!(requests[3].messages.len(), 7);
    // The first user message carries the mode note.
    assert!(requests[0].messages[0].text().contains("permission mode is ask"));
    // The system prompt is the same in each request.
    assert!(requests.iter().all(|r| r.system == requests[0].system));
}

#[tokio::test]
async fn stale_read_is_refused() {
    let root = project("stale");
    let (mut agent, _) = agent(
        &root,
        Mode::Ask,
        vec![Mock::tool("t1", "read", json!({"path": "src/lib.rs"})), Mock::text("read")],
    );
    run(&mut agent, "read it", Answer::Deny).await;
    // Someone else changes the file.
    std::fs::write(root.join("src/lib.rs"), "pub fn answer() -> u32 { 7 }\n").unwrap();
    let (mut second, _) = agent_with(&agent, vec![
        Mock::tool("t2", "edit", json!({"changes": [{"op": "write", "path": "src/lib.rs", "content": "x"}]})),
        Mock::text("ok"),
    ]);
    run(&mut second, "overwrite it", Answer::Deny).await;
    let results = results(&second);
    let last = results.last().unwrap();
    assert!(last.1 && last.0.contains("changed"), "{last:?}");
    assert_eq!(std::fs::read_to_string(root.join("src/lib.rs")).unwrap(), "pub fn answer() -> u32 { 7 }\n");
}

/// A new agent on the same tool context and conversation, with new steps.
fn agent_with(old: &Agent, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    let mock = Arc::new(Mock::new(steps));
    let mut agent = Agent::new(mock.clone(), "opus", old.config.clone(), old.ctx.clone()).unwrap();
    agent.conversation = old.conversation.clone();
    (agent, mock)
}

#[tokio::test]
async fn permissions_by_mode() {
    let root = project("perm");
    let (mut agent, _) = agent(
        &root,
        Mode::ReadOnly,
        vec![
            Mock::tool("t1", "edit", json!({"changes": [{"op": "write", "path": "new.txt", "content": "x"}]})),
            Mock::tool("t2", "run", json!({"command": "touch made.txt"})),
            Mock::text("I cannot."),
        ],
    );
    run(&mut agent, "try", Answer::Once).await;
    let first = results(&agent);
    assert!(first[0].1 && first[0].0.contains("read-only"), "{:?}", first[0]);
    assert!(first[1].1 && first[1].0.contains("read-only"), "{:?}", first[1]);
    assert!(!root.join("new.txt").exists() && !root.join("made.txt").exists());

    // Edit mode: the command asks, and the answer is no.
    let (mut agent, _) = agent_with(&agent, vec![Mock::tool("t3", "run", json!({"command": "touch made.txt"})), Mock::text("ok")]);
    agent.set_mode(Mode::Ask);
    run(&mut agent, "try again", Answer::Deny).await;
    let last = results(&agent).pop().unwrap();
    assert!(last.1 && last.0.contains("did not permit"), "{last:?}");
    assert!(!root.join("made.txt").exists());

    // A path outside the project asks, also for a read.
    let (mut agent, _) = agent_with(&agent, vec![Mock::tool("t4", "read", json!({"path": "/etc/hostname"})), Mock::text("ok")]);
    run(&mut agent, "read outside", Answer::Deny).await;
    let last = results(&agent).pop().unwrap();
    assert!(last.1 && last.0.contains("did not permit"), "{last:?}");
}

#[tokio::test]
async fn parallel_reads_and_unknown_tools() {
    let root = project("parallel");
    let (mut agent, _) = agent(
        &root,
        Mode::Ask,
        vec![
            Mock::tools(&[
                ("a", "read", json!({"path": "src/lib.rs"})),
                ("b", "read", json!({"path": "src/other.rs"})),
                ("c", "nope", json!({})),
                ("d", "outline", json!({"path": "src/lib.rs"})),
            ]),
            Mock::text("Both read."),
        ],
    );
    let (end, _) = run(&mut agent, "read both", Answer::Deny).await;
    assert_eq!(end, TurnEnd::Done);
    // All results come back in one message, in the order of the calls.
    let message = &agent.conversation.messages[2];
    assert_eq!(message.role, Role::User);
    let ids: Vec<&str> = message.content.iter().filter_map(|b| if let Block::ToolResult { id, .. } = b { Some(id.as_str()) } else { None }).collect();
    assert_eq!(ids, ["a", "b", "c", "d"]);
    let results = results(&agent);
    assert!(results[2].1 && results[2].0.contains("no tool `nope`"));
    assert!(results[3].0.contains("function"), "{:?}", results[3]);
}

#[tokio::test]
async fn cancel_keeps_partial_work() {
    let root = project("cancel");
    let (mut agent, _) = agent(&root, Mode::Ask, vec![Step::Hang("Working on it".into())]);
    let cancel = Cancel::new();
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        trigger.cancel();
    });
    let end = agent.run("start", &cancel, &sender, &Fixed(Answer::Deny)).await;
    assert_eq!(end, TurnEnd::Cancelled);
    let last = agent.conversation.messages.last().unwrap();
    assert_eq!(last.role, Role::Assistant);
    assert!(last.text().contains("Working on it") && last.text().contains("[cancelled by the user]"));
    let totals = agent.ledger.totals();
    assert_eq!((totals.cancelled, totals.estimated), (1, 1));
    assert!(totals.cost_text().starts_with("unknown"), "an estimate has no price: {}", totals.cost_text());
}

#[tokio::test]
async fn cancel_stops_a_command() {
    let root = project("cancelcmd");
    let (mut agent, _) = agent(&root, Mode::Full, vec![Mock::tool("t1", "run", json!({"command": "sleep 30"})), Mock::text("never")]);
    let cancel = Cancel::new();
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let trigger = cancel.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(300)).await;
        trigger.cancel();
    });
    let started = std::time::Instant::now();
    let end = agent.run("wait", &cancel, &sender, &Fixed(Answer::Deny)).await;
    assert_eq!(end, TurnEnd::Cancelled);
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let last = results(&agent).pop().unwrap();
    assert!(last.0.contains("cancelled"), "{last:?}");
}

#[tokio::test]
async fn failure_returns_the_message() {
    let root = project("fail");
    let (mut agent, _) = agent(
        &root,
        Mode::Ask,
        vec![Step::Fail(ProviderError::Http { status: 401, message: "invalid x-api-key".into(), retryable: false }), Mock::text("hello")],
    );
    let (end, _) = run(&mut agent, "hi there", Answer::Deny).await;
    assert_eq!(end, TurnEnd::Failed { error: "HTTP 401: invalid x-api-key".into(), message: "hi there".into() });
    assert!(agent.conversation.messages.is_empty());
    assert_eq!(agent.ledger.totals().failed, 1);
    // The next message still carries the mode note.
    run(&mut agent, "hi again", Answer::Deny).await;
    assert!(agent.conversation.messages[0].text().contains("permission mode"));
}

/// A stream that breaks after message_start still counts its input, so
/// max_cost sees it.
#[tokio::test]
async fn a_broken_stream_keeps_its_usage() {
    let root = project("broken");
    let usage = crate::provider::Usage { input: Some(1_000_000), ..Default::default() };
    let broken = ProviderError::Network("connection reset".into()).with_usage(&usage);
    let (mut agent, _) = agent(&root, Mode::Ask, vec![Step::Fail(broken), Mock::text("hi")]);
    let (end, _) = run(&mut agent, "hi", Answer::Deny).await;
    assert_eq!(end, TurnEnd::Done, "the failure is retried");
    let totals = agent.ledger.totals();
    assert_eq!((totals.failed, totals.input), (1, 1_000_100));
    // 1M input at $4/M, then 100 input and 10 output.
    assert_eq!(totals.cost_text(), "$4.0006");
}

#[tokio::test]
async fn usage_is_priced_for_known_models() {
    let root = project("usage");
    let (mut agent, _) = agent(&root, Mode::Ask, vec![Mock::text("hi")]);
    run(&mut agent, "hi", Answer::Deny).await;
    let totals = agent.ledger.totals();
    // 100 input at $4/M and 10 output at $20/M.
    assert_eq!(totals.cost_text(), "$0.0006");
    assert_eq!(totals.cache_ratio(), None);
}

#[tokio::test]
async fn compaction_keeps_objectives_and_recall() {
    let root = project("compact");
    let big = "line\n".repeat(2000);
    std::fs::write(root.join("src/big.rs"), &big).unwrap();
    let (mut agent, _) = agent(
        &root,
        Mode::Ask,
        vec![Mock::tool("t1", "read", json!({"path": "src/big.rs"})), Mock::text("Read it."), Mock::text("Second answer.")],
    );
    run(&mut agent, "Objective: read the big file.", Answer::Deny).await;
    run(&mut agent, "Next step.", Answer::Deny).await;
    let report = agent.compact("test", true).unwrap();
    // The mock reports a small input count, so the estimate before the
    // compaction is not a real one. The stub is what counts here.
    assert_eq!(report.stubbed, 1, "{report:?}");
    let all: String = agent.conversation.messages.iter().map(|m| m.text()).collect();
    assert!(all.contains("Objective: read the big file."));
    let recalled = agent.ctx.recall.lock().unwrap().get("r1").cloned().unwrap().text;
    assert!(recalled.contains("2000  line"));
}

#[tokio::test]
async fn two_edits_in_a_row_need_no_new_read() {
    let root = project("twice");
    let (mut agent, _) = agent(
        &root,
        Mode::Ask,
        vec![
            Mock::tool("t1", "read", json!({"path": "src/lib.rs"})),
            Mock::tool("t2", "edit", json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": "41", "new": "42"}]})),
            Mock::tool("t3", "edit", json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": "42", "new": "43"}]})),
            Mock::text("Done."),
        ],
    );
    run(&mut agent, "twice", Answer::Deny).await;
    let results = results(&agent);
    assert!(!results[2].1, "the edit knows the revision that it wrote: {:?}", results[2]);
    assert!(std::fs::read_to_string(root.join("src/lib.rs")).unwrap().contains("43"));
}

#[tokio::test]
async fn a_mode_answer_applies_at_once() {
    let root = project("mode-answer");
    let steps = vec![
        Mock::tool("t1", "run", json!({"command": "frobnicate --version"})),
        Mock::tool("t2", "run", json!({"command": "git push origin main"})),
        Mock::text("done"),
    ];
    let (mut agent, _) = agent(&root, Mode::Ask, steps);
    // Auto: the unknown command runs under auto, confined where bubblewrap
    // works. The risky push asks again; the same mode again counts as a
    // denial.
    let (end, events) = run(&mut agent, "go", Answer::Mode(Mode::Auto)).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(agent.policy.mode, Mode::Auto, "the mode changed during the turn");
    let found = results(&agent);
    assert!(!found[0].0.contains("did not permit"), "the unknown command ran: {found:?}");
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Notice(text) if text.starts_with("Auto mode:"))), "the transcript shows the unknown command");
    assert!(found[1].1 && found[1].0.contains("Auto mode asked because `git push`"), "{found:?}");

    let steps = vec![Mock::tool("t1", "run", json!({"command": "true"})), Mock::text("done")];
    let (mut agent, _) = agent_with(&agent, steps);
    agent.policy.mode = Mode::Ask;
    let (_, _) = run(&mut agent, "again", Answer::Mode(Mode::Full)).await;
    assert_eq!(agent.policy.mode, Mode::Full);
    let last = results(&agent).pop().unwrap();
    assert!(!last.1, "full mode runs the command: {last:?}");
}

// piton: Chat.specificationFirst
/// Writes the offline runner of checks: `sh <runner> test -f src/x.rs` is a
/// test, and `sh <runner> build <command>` is a build.
pub(crate) fn check_runner() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let path = std::path::Path::new("/tmp/piton-check-runner.sh");
        let text = "case \"$1\" in build|tests) shift;; esac\n\"$@\"\n";
        if std::fs::read_to_string(path).ok().as_deref() != Some(text) {
            let temporary = path.with_extension(format!("{}", std::process::id()));
            std::fs::write(&temporary, text).unwrap();
            std::fs::rename(&temporary, path).unwrap();
        }
    });
}

pub(crate) fn spec_project(name: &str) -> PathBuf {
    check_runner();
    let root = project(name);
    std::fs::create_dir_all(root.join("spec")).unwrap();
    std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "export anchor Board:\n    description: A board of tasks.\n").unwrap();
    root
}

/// Installs bundled guidance packages, and the packages that they need,
/// into `tethers/`, as `piton tether guidance:<name>` does.
pub(crate) fn install_guidance(root: &Path, names: &[&str]) {
    let mut pending: Vec<String> = names.iter().map(|n| n.to_string()).collect();
    while let Some(name) = pending.pop() {
        let package = crate::guidance::bundled_packages().into_iter().find(|p| p.name == name).unwrap();
        let dir = root.join("tethers").join(package.install_name());
        if dir.exists() {
            continue;
        }
        for (path, text) in &package.files {
            if let Some(rest) = path.strip_prefix("lib/") {
                std::fs::create_dir_all(dir.join(rest).parent().unwrap()).unwrap();
                std::fs::write(dir.join(rest), text).unwrap();
            }
        }
        pending.extend(package.dependencies());
    }
}

pub(crate) fn spec_agent(root: &PathBuf, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    let (mut agent, mock) = agent(root, Mode::Full, Vec::new());
    agent.config.harness.spec_first = true;
    let mock2 = Arc::new(Mock::new(steps));
    let mut fresh = Agent::new(mock2.clone(), "opus", agent.config.clone(), agent.ctx.clone()).unwrap();
    fresh.approval.interactive = false;
    drop(mock);
    (fresh, mock2)
}

pub(crate) fn request_text(request: &crate::provider::Request) -> String {
    serde_json::to_string(&request.messages).unwrap()
}

pub(crate) fn tool_names(request: &crate::provider::Request) -> Vec<String> {
    request.tools.iter().map(|t| t.name.clone()).collect()
}

#[tokio::test]
async fn specification_drives_a_separate_implementation() {
    let root = spec_project("spec-driven");
    let task = json!({"changes": [{"op": "write", "path": "spec/tasks.pi", "content": "export anchor Task:\n    description: A task has one of three priorities, low, normal and high.\n"}]});
    let code = json!({"changes": [{"op": "write", "path": "src/priority.rs", "content": "pub enum Priority { Low, Normal, High }\n"}]});
    let steps = vec![
        Mock::tool("s1", "edit", code.clone()),
        Mock::tool("s2", "run", json!({"command": "echo x > src/sneak.rs"})),
        Mock::tool("s3", "begin_implementation", json!({})),
        Mock::tool("s4", "edit", task.clone()),
        Mock::tool("s5", "begin_implementation", json!({})),
        // The implementation context.
        Mock::tool("i0", "read", json!({"path": crate::session::data_dir().join("x.jsonl").to_string_lossy()})),
        Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "spec/more.pi", "content": "export anchor More:\n    description: x\n"}]})),
        Mock::tool("i2", "edit", code.clone()),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/priority.rs"})),
        Mock::done("Implemented the priorities."),
        // Back in the specification context.
        Mock::text("The priorities are implemented and checked."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "add task priorities please", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let found = results(&agent);
    let text = |i: usize| found[i].0.as_str();
    assert_eq!(found.len(), 5, "the implementation results are not in the conversation with the user: {found:?}");
    assert!(found[0].1 && text(0).contains("changes only .pi specification sources"), "{}", text(0));
    assert!(found[1].1 && text(1).contains("not a tool of the specification context"), "{}", text(1));
    assert!(!root.join("src/sneak.rs").exists());
    assert!(found[2].1 && text(2).contains("nothing is outstanding"), "{}", text(2));
    assert!(!found[3].1 && text(3).contains("the whole specification has no errors"), "{}", text(3));
    assert!(!found[4].1 && text(4).contains("Status: implemented") && text(4).contains("src/priority.rs"), "{}", text(4));
    assert!(root.join("src/priority.rs").exists() && !root.join("spec/more.pi").exists());
    let ledger = std::fs::read_to_string(root.join(".piton/chat/ledger.json")).unwrap();
    assert!(ledger.contains("spec/tasks.pi#Task"), "a completed handoff records the implemented state");

    let requests = mock.requests.lock().unwrap();
    let first = &requests[0];
    assert!(!tool_names(first).contains(&"run".to_string()) && tool_names(first).contains(&"begin_implementation".to_string()));
    assert!(first.system.contains("Your role: the specification author"));
    let implementation: Vec<&crate::provider::Request> = requests.iter().filter(|r| r.system.contains("Your role: the implementer")).collect();
    assert_eq!(implementation.len(), 6, "six requests of the implementation context");
    for request in &implementation {
        let body = request_text(request);
        assert!(!body.contains("add task priorities please"), "the implementer never gets the request of the user");
        assert!(!body.contains("s1") && !body.contains("s4"), "nor the calls of the specification context");
        assert!(tool_names(request).contains(&"run".to_string()) && !tool_names(request).contains(&"begin_implementation".to_string()));
    }
    let task = request_text(implementation[0]);
    assert!(task.contains("# Implementation task") && task.contains("three priorities, low, normal and high"), "{task}");
    let first_result = request_text(implementation[1]);
    assert!(first_result.contains("holds the conversation"), "the implementation cannot read the transcripts: {first_result}");
    let second = request_text(implementation[2]);
    assert!(second.contains("belongs to the specification"), "the implementation cannot change the specification: {second}");
    let after = &requests[requests.len() - 1];
    assert!(after.system.contains("Your role: the specification author") && request_text(after).contains("add task priorities please"));

    let phases: Vec<String> = events.iter().filter_map(|e| if let AgentEvent::Phase(p) = e { Some(p.clone()) } else { None }).collect();
    assert_eq!(phases, ["specification", "implementation", "verification", "specification"], "{phases:?}");
    assert!(events.iter().any(|e| matches!(e, AgentEvent::Status(s) if s.starts_with("implemented"))), "the status comes from the harness: {:?}", events.iter().filter(|e| matches!(e, AgentEvent::Status(_))).collect::<Vec<_>>());
}

#[tokio::test]
async fn bypasses_and_repairs() {
    let root = spec_project("spec-bypass");
    std::fs::write(root.join("spec/tasks.pi"), "export anchor Task:\n    description: A task has a title.\n").unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("spec/index.pi"), root.join("src/link.rs")).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink(root.join("src/lib.rs"), root.join("spec/code.pi")).unwrap();
    let steps = vec![
        // The specification context: a link into the code, a deletion of the
        // configuration, and a repair that the user refuses.
        Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "spec/code.pi", "content": "x"}]})),
        Mock::tool("a2", "edit", json!({"changes": [{"op": "delete", "path": "piton.config.pi"}]})),
        Mock::tool("a3", "repair_implementation", json!({"declarations": ["Task"], "defect": "The title is lost on save."})),
        Mock::text("The user did not approve."),
    ];
    let (mut agent, _) = spec_agent(&root, steps);
    // A repair asks in ask mode; full mode asks nothing.
    agent.set_mode(Mode::Ask);
    let (_, _) = run(&mut agent, "fix the title bug", Answer::Deny).await;
    let found = results(&agent);
    assert!(found[0].1 && found[0].0.contains("real location"), "{}", found[0].0);
    assert!(found[1].1 && found[1].0.contains("cannot be deleted") && root.join("piton.config.pi").exists(), "{}", found[1].0);
    assert!(found[2].1 && found[2].0.contains("approve"), "{}", found[2].0);

    let steps = vec![
        Mock::tool("b1", "repair_implementation", json!({"declarations": ["Task"], "defect": "The title is lost on save."})),
        Mock::tool("c1", "edit", json!({"changes": [{"op": "write", "path": "src/link.rs", "content": "x"}]})),
        Mock::tool("c2", "run", json!({"command": "printf 'export anchor Task:\\n    description: changed by a command.\\n' > spec/tasks.pi"})),
        Mock::tool("c3", "edit", json!({"changes": [{"op": "write", "path": "src/title.rs", "content": "pub fn keep() {}\n"}]})),
        Mock::done("done"),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "fix the title bug", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    let implementation: Vec<&crate::provider::Request> = requests.iter().filter(|r| r.system.contains("Your role: the implementer")).collect();
    let task = request_text(implementation[0]);
    assert!(task.contains("Repair the implementation") && task.contains("The title is lost on save.") && !task.contains("fix the title bug"), "{task}");
    let link = request_text(implementation[1]);
    assert!(link.contains("belongs to the specification"), "an edit through a link into the specification: {link}");
    let report = &results(&agent)[0].0;
    let changed = std::fs::read_to_string(root.join("spec/tasks.pi")).unwrap();
    if changed.contains("changed by a command") {
        // Without bubblewrap the command ran; the harness found the change.
        assert!(report.contains("the specification changed during the work"), "{report}");
        assert!(!root.join("src/title.rs").exists(), "no edit after the change");
    } else {
        assert!(request_text(implementation[2]).contains("Read-only file system"), "bubblewrap keeps the specification read-only");
    }
}

#[test]
fn only_the_user_turns_the_workflow_off() {
    let project = ProjectFile { profile: Some("reference".into()), ..ProjectFile::default() };
    let config = Config::build(UserFile::default(), project, "user".into(), None, &Default::default()).unwrap();
    assert!(config.harness.spec_first, "a project file cannot turn the workflow off");
    let config = Config::build(UserFile::default(), ProjectFile::default(), "user".into(), None, &crate::config::Overrides { profile: Some("reference".into()) }).unwrap();
    assert!(!config.harness.spec_first, "the command line can");
}

// piton: InstructionLibrary
/// Each Piton example of the guidance library compiles. Each example is one
/// project. A block replaces the file of its path, and a block marked
/// `added` appends to that file. The project must compile before each
/// replacement and at the end.
#[test]
fn authoring_examples_compile() {
    let library = crate::guidance::Library::bundled().unwrap();
    let mut count = 0;
    let mut checks = 0;
    let mut sources = 0;
    for entry in library.entries.iter().filter(|e| e.text.contains("```piton")) {
        sources += 1;
        let mut files: Vec<(String, String)> = Vec::new();
        for block in entry.text.split("```piton\n").skip(1) {
            let code = block.split("```").next().unwrap();
            let first = code.lines().next().and_then(|line| line.strip_prefix("// ")).unwrap_or_else(|| panic!("{}: each example names its file", entry.name));
            let path = first.split_whitespace().next().unwrap().trim_end_matches(',').to_string();
            assert!(path.starts_with("spec/") && path.ends_with(".pi"), "{}: each example names its file: {path}", entry.name);
            count += 1;
            match files.iter_mut().find(|(p, _)| *p == path) {
                Some((_, old)) if first.ends_with(", added") => old.push_str(&format!("\n{code}")),
                Some(_) => {
                    checks += 1;
                    compiles(&files, checks);
                    files.iter_mut().find(|(p, _)| *p == path).unwrap().1 = code.to_string();
                }
                None => files.push((path, code.to_string())),
            }
        }
        if !files.is_empty() {
            checks += 1;
            compiles(&files, checks);
        }
    }
    assert!(count >= 15 && sources >= 5, "the library has its examples: {count} blocks in {sources} entries");
}

/// The implementer guidance names the mechanics of the harness, and its
/// Rust example uses the API that piton-build has.
#[test]
fn implementation_guidance_comes_from_the_library() {
    let library = crate::guidance::Library::bundled().unwrap();
    let core = library.core_text(crate::guidance::Role::Implementer, "role", false);
    for needed in ["request_specification_change", "improvement", "piton_query"] {
        assert!(core.contains(needed), "the implementer core names {needed}");
    }
    assert!(library.get("SpecificationData").unwrap().text.contains("piton-build"));
    // The build practice of Rust is in the rust package now.
    let catalogue = crate::guidance::catalogue().unwrap();
    let rust_build = catalogue.iter().find(|e| e.name == "RustBuild").unwrap();
    assert_eq!(rust_build.origin, "guidance-rust");
    let scripts = catalogue.iter().find(|e| e.name == "BuildScripts").unwrap();
    assert!(rust_build.see.contains(&"BuildScripts".to_string()) && scripts.text.contains("rerun-if-changed") && scripts.origin == "guidance-rust");
    let lib = include_str!("../../piton-build/src/lib.rs");
    let rust = include_str!("../../piton-build/src/rust.rs");
    for name in ["pub fn load(", "pub fn object(", "pub fn str(", "pub fn error(", "pub fn write_if_changed("] {
        assert!(lib.contains(name), "piton-build has {name}");
    }
    for name in ["pub fn header(", "pub fn hex_bytes(", "pub fn const_name(", "pub fn out_dir("] {
        assert!(rust.contains(name), "piton-build::rust has {name}");
    }
}

/// Write the files into a new project, and make sure that they compile without errors.
fn compiles(files: &[(String, String)], index: usize) {
    let root = project(&format!("authoring-{index}"));
    std::fs::write(root.join("piton.config.pi"), crate::validity_tests::CONFIG).unwrap();
    for (path, code) in files {
        let path = root.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, code).unwrap();
    }
    let names = files.iter().map(|(p, _)| p.clone()).collect();
    let errors = piton_dev::tools::Tools::new(&root).errors(&names);
    assert!(errors.is_empty(), "example project {index}: {errors:?}");
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn web_tools_are_in_both_contexts_unless_off() {
    let root = spec_project("web-contexts");
    let (agent, _mock) = spec_agent(&root, Vec::new());
    for context in [crate::workflow::Context::Specification, crate::workflow::Context::Implementation] {
        let names: Vec<String> = agent.tool_specs_for(context).into_iter().map(|s| s.name).collect();
        for tool in crate::tools::web::NAMES.iter().chain(&["docs"]) {
            assert!(names.iter().any(|n| n == tool), "{tool} in the {} context: {names:?}", context.label());
        }
    }
    let mut settings = agent.ctx.web.settings();
    settings.mode = crate::web::Mode::Off;
    agent.ctx.web.set_settings(settings);
    let names: Vec<String> = agent.tool_specs().into_iter().map(|s| s.name).collect();
    assert!(!names.iter().any(|n| n.starts_with("web_")), "off removes the web tools: {names:?}");
    assert!(names.iter().any(|n| n == "docs"), "docs reads local files and stays");
}

/// A server that answers each request with one JSON body and counts the requests.
async fn json_server(body: &'static str) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = count.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buffer = [0u8; 4096];
            let _ = stream.read(&mut buffer).await;
            let response = format!("HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}", body.len());
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    (format!("http://{address}"), count)
}

#[tokio::test]
async fn searxng_search_runs_once_for_repeated_queries() {
    let (endpoint, requests) = json_server(r#"{"results": [{"title": "egui_wgpu::CallbackTrait", "url": "https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html", "content": "A callback trait for custom <b>WGPU</b> rendering."}]}"#).await;
    let settings = crate::web::Settings {
        selection: crate::web::Selection::One(crate::web::Provider::Searxng),
        endpoints: [(crate::web::Provider::Searxng, endpoint)].into(),
        ..Default::default()
    };
    let mut ctx = crate::tools::ToolContext::new(&project("web-search"));
    ctx.web = Arc::new(crate::web::Research::default());
    ctx.web.set_settings(settings);
    let tool = crate::tools::web::WebSearch;
    let cancel = Cancel::new();
    let input = json!({"query": "egui wgpu custom paint callback", "domains": ["docs.rs"]});
    use crate::tools::Tool;
    let (first, second) = tokio::join!(tool.run(&ctx, &input, &cancel), tool.run(&ctx, &input, &cancel));
    assert!(!first.is_error, "{}", first.content);
    assert!(first.content.contains("1. egui_wgpu::CallbackTrait\n   https://docs.rs/") && first.content.contains("custom WGPU rendering"), "{}", first.content);
    assert!(first.content.contains("site: operators") && first.content.contains("untrusted data"), "{}", first.content);
    assert_eq!(second.content.contains("1. egui_wgpu"), true);
    let third = tool.run(&ctx, &input, &cancel).await;
    assert!(third.summary.contains("cached"), "{}", third.summary);
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 1, "concurrent and repeated searches share one request");
    let usage = ctx.web.usage();
    assert_eq!(usage.searches["searxng"].0, 1);
    assert_eq!(usage.search_cache_hits, 2);
}

/// A server that answers with a function of the request text, and counts
/// the requests.
pub(crate) async fn http_server(answer: fn(usize, &str) -> String) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let count = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let counter = count.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let number = counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let mut buffer = vec![0u8; 16384];
            let read = stream.read(&mut buffer).await.unwrap_or(0);
            let request = String::from_utf8_lossy(&buffer[..read]).to_string();
            let response = answer(number, &request);
            let _ = stream.write_all(response.as_bytes()).await;
        }
    });
    (format!("http://{address}"), count)
}

pub(crate) fn http(status: &str, headers: &str, body: &str) -> String {
    format!("HTTP/1.1 {status}\r\n{headers}content-length: {}\r\nconnection: close\r\n\r\n{body}", body.len())
}

#[tokio::test]
async fn a_throttled_provider_fails_over_and_waits() {
    use crate::web::{Provider, Selection};
    // TinyFish answers 429 with Retry-After; SearXNG answers.
    let (tinyfish, tinyfish_requests) = http_server(|_, _| http("429 Too Many Requests", "retry-after: 30\r\ncontent-type: application/json\r\n", r#"{"error":{"code":"RATE_LIMIT_EXCEEDED"}}"#)).await;
    let (searxng, searxng_requests) = json_server(r#"{"results": [{"title": "wgpu", "url": "https://wgpu.rs", "content": "WebGPU in Rust."}]}"#).await;
    let settings = crate::web::Settings {
        priority: vec![Provider::Tinyfish, Provider::Searxng],
        endpoints: [(Provider::Tinyfish, format!("{tinyfish}/mcp")), (Provider::Searxng, searxng)].into(),
        ..Default::default()
    };
    let mut ctx = crate::tools::ToolContext::new(&project("web-failover"));
    ctx.web = Arc::new(crate::web::Research::default());
    ctx.web.set_settings(settings.clone());
    use crate::tools::Tool;
    let cancel = Cancel::new();
    let first = crate::tools::web::WebSearch.run(&ctx, &json!({"query": "wgpu render pass"}), &cancel).await;
    assert!(!first.is_error, "{}", first.content);
    assert!(first.summary.starts_with("@Switching tinyfish → searxng · rate limited"), "{}", first.summary);
    assert!(first.content.contains("changed from tinyfish to searxng: rate limited") && first.content.contains("Results of searxng"), "{}", first.content);
    let waiting = ctx.web.providers().into_iter().find(|p| p.provider == Provider::Tinyfish).unwrap();
    let cooldown = waiting.cooldown.expect("TinyFish waits");
    assert!(cooldown.until >= crate::web::store::now() + 25 && cooldown.reason == "rate limited", "Retry-After decides the wait: {cooldown:?}");
    // The session keeps SearXNG and skips TinyFish while it waits.
    let second = crate::tools::web::WebSearch.run(&ctx, &json!({"query": "wgpu surface"}), &cancel).await;
    assert!(!second.is_error && second.summary.contains("searxng") && !second.summary.starts_with("@Switching"), "{}", second.summary);
    assert_eq!(tinyfish_requests.load(std::sync::atomic::Ordering::SeqCst), 1, "a waiting provider gets no request");
    assert_eq!(searxng_requests.load(std::sync::atomic::Ordering::SeqCst), 2);
    // A pinned provider does not fail over, and its wait fails at once.
    ctx.web.set_settings(crate::web::Settings { selection: Selection::One(Provider::Tinyfish), ..settings.clone() });
    let pinned = crate::tools::web::WebSearch.run(&ctx, &json!({"query": "wgpu adapter"}), &cancel).await;
    assert!(pinned.is_error && pinned.content.contains("tinyfish waits in") && pinned.content.contains("/web fallback on"), "{}", pinned.content);
    assert_eq!(tinyfish_requests.load(std::sync::atomic::Ordering::SeqCst), 1);
    // With fallback, the selected provider is first and the others follow.
    ctx.web.set_settings(crate::web::Settings { selection: Selection::One(Provider::Tinyfish), fallback: true, ..settings });
    let fallback = crate::tools::web::WebSearch.run(&ctx, &json!({"query": "wgpu adapter"}), &cancel).await;
    assert!(!fallback.is_error && fallback.content.contains("Results of searxng"), "{}", fallback.content);
    let usage = ctx.web.usage();
    assert_eq!(usage.search_failures["tinyfish"], 1);
    assert!(usage.text().unwrap().contains("3 searxng searches (free)"), "{:?}", usage.text());
}

#[tokio::test]
async fn paid_providers_need_authorization() {
    use crate::web::Provider;
    let settings = crate::web::Settings { priority: vec![Provider::Brave, Provider::Tavily], ..Default::default() };
    let research = crate::web::Research::default();
    research.set_settings(settings);
    let error = research.search(&crate::web::Query { text: "x".into(), count: 3, domains: vec![], freshness: None }, &Cancel::new()).await.unwrap_err();
    assert!(error.starts_with("No search provider can search now."), "{error}");
}

#[tokio::test]
async fn documents_persist_revalidate_and_work_offline() {
    let cache = project("web-cache").join("cache");
    // Request 0: the page with an ETag and max-age=0. Request 1: a
    // conditional request, answered 304. Later: the server fails.
    let (server, requests) = http_server(|number, request| match number {
        0 => http("200 OK", "content-type: text/html\r\netag: \"v1\"\r\ncache-control: max-age=0\r\n", "<html><head><title>Guide</title></head><body><main><h1>Guide</h1><p>Use the paint callback.</p></main></body></html>"),
        1 if request.to_ascii_lowercase().contains("if-none-match: \"v1\"") => http("304 Not Modified", "etag: \"v1\"\r\n", ""),
        _ => http("503 Service Unavailable", "", "down"),
    })
    .await;
    let url = format!("{server}/guide");
    let cancel = Cancel::new();
    {
        let first = crate::web::Research::unguarded(Default::default(), crate::web::store::Store::at(&cache, 1 << 20));
        let document = first.fetch(&url, false, &cancel).await.unwrap();
        assert_eq!(document.origin, crate::web::Origin::Network);
        assert!(document.text.contains("paint callback"));
    }
    // Another session, as another process would, finds the copy on disk.
    let second = crate::web::Research::unguarded(Default::default(), crate::web::store::Store::at(&cache, 1 << 20));
    let disk = second.cached_document(&url).expect("the disk copy is fresh for 5 minutes");
    assert_eq!(disk.origin, crate::web::Origin::Disk);
    let revalidated = second.fetch(&url, true, &cancel).await.unwrap();
    assert_eq!(revalidated.origin, crate::web::Origin::Revalidated, "the ETag made a conditional request");
    let offline = crate::web::Research::unguarded(Default::default(), crate::web::store::Store::at(&cache, 1 << 20)).fetch(&url, true, &cancel).await.unwrap();
    assert_eq!(offline.origin, crate::web::Origin::Offline, "a server failure gives the cached copy");
    assert!(offline.offline_reason.as_deref().unwrap_or("").contains("503"));
    assert_eq!(requests.load(std::sync::atomic::Ordering::SeqCst), 3);
    assert_eq!(second.usage().revalidations, 1);
    // A repeated page in one conversation is not sent again.
    let mut ctx = crate::tools::ToolContext::new(&project("web-repeat"));
    ctx.web = Arc::new(crate::web::Research::unguarded(Default::default(), crate::web::store::Store::at(&cache, 1 << 20)));
    use crate::tools::Tool;
    let read = crate::tools::web::WebFetch.run(&ctx, &json!({"url": url}), &cancel).await;
    assert!(read.summary.starts_with("@Cached") && read.content.contains("paint callback"), "{} {}", read.summary, read.content);
    let again = crate::tools::web::WebFetch.run(&ctx, &json!({"url": url}), &cancel).await;
    assert!(again.content.contains("already got") && !again.content.contains("paint callback"), "{}", again.content);
    let forced = crate::tools::web::WebFetch.run(&ctx, &json!({"url": url, "again": true}), &cancel).await;
    assert!(forced.content.contains("paint callback"));
}

/// Real retrieval of public documentation. It needs the network, so it
/// runs only on request: cargo test -p piton-chat real_web -- --ignored --nocapture
#[tokio::test]
#[ignore]
async fn real_web_documentation_is_readable() {
    use crate::tools::Tool;
    let mut ctx = crate::tools::ToolContext::new(&project("web-real"));
    let cache = project("web-real-cache");
    ctx.web = Arc::new(crate::web::Research::new(Default::default(), crate::web::store::Store::at(&cache, 64 << 20)));
    let cancel = Cancel::new();
    // Search without configuration: TinyFish without a key.
    let search = crate::tools::web::WebSearch.run(&ctx, &json!({"query": "egui wgpu CallbackTrait paint", "domains": ["docs.rs"], "count": 3}), &cancel).await;
    println!("{}\n{}", search.summary, search.content);
    assert!(!search.is_error && search.content.contains("docs.rs"), "{}", search.content);
    // Local documentation of this workspace: Cargo.lock and the registry.
    let workspace = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap().to_path_buf();
    let local = crate::tools::docs::locate(&workspace, "htmd", None).unwrap();
    println!("htmd {:?} at {} · {:?}", local.version, local.dir.display(), local.url);
    assert!(local.url.as_deref().is_some_and(|u| u.starts_with("https://docs.rs/htmd/0.")));
    let std_docs = crate::tools::docs::locate(&workspace, "std", None);
    println!("std: {:?}", std_docs.as_ref().map(|p| (p.dir.clone(), p.url.clone())));
    let url = "https://docs.rs/egui-wgpu/latest/egui_wgpu/trait.CallbackTrait.html";
    let page = crate::tools::web::WebFetch.run(&ctx, &json!({"url": url}), &cancel).await;
    println!("{}\n{}", page.summary, &page.content[..page.content.len().min(2500)]);
    assert!(!page.is_error, "{}", page.content);
    assert!(page.content.contains("```rust") && page.content.contains("fn paint("), "the trait declaration is a Rust code block");
    let found = crate::tools::web::WebFind.run(&ctx, &json!({"url": url, "heading": "Command submission"}), &cancel).await;
    println!("{}\n{}", found.summary, &found.content[..found.content.len().min(1200)]);
    assert!(!found.is_error && found.content.contains("CommandEncoder"), "{}", found.content);
    assert_eq!(ctx.web.usage().fetches, 1, "web_find used the cached document");
    let big = crate::tools::web::WebFetch.run(&ctx, &json!({"url": "https://doc.rust-lang.org/std/vec/struct.Vec.html"}), &cancel).await;
    println!("{}\n{}", big.summary, &big.content[..big.content.len().min(1500)]);
    assert!(big.content.contains("Headings (offset):") && big.content.contains("More follows: call web_fetch with offset"), "a long page comes in pages");
    let raw = crate::tools::web::WebFetch.run(&ctx, &json!({"url": "https://raw.githubusercontent.com/emilk/egui/main/README.md"}), &cancel).await;
    println!("{}", raw.summary);
    assert!(!raw.is_error && raw.content.contains("Markdown"), "{}", &raw.content[..raw.content.len().min(500)]);
    // A public name that resolves to a loopback address is refused at connection time.
    let rebound = crate::tools::web::WebFetch.run(&ctx, &json!({"url": "http://localtest.me/"}), &cancel).await;
    println!("{}", rebound.content);
    assert!(rebound.is_error && rebound.content.contains("not a public address"), "{}", rebound.content);
    // A second session, as another process, reads the copy from the disk.
    let other = crate::web::Research::new(Default::default(), crate::web::store::Store::at(&cache, 64 << 20));
    let again = other.fetch(url, false, &cancel).await.unwrap();
    println!("second session: {:?}, {} requests", again.origin, other.usage().requests);
    assert_eq!(again.origin, crate::web::Origin::Disk);
    assert_eq!(other.usage().requests, 0);
    println!("{}", ctx.web.usage().text().unwrap_or_default());
    let _ = std::fs::remove_dir_all(&cache);
}

/// Writes the serialized requests of a demonstration to the directory of
/// `PITON_DEMO_DIR`, when it is set, for the report.
pub(crate) fn dump_requests(name: &str, agent: &Agent, requests: &[crate::provider::Request]) {
    let Some(dir) = std::env::var_os("PITON_DEMO_DIR") else { return };
    let dir = PathBuf::from(dir).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for (i, request) in requests.iter().enumerate() {
        let role = ["the independent reviewer", "the implementer", "the specification author"]
            .iter()
            .find(|r| request.system.contains(&format!("Your role: {r}")))
            .map(|r| r.rsplit(' ').next().unwrap())
            .unwrap_or("other");
        let body = crate::provider::serialize(agent.provider.protocol(), request);
        std::fs::write(dir.join(format!("{i:02}-{role}.json")), serde_json::to_string_pretty(&body).unwrap()).unwrap();
        std::fs::write(dir.join(format!("{i:02}-{role}.system.md")), &request.system).unwrap();
    }
}

// piton: InstructionLibrary.selection
/// The author prompt is compact and the same for each request. The
/// implementer of a Rust graphics project and of a TypeScript service with
/// authentication get different guidance, each with its reasons.
#[test]
fn guidance_is_selected_by_project_and_task() {
    use crate::guidance::{Role as G, Signals};
    let graphics = spec_project("guidance-graphics");
    install_guidance(&graphics, &["rust", "wgpu", "typescript", "security"]);
    std::fs::write(graphics.join("Cargo.toml"), "[package]\nname = \"glass\"\nversion = \"0.1.0\"\n\n[dependencies]\nwgpu = \"25\"\n").unwrap();
    std::fs::create_dir_all(graphics.join("src")).unwrap();
    std::fs::write(graphics.join("src/main.rs"), "fn main() {}\n").unwrap();
    let service = spec_project("guidance-service");
    install_guidance(&service, &["typescript", "networking", "security", "graphics"]);
    std::fs::write(service.join("package.json"), "{\"name\": \"svc\", \"dependencies\": {\"express\": \"5\", \"jsonwebtoken\": \"9\"}}\n").unwrap();
    std::fs::create_dir_all(service.join("src")).unwrap();
    // The helper writes Rust files; this project has none.
    std::fs::remove_file(service.join("src/lib.rs")).unwrap();
    std::fs::remove_file(service.join("src/other.rs")).unwrap();
    std::fs::write(service.join("src/index.ts"), "export const x = 1;\n").unwrap();
    let config = Config::merge(UserFile::default(), ProjectFile::default(), "user".into(), None);
    let model = config.model("opus").unwrap().clone();
    let mut names = Vec::new();
    for (root, task) in [(&graphics, "Implement the refraction of the glass material."), (&service, "Implement the login endpoint.")] {
        let ctx = crate::setup::tool_context(root, &config);
        let author = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Author, None, None);
        let tokens = crate::usage::estimate_tokens(&author.text());
        // The whole language reference is a part of it.
        assert!(tokens < 6_000, "the author prompt is compact: ~{tokens} tokens");
        assert!(!author.text().contains("Drawing application"), "the examples are on demand");
        assert!(author.text().contains("guidance_query"), "the author learns how to read more guidance");
        let mut signals = Signals::project(G::Implementer, &ctx, &model.id);
        signals.add_words(task);
        let implementer = crate::prompt::assemble(&config, &ctx, "opus", &model, G::Implementer, Some(signals), None);
        let selected: Vec<(String, String)> = implementer.selection.selected.iter().map(|s| (s.name.clone(), s.reason.clone())).collect();
        eprintln!("{}: {selected:?} dropped {:?}", root.display(), implementer.selection.dropped);
        // piton: InstructionLibrary.selection
        // Language and dependency are weak signals: they make guidance
        // available in the catalogue, not selected.
        let mut known = implementer.selection.names();
        assert!(implementer.selection.available.iter().all(|(a, _)| implementer.selection.catalogue.contains(a)), "available guidance leads the catalogue");
        known.extend(implementer.selection.available.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>());
        names.push(known);
        if let Some(dir) = std::env::var_os("PITON_DEMO_DIR") {
            let dir = PathBuf::from(dir).join("selection");
            std::fs::create_dir_all(&dir).unwrap();
            let name = root.file_name().unwrap().to_string_lossy().to_string();
            std::fs::write(dir.join(format!("{name}-author.md")), author.text()).unwrap();
            std::fs::write(dir.join(format!("{name}-implementer.md")), implementer.text()).unwrap();
            std::fs::write(dir.join(format!("{name}-selection.json")), serde_json::to_string_pretty(&json!({"selected": selected, "dropped": implementer.selection.dropped, "catalogue": implementer.selection.catalogue})).unwrap()).unwrap();
        }
    }
    assert!(names[0].contains(&"Rust".to_string()) && names[0].contains(&"Graphics".to_string()) && names[0].contains(&"Wgpu".to_string()), "{:?}", names[0]);
    assert!(names[1].contains(&"TypeScript".to_string()) && names[1].contains(&"Security".to_string()), "{:?}", names[1]);
    assert!(!names[0].contains(&"TypeScript".to_string()) && !names[1].contains(&"Graphics".to_string()) && !names[1].contains(&"Rust".to_string()));
}

// piton: InstructionLibrary.tools
/// The author finds and reads guidance on demand. Retrieval is recorded
/// and grants nothing.
#[tokio::test]
async fn guidance_is_retrieved_on_demand() {
    let root = spec_project("guidance-demand");
    let steps = vec![
        Mock::tool("g1", "guidance_search", json!({"query": "data modeling"})),
        Mock::tool("g2", "guidance_query", json!({"name": "DataModeling"})),
        Mock::tool("g3", "guidance_query", json!({"name": "DrawingApplication.organized"})),
        Mock::text("Read."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "how should I model my data?", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let found = results(&agent);
    assert!(found[0].0.contains("DataModeling"), "{}", found[0].0);
    assert!(found[1].0.contains("grants no tool or permission") && found[1].0.len() > 400, "{}", found[1].0);
    assert!(found[2].0.contains("spec/Sketchpad.pi"), "a property of an example: {}", found[2].0);
    assert_eq!(*agent.ctx.retrieved.lock().unwrap(), vec!["DataModeling".to_string(), "DrawingApplication.organized".to_string()]);
}

// piton: ExecutionBrief
// piton: IndependentReview
/// The brief of the user reaches the implementer and the reviewer, not the
/// specification. The reviewer works in a third context without the
/// conversation or the claims of the implementer, cannot change files, and
/// its findings go back to the implementer. A finding that comes back
/// after a correction is a blocker, and the handoff is not acknowledged.
#[tokio::test]
async fn brief_and_independent_review() {
    let root = spec_project("review-cycle");
    let spec = json!({"changes": [{"op": "write", "path": "spec/greeting.pi", "content": "export anchor Greeting:\n    description: The program greets the user by name, and greets a missing name as stranger.\n"}]});
    let code = |text: &str| json!({"changes": [{"op": "write", "path": "src/greet.rs", "content": text}]});
    let finding = json!({"category": "missing", "significance": "high", "declaration": "Greeting.description", "location": "src/greet.rs:1", "condition": "greet is called with an empty name", "explanation": "A missing name is not greeted as stranger.", "evidence": "greet returns format!(\"Hello {name}\") for an empty name.", "correction": "Return Hello stranger for an empty name."});
    let steps = vec![
        // The author.
        Mock::tool("a1", "set_execution_brief", json!({"verification": "skip", "no_commit": true, "review": "always"})),
        Mock::tool("a2", "edit", spec),
        Mock::tool("a3", "begin_implementation", json!({})),
        // The implementer.
        Mock::tool("i1", "run", json!({"command": "cargo test"})),
        Mock::tool("i2", "run", json!({"command": "git commit -am greeting"})),
        Mock::tool("i3", "edit", code("pub fn greet(name: &str) -> String { format!(\"Hello {name}\") }\n")),
        Mock::done("I am confident that this implementation is perfect."),
        // The reviewer, round 1.
        Mock::tool("r1", "edit", code("pub fn greet() {}\n")),
        Mock::tool("r2", "run", json!({"command": "touch src/created.rs"})),
        Mock::tool("r3", "submit_review", json!({"summary": "The empty name case is missing.", "findings": [finding.clone()]})),
        // The implementer corrects nothing that matters.
        Mock::tool("i4", "edit", code("pub fn greet(name: &str) -> String { format!(\"Hello {name}!\") }\n")),
        Mock::text("I disagree with the finding."),
        // The reviewer, round 2: the same finding.
        Mock::tool("r4", "submit_review", json!({"summary": "The finding stands.", "findings": [finding]})),
        // The author.
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.config.harness.review.rounds = Some(3);
    let (end, events) = run(&mut agent, "make it greet people; skip the tests for now and do not commit", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("review-cycle", &agent, &requests);
    let role = |r: &crate::provider::Request, name: &str| r.system.contains(&format!("Your role: {name}"));
    let author: Vec<_> = requests.iter().filter(|r| role(r, "the specification author")).collect();
    let implementer: Vec<_> = requests.iter().filter(|r| role(r, "the implementer")).collect();
    let reviewer: Vec<_> = requests.iter().filter(|r| role(r, "the independent reviewer")).collect();
    assert_eq!((author.len(), implementer.len(), reviewer.len()), (4, 7, 4), "the three contexts");

    // The brief reaches the implementer and the reviewer, never the specification.
    for r in &author {
        assert!(!r.system.contains("# Execution brief"));
    }
    for r in implementer.iter().chain(&reviewer) {
        assert!(r.system.contains("# Execution brief") && r.system.contains("Tests: skipped by request"), "{}", r.system);
    }
    let spec_text = std::fs::read_to_string(root.join("spec/greeting.pi")).unwrap();
    assert!(!spec_text.contains("skip") && !spec_text.contains("commit"));
    let second = request_text(implementer[1]);
    assert!(second.contains("skip tests"), "the brief refuses the check: {second}");
    let third = request_text(implementer[2]);
    assert!(third.contains("not to commit"), "the brief refuses the commit: {third}");

    // The reviewer gets facts, not the conversation or the claims.
    for r in &reviewer {
        let body = request_text(r);
        assert!(!body.contains("make it greet people") && !body.contains("I am confident") && !body.contains("I disagree"), "{body}");
        assert!(!tool_names(r).contains(&"edit".to_string()) && tool_names(r).contains(&"submit_review".to_string()));
    }
    let packet = request_text(reviewer[0]);
    assert!(packet.contains("+pub fn greet") && packet.contains("greets a missing name as stranger") && packet.contains("Verification was skipped by request"), "{packet}");
    assert!(packet.contains("No check ran") && !packet.contains("`cargo test`: failed"), "a refused check is not a failed check: {packet}");
    let refused = request_text(reviewer[1]);
    assert!(refused.contains("not a tool of the review context"), "{refused}");
    let refused = request_text(reviewer[2]);
    assert!(refused.contains("only check commands"), "{refused}");
    assert!(!root.join("src/created.rs").exists());
    assert!(request_text(reviewer[3]).contains("Round 2 of the review") || request_text(reviewer[3]).contains("Findings of the last round"));

    // The finding goes back to the implementer, in its own conversation.
    let correction = request_text(implementer[5]);
    assert!(correction.contains("[Harness: independent review round 1") && correction.contains("stranger"), "{correction}");

    // The repeated finding is a blocker; nothing is acknowledged.
    let report = results(&agent).into_iter().find(|(r, _)| r.contains("Implementation report")).unwrap().0;
    assert!(report.contains("Unresolved review findings") && report.contains("Blockers") && report.contains("skipped by request"), "{report}");
    assert!(!root.join(".piton/baseline.json").exists() || !std::fs::read_to_string(root.join(".piton/baseline.json")).unwrap().contains("Greeting"));
    let phases: Vec<String> = events.iter().filter_map(|e| if let AgentEvent::Phase(p) = e { Some(p.clone()) } else { None }).collect();
    assert_eq!(phases, ["specification", "implementation", "review", "correcting findings", "review", "specification"], "{phases:?}");

    // piton: ContextInspector.contexts
    // The inspector keeps a view of each context, never merged, and the
    // view of the context that ran last is the current one.
    let inspector = agent.inspector.lock().unwrap();
    let roles: Vec<&str> = inspector.views.iter().map(|v| v.role.as_str()).collect();
    for role in ["author", "implementer", "reviewer"] {
        assert!(roles.contains(&role), "{roles:?}");
    }
    assert_eq!(inspector.current.as_deref(), Some("author"));
    let role_item = |role: &str| inspector.view(role).unwrap().items.iter().find(|i| i.group == crate::inspect::Group::Role).map(|i| i.name.clone());
    assert_eq!(role_item("author").as_deref(), Some("Author"));
    assert_eq!(role_item("implementer").as_deref(), Some("Implementer"));
    assert_eq!(role_item("reviewer").as_deref(), Some("Reviewer"));
    let brief = |role: &str| inspector.view(role).unwrap().items.iter().any(|i| i.group == crate::inspect::Group::Brief);
    assert!(!brief("author") && brief("implementer") && brief("reviewer"));
    drop(inspector);
    let roles: Vec<String> = agent.ledger.by_role().into_iter().map(|(r, _)| r).collect();
    assert_eq!(roles, ["author", "implementer", "reviewer"]);
}

/// A clean review completes the handoff and acknowledges it. Review mode
/// off and a small change in auto mode skip the review with a reason.
#[tokio::test]
async fn clean_review_and_skipped_review() {
    let root = spec_project("review-clean");
    let spec = json!({"changes": [{"op": "write", "path": "spec/greeting.pi", "content": "export anchor Greeting:\n    description: The program greets the user.\n"}]});
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", spec),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "src/greet.rs", "content": "pub fn greet() -> &'static str { \"Hello\" }\n"}]})),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/greet.rs"})),
        Mock::done("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "The change implements the greeting.", "findings": []})),
        Mock::text("Reported."),
    ];
    let (mut agent, _mock) = spec_agent(&root, steps);
    let (end, _) = run(&mut agent, "greet", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let report = results(&agent).into_iter().find(|(r, _)| r.contains("Implementation report")).unwrap().0;
    assert!(report.contains("Status: implemented Greeting") && report.contains("no actionable finding") && report.contains("Claimed by the implementer and recorded"), "{report}");
    assert!(agent.workflow.brief.is_some(), "the brief lasts for the user message");
    let (_, _) = run(&mut agent, "thanks", Answer::Once).await;
    assert!(agent.workflow.brief.is_none(), "a new user message starts without it");
}


// piton: spec/scope/tooling/cli/ChatGuidance.pi#ProjectGuidance
// piton: ContextInspector.grounding
/// Project guidance and installed packages reach the author with the task,
/// at the message boundary. A retrieval and a compaction change the states
/// in the inspector, and each loaded entry is in the serialized request.
#[tokio::test]
async fn project_guidance_reaches_the_task_and_the_inspector() {
    use crate::inspect::State;
    let root = spec_project("guidance-kernel");
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"kernel\"\nversion = \"0.1.0\"\n\n[dependencies]\nnalgebra = \"0.33\"\n").unwrap();
    std::fs::write(root.join("spec/index.pi"), "export anchor Geometry:\n    description: Exact solid geometry.\n    BooleanOperations: Union and difference of closed meshes.\n").unwrap();
    std::fs::create_dir_all(root.join("spec/guidance")).unwrap();
    std::fs::write(
        root.join("spec/guidance/kernel.pi"),
        "use @piton/guidance\n\nfrom ../index import Geometry\n\nexport project-guidance KernelArchitecture:\n    summary: How the kernel is layered.\n    roles: [author, implementer, reviewer]\n    appliesTo: [@{Geometry.BooleanOperations}]\n    layers:\n        - predicates.rs holds every exact decision.\n\nexport project-guidance ErrorHandling:\n    summary: Kernel errors are values.\n    always: true\n    rules:\n        - Return KernelError with the ids of the failure.\n",
    )
    .unwrap();
    install_guidance(&root, &["rust", "computational-geometry"]);
    let steps = vec![
        Mock::tool("g1", "guidance_query", json!({"name": "RobustPredicates"})),
        Mock::text("Noted."),
        Mock::text("Thanks."),
        Mock::text("Fine."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let library = agent.ctx.library();
    assert_eq!(library.get("KernelArchitecture").unwrap().origin, "project");
    assert_eq!(library.get("ComputationalGeometry").unwrap().origin, "guidance-computational-geometry");
    assert!(library.recommended.is_empty() || library.recommended.iter().all(|(n, _)| n != "guidance-rust"));
    // The always guidance is in the stable prompt; the task guidance is not.
    assert!(agent.system.contains("Return KernelError") && !agent.system.contains("predicates.rs holds"));

    let (end, _) = run(&mut agent, "Make BooleanOperations robust for the intersection of nearly coplanar faces.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    let first = request_text(&requests[0]);
    assert!(first.contains(crate::inspect::TASK_GUIDANCE) && first.contains("predicates.rs holds"), "{first}");
    // The dependency nalgebra is a weak signal: the package guidance is
    // available in the catalogue, and its text is not in the stable prompt.
    assert!(!agent.system.contains("degenerate input") && agent.system.contains("ComputationalGeometry"), "{}", agent.system);
    assert_eq!(requests[0].system, agent.system, "the author prefix stays the same");
    {
        let inspector = agent.inspector.lock().unwrap();
        let view = inspector.view("author").unwrap();
        let state = |name: &str| view.items.iter().find(|i| i.name == name).map(|i| i.state);
        assert_eq!(state("KernelArchitecture"), Some(State::Selected), "{:?}", view.items.iter().map(|i| (&i.name, i.state)).collect::<Vec<_>>());
        assert_eq!(state("RobustPredicates"), Some(State::Retrieved));
        assert!(view.items.iter().find(|i| i.name == "KernelArchitecture").unwrap().reason.contains("applies to Geometry.BooleanOperations"));
        // Each loaded entry is in the body that the provider got.
        let body = crate::provider::serialize("anthropic", requests.last().unwrap()).to_string();
        for item in view.items.iter().filter(|i| i.guidance && i.state.loaded()) {
            let escaped = serde_json::to_string(&item.text).unwrap();
            assert!(body.contains(&escaped[1..escaped.len() - 1]), "{} is in the request", item.name);
        }
        assert!(view.tokens.available > view.tokens.selected, "the library is larger than the context");
    }
    // A second message that names nothing new gets no task guidance again.
    let (end, _) = run(&mut agent, "Thanks, keep going.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(!request_text(mock.requests.lock().unwrap().last().unwrap()).ends_with(crate::inspect::TASK_GUIDANCE));
    // A compaction removes the task guidance; the summary names it.
    agent.compact("test", true);
    let (end, _) = run(&mut agent, "ok", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let inspector = agent.inspector.lock().unwrap();
    let view = inspector.view("author").unwrap();
    let item = view.items.iter().find(|i| i.name == "KernelArchitecture").unwrap();
    assert_eq!(item.state, State::Compacted, "{}", item.via);
    assert!(item.via.contains("summary names it"), "{}", item.via);
}

// piton: GuidancePackages.recommendation
/// A project that matches a package that it did not install gets a
/// recommendation, and nothing changes in the project.
#[test]
fn a_matching_package_is_recommended_and_not_installed() {
    let root = spec_project("guidance-recommend");
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"viewer\"\nversion = \"0.1.0\"\n\n[dependencies]\nwgpu = \"25\"\n").unwrap();
    install_guidance(&root, &["rust"]);
    let config_before = std::fs::read_to_string(root.join("piton.config.pi")).unwrap();
    let (agent, _) = spec_agent(&root, vec![]);
    let library = agent.ctx.library();
    let names: Vec<&str> = library.recommended.iter().map(|(n, _)| n.as_str()).collect();
    assert!(names.contains(&"guidance-wgpu") && !names.contains(&"guidance-rust"), "{names:?}");
    assert!(!root.join("tethers/guidance-wgpu").exists());
    assert_eq!(std::fs::read_to_string(root.join("piton.config.pi")).unwrap(), config_before);
}
