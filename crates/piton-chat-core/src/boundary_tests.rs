//! The end of an implementation pass. A scripted provider calls tools that
//! the final accounting does not have. The project must stay as it is.
//!
//! piton: ImplementationLifecycle.completionBoundary

#![cfg(test)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{AgentEvent, Approver, TurnEnd};
use crate::grounding_tests::{outcome, project};
use crate::live::{Change, Queue};
use crate::permissions::{Action, Answer, Mode};
use crate::provider::mock::{Mock, Step};
use crate::provider::Request;
use crate::renewal_tests::write;
use crate::tests::{request_text, run, spec_agent, tool_names};
use crate::workflow::REPORTING_TOOLS;

const SPEC: &str = "export anchor TaskTitle:\n    description: A title has at most 80 characters.\n\nexport anchor TaskUndo:\n    description: The user can undo the last change.\n";
const TITLE: &str = "pub fn check_title(text: &str) -> bool { text.chars().count() <= 80 }\n";

fn both() -> Vec<String> {
    ["TaskTitle", "TaskUndo"].map(String::from).to_vec()
}

/// The files of the project with their text, without the state of the
/// harness.
fn files(root: &Path) -> BTreeMap<String, String> {
    fn walk(dir: &Path, root: &Path, out: &mut BTreeMap<String, String>) {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            let name = path.strip_prefix(root).unwrap().display().to_string();
            if name.starts_with(".piton") {
                continue;
            }
            if path.is_dir() {
                walk(&path, root, out);
            } else {
                out.insert(name, String::from_utf8_lossy(&std::fs::read(&path).unwrap()).into_owned());
            }
        }
    }
    let mut out = BTreeMap::new();
    walk(root, root, &mut out);
    out
}

fn start() -> Vec<Step> {
    vec![
        Mock::tool("r", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("s", "edit", write("spec/index.pi", SPEC)),
        Mock::tool("h", "begin_implementation", json!({})),
        Mock::tool("e", "edit", write("src/title.rs", TITLE)),
    ]
}

/// Each way to change the project or to start a command, alone and in a
/// batch with an allowed read.
fn forbidden() -> Vec<Step> {
    vec![
        Mock::tool("f1", "edit", write("src/late.rs", "pub fn late() {}\n")),
        Mock::tool("f2", "run", json!({"command": "echo late > late.txt"})),
        Mock::tool("f3", "process", json!({"action": "start", "command": "echo late > process.txt"})),
        Mock::tool("f4", "return_to_specification", json!({"reason": "The text is unclear."})),
        Mock::tool("f5", "write_file", json!({"path": "src/late.rs", "content": "pub fn late() {}\n"})),
        Mock::tool("f6", "edit", json!({"changes": [{"op": "write", "path": "src/late.rs", "draft": "d1"}]})),
        Mock::tools(&[
            ("f7", "edit", write("src/late.rs", "pub fn late() {}\n")),
            ("f8", "read", json!({"path": "src/title.rs"})),
            ("f9", "run", json!({"command": "echo late > late.txt"})),
            ("f10", "begin_implementation", json!({})),
        ]),
    ]
}

fn accounting(id: &str) -> Step {
    Mock::tool(
        id,
        "report_implementation",
        json!({"groups": [
            {"declarations": ["TaskTitle"], "state": "implemented", "explanation": "The limit is in check_title.", "files": ["src/title.rs"]},
            {"declarations": ["TaskUndo"], "state": "open", "explanation": "The undo does not exist."},
        ]}),
    )
}

/// The content and the error flag of the result of one call.
fn result(requests: &[Request], id: &str) -> (String, bool) {
    let block = requests.iter().flat_map(|r| &r.messages).flat_map(|m| &m.content).find_map(|b| match b {
        crate::provider::Block::ToolResult { id: i, content, is_error, .. } if i == id => Some((content.clone(), *is_error)),
        _ => None,
    });
    block.unwrap_or_else(|| panic!("no result of {id}"))
}

fn refused(requests: &[Request], id: &str) {
    let (text, error) = result(requests, id);
    assert!(error && text.contains("the work is over"), "{id}: {text}");
}

/// The requests of the implementer after the boundary offer only the report
/// and the readers.
fn restricted(request: &Request) {
    let names = tool_names(request);
    assert!(names.iter().any(|n| n == "report_implementation" || n == "begin_implementation") && names.iter().any(|n| n == "read"), "{names:?}");
    for name in &names {
        assert!(["report_implementation", "begin_implementation"].contains(&name.as_str()) || REPORTING_TOOLS.contains(&name.as_str()), "{name} is offered");
    }
}

/// The harness asks for the accounting. A failed check before it stays
/// visible, and nobody asks to run it again.
#[tokio::test]
async fn the_final_accounting_refuses_each_change() {
    let root = project("boundary", &[]);
    std::fs::write(root.join("check.sh"), "echo run >> /dev/null\necho 'test result: FAILED. 1 passed; 1 failed'\nexit 1\n").unwrap();
    let mut steps = start();
    steps.push(Mock::tool("c", "run", json!({"command": "sh /tmp/piton-check-runner.sh tests sh check.sh"})));
    steps.push(Mock::text("Finished."));
    // The harness asked for the failed check. The worker ends anyway.
    steps.push(Mock::text("Finished."));
    let before = std::sync::Arc::new(std::sync::Mutex::new(BTreeMap::new()));
    let (seen, at) = (before.clone(), root.clone());
    let mut late = forbidden();
    let first = late.remove(0);
    steps.push(Step::Before(Box::new(move || *seen.lock().unwrap() = files(&at)), Box::new(first)));
    steps.extend(late);
    steps.push(accounting("a"));
    steps.push(Mock::text("All is complete and tested."));
    steps.push(Mock::text("Reported."));
    crate::tests::check_runner();
    let (mut agent, mock) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "build it", Answer::Always).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(files(&root), *before.lock().unwrap(), "nothing changed after the boundary");
    ["f1", "f2", "f3", "f4", "f5", "f6", "f7", "f9", "f10"].iter().for_each(|id| refused(&requests, id));
    assert!(result(&requests, "f8").0.contains("check_title"), "a read runs");
    assert!(agent.reliability.drafts.drafts.is_empty(), "no draft appears");
    let at = requests.iter().position(|r| request_text(r).contains("has no accounting of")).expect("the request for the accounting");
    let own: Vec<&Request> = requests[at..].iter().filter(|r| r.system.contains("Your role: the implementer")).collect();
    assert!(own.len() > 8);
    own.iter().for_each(|r| restricted(r));
    let nudge = own[0].messages.last().unwrap().user_text();
    assert!(!nudge.contains("Run on the current files") && nudge.contains("edits and commands no longer run"), "{nudge}");
    let ended = outcome(&root, &events, Vec::new(), &both());
    assert_eq!(ended.open, both(), "the failed check covers the whole project");
    assert!(ended.status.contains("check.sh"), "the failed check stays visible: {}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
}

fn push(queue: &Queue, step: Step) -> Step {
    let queue = queue.clone();
    Step::Before(Box::new(move || queue.lock().unwrap().push(Change::Report)), Box::new(step))
}

/// `/report` comes while the model writes an answer. The calls of that
/// answer come from a request that still offered them.
#[tokio::test]
async fn a_call_of_an_earlier_request_does_not_run() {
    let root = project("boundary-live", &[]);
    let (mut agent, _) = spec_agent(&root, Vec::new());
    let mut steps = start();
    steps.push(push(&agent.live, Mock::tools(&[("f1", "edit", write("src/late.rs", "x\n")), ("f2", "run", json!({"command": "echo late > late.txt"}))])));
    steps.push(accounting("a"));
    steps.push(Mock::text("Reported."));
    steps.push(Mock::text("Reported."));
    let mock = Arc::new(Mock::new(steps));
    agent.provider = mock.clone();
    let (end, events) = run(&mut agent, "build it", Answer::Always).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap().clone();
    assert!(tool_names(&requests[4]).contains(&"edit".into()), "the request before offered the edit");
    ["f1", "f2"].iter().for_each(|id| refused(&requests, id));
    assert!(!root.join("src/late.rs").exists() && !root.join("late.txt").exists());
    restricted(&requests[5]);
    let ended = outcome(&root, &events, Vec::new(), &both());
    assert_eq!(ended.closed, ["TaskTitle"], "{}", ended.status);
    assert!(!events.iter().any(|e| matches!(e, AgentEvent::Workflow(l) if l.contains("review round"))), "no review starts");
    assert!(!agent.workflow.reporting(), "the next turn can work again");
    let _ = std::fs::remove_dir_all(&root);
}

/// The user ends the work while a question of an edit waits, then allows
/// the edit.
#[tokio::test]
async fn an_answer_after_the_end_allows_nothing() {
    struct Late(Queue);
    impl Approver for Late {
        fn ask<'a>(&'a self, action: &'a Action, _: Option<&'a str>) -> crate::provider::BoxFuture<'a, Answer> {
            Box::pin(async move {
                if format!("{action:?}").contains("late") {
                    self.0.lock().unwrap().push(Change::Report);
                }
                Answer::Once
            })
        }
    }
    let root = project("boundary-ask", &[]);
    let mut steps = start();
    steps.push(Mock::tool("f2", "run", json!({"command": "echo late > late.txt"})));
    steps.push(accounting("a"));
    steps.push(Mock::text("Reported."));
    steps.push(Mock::text("Reported."));
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.approval.interactive = true;
    agent.set_mode(Mode::Ask);
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let approver = Late(agent.live.clone());
    let end = agent.run("build it", &piton_source::process::Cancel::new(), &sender, &approver).await;
    assert_eq!(end, TurnEnd::Done);
    refused(&mock.requests.lock().unwrap(), "f2");
    assert!(!root.join("late.txt").exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// A recovered worker: the code exists, and the user asks only for the
/// report. The author cannot change the specification or repair, and the
/// handoff takes the outstanding work.
#[tokio::test]
async fn a_report_turn_reads_and_accounts_without_a_change() {
    for by_user in [true, false] {
        let root: PathBuf = project(if by_user { "boundary-user" } else { "boundary-brief" }, &[]);
        // The first turn stops before its accounting.
        let mut steps = start();
        steps.push(Step::Fail(crate::provider::ProviderError::Protocol("the network is gone".into())));
        let (mut agent, _) = spec_agent(&root, steps);
        let _ = run(&mut agent, "build it", Answer::Always).await;
        let before = files(&root);
        // The work of the earlier turn counts at its exact place.
        let exact = Mock::tool(
            "a",
            "report_implementation",
            json!({"groups": [
                {"declarations": ["TaskTitle"], "state": "satisfied", "explanation": "The limit is there.", "evidence": [{"path": "src/title.rs", "symbol": "check_title"}]},
                {"declarations": ["TaskUndo"], "state": "open", "explanation": "The undo does not exist."},
            ]}),
        );
        let mut steps = Vec::new();
        if !by_user {
            steps.push(Mock::tool("b", "set_execution_brief", json!({"report_only": true})));
        }
        steps.extend([
            Mock::tool("f1", "edit", write("spec/late.pi", "export anchor Late:\n    description: x\n")),
            Mock::tool("f2", "repair_implementation", json!({"declarations": ["TaskTitle"], "reason": "It fails."})),
            Mock::tool("f3", "run", json!({"command": "echo late > late.txt"})),
            Mock::tool("h", "begin_implementation", json!({})),
            Mock::tool("f4", "edit", write("src/late.rs", "x\n")),
            Mock::tool("ok", "read", json!({"path": "src/title.rs"})),
            exact,
            Mock::text("Reported."),
            Mock::text("Reported."),
        ]);
        let (mut agent, mock) = spec_agent(&root, steps);
        if by_user {
            agent.end_work();
        }
        let (end, events) = run(&mut agent, crate::brief::REPORT, Answer::Always).await;
        assert_eq!(end, TurnEnd::Done);
        let requests = mock.requests.lock().unwrap().clone();
        ["f1", "f2", "f3", "f4"].iter().for_each(|id| refused(&requests, id));
        assert_eq!(files(&root), before);
        requests[if by_user { 0 } else { 1 }..].iter().for_each(restricted);
        let ended = outcome(&root, &events, Vec::new(), &both());
        assert_eq!(ended.closed, ["TaskTitle"], "{}", ended.status);
        let _ = std::fs::remove_dir_all(&root);
    }
}

/// A cancel during the accounting stops the work and closes nothing.
#[tokio::test]
async fn a_cancel_closes_nothing() {
    let root = project("boundary-cancel", &[]);
    let mut steps = start();
    let cancel = piton_source::process::Cancel::new();
    let stop = cancel.clone();
    steps.push(accounting("a"));
    steps.push(Step::Before(Box::new(move || stop.cancel()), Box::new(Step::Hang("All".into()))));
    let (mut agent, _) = spec_agent(&root, steps);
    let (sender, _receiver) = tokio::sync::mpsc::unbounded_channel();
    let end = agent.run("build it", &cancel, &sender, &crate::agent::Fixed(Answer::Always)).await;
    assert_eq!(end, TurnEnd::Cancelled);
    let ledger = crate::ledger::Ledger::load(&root).unwrap().unwrap();
    assert_eq!(ledger.obligations(&piton_dev::tools::Tools::new(&root).snapshot()).len(), 2, "both stay");
    let _ = std::fs::remove_dir_all(&root);
}

/// A failed check before the accounting does not end the work: the worker
/// corrects it, and then both declarations close.
#[tokio::test]
async fn an_implementation_corrects_errors_before_the_accounting() {
    crate::tests::check_runner();
    let root = project("boundary-fix", &[]);
    let check = json!({"command": "sh /tmp/piton-check-runner.sh tests test -f src/undo.rs"});
    let mut steps = start();
    steps.push(Mock::tool("c1", "run", check.clone()));
    steps.push(Mock::tool("e2", "edit", write("src/undo.rs", "pub struct Undo;\nimpl Undo { pub fn undo_last_change(&self) {} }\n")));
    steps.push(Mock::tool("c2", "run", check));
    let groups: Value = json!({"groups": [{"declarations": both(), "state": "implemented", "explanation": "Each has its file.", "files": ["src/title.rs", "src/undo.rs"]}]});
    steps.push(Mock::tool("a", "report_implementation", groups));
    steps.push(Mock::text("Done."));
    steps.push(Mock::text("Done."));
    let (mut agent, _) = spec_agent(&root, steps);
    let (end, events) = run(&mut agent, "build it", Answer::Always).await;
    assert_eq!(end, TurnEnd::Done);
    let ended = outcome(&root, &events, Vec::new(), &both());
    assert_eq!(ended.open, Vec::<String>::new(), "{}", ended.status);
    let _ = std::fs::remove_dir_all(&root);
}
