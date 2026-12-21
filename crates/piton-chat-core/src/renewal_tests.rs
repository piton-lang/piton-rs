//! Context renewal, offline: scenarios A to J. Each one runs the real loop
//! with scripted responses and inspects the requests as the provider would
//! get them. A scripted response shows what the harness builds, keeps and
//! refuses; it never shows what a real model would do with it.

use std::path::Path;
use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::{Agent, AgentEvent, TurnEnd};
use crate::config::{Config, ProjectFile, UserFile};
use crate::handoff_tests::save;
use crate::permissions::{Answer, Mode};
use crate::provider::mock::{Mock, Step};
use crate::provider::{Block, Message, Request, Response, Role, Stop, Usage};
use crate::renewal::{Trigger, RENEWED};
use crate::tests::{run, spec_project};

/// A spec-first agent with the given budgets, whose provider follows the
/// history rules of `protocol`. The review is off, so that the scripted
/// steps stay in order.
pub(crate) fn agent(root: &Path, steps: Vec<Step>, protocol: &'static str, working: u64, threshold: u64) -> (Agent, Arc<Mock>) {
    let mut config = Config::merge(UserFile::default(), ProjectFile::default(), "user".into(), None);
    config.mode = Mode::Full;
    config.harness.guidance.selection = Some("deterministic".into());
    config.harness.brief = false;
    config.harness.strategies = false;
    config.harness.spec_first = true;
    config.harness.review.mode = Some(crate::review::Mode::Off);
    config.limits.working_tokens = working;
    config.limits.compact_tokens = threshold;
    config.limits.prune_superseded = 0;
    let ctx = Arc::new(crate::setup::tool_context(root, &config));
    let mock = Arc::new(Mock::new(steps).speaking(protocol));
    let mut agent = Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    agent.approval.interactive = false;
    agent.model.context_window = 400_000;
    agent.model.max_output = 8_000;
    (agent, mock)
}

/// A response with unsigned reasoning and one call, as DeepSeek writes it.
pub(crate) fn think(id: &str, name: &str, input: Value, reasoning: &str) -> Step {
    reply(vec![Block::Thinking { text: reasoning.into(), signature: None }, Block::ToolUse { id: id.into(), name: name.into(), input }])
}

/// A response with signed thinking and one call, as Anthropic writes it.
fn signed(id: &str, name: &str, input: Value, reasoning: &str) -> Step {
    reply(vec![Block::Thinking { text: reasoning.into(), signature: Some(format!("sig-{id}")) }, Block::ToolUse { id: id.into(), name: name.into(), input }])
}

pub(crate) fn reply(content: Vec<Block>) -> Step {
    Step::Reply(Response {
        message: Message { role: Role::Assistant, content },
        stop: Stop::ToolUse,
        usage: Usage { input: Some(100), output: Some(10), cache_read: Some(0), cache_write: Some(0), reasoning: None },
        model: None,
        request_id: None,
    })
}

/// Reasoning of about `bytes` bytes that starts with a unique mark.
pub(crate) fn reasoning(mark: &str, bytes: usize) -> String {
    let mut text = format!("Reasoning {mark}: ");
    while text.len() < bytes {
        text.push_str("I compare the frame time with the budget and decide the next change. ");
    }
    text
}

pub(crate) fn write(path: &str, text: &str) -> Value {
    json!({"changes": [{"op": "write", "path": path, "content": text}]})
}

/// The specification of a small application with two objectives.
pub(crate) const APP: &str = "\
export anchor Document:
    description: The document of the drawing application: its shapes in an arena, in drawing order.
    shapes: Rectangles and ellipses, each with a position, a size and a colour.
    undo: Each change of the document can be undone.

export anchor Renderer:
    description: The renderer draws the document in physical pixels, once for each frame.
    frame: Each frame draws all shapes of the document in their order.
    glass: The selected shape has a glass highlight with a soft shadow.
";

/// The requests whose first message is a renewal.
pub(crate) fn renewed(requests: &[Request]) -> Vec<usize> {
    requests.iter().enumerate().filter(|(_, r)| r.messages.first().is_some_and(|m| m.text().starts_with(RENEWED))).map(|(i, _)| i).collect()
}

pub(crate) fn renewals(events: &[AgentEvent]) -> Vec<crate::renewal::RenewalReport> {
    events.iter().filter_map(|e| if let AgentEvent::Renewed(r) = e { Some(r.clone()) } else { None }).collect()
}

/// Each call has its result in the next message, and the first message is
/// from the user.
fn paired(messages: &[Message]) -> bool {
    if messages.first().is_none_or(|m| m.role != Role::User) {
        return false;
    }
    messages.windows(2).all(|pair| {
        let calls: Vec<String> = pair[0].tool_uses().iter().map(|(id, _, _)| id.to_string()).collect();
        calls.is_empty() || calls.iter().all(|id| pair[1].content.iter().any(|b| matches!(b, Block::ToolResult { id: r, .. } if r == id)))
    })
}

fn bytes(protocol: &str, request: &Request) -> usize {
    crate::provider::serialized_bytes(protocol, request)
}

/// The implementer steps of a long DeepSeek session: heredoc scripts,
/// large writes, repeated reads, failing diagnostics and long reasoning.
fn long_implementation(rounds: usize, reasoning_bytes: usize, written: &mut Vec<String>) -> Vec<Step> {
    let mut steps = Vec::new();
    let script = format!("cat > /dev/null <<'EOF'\n{}EOF\necho measured", "print('measure the frame times of the glass panel')\n".repeat(80));
    for i in 0..rounds {
        let source = format!("// piton: Renderer.frame\npub fn frame_{i}() {{}}\n{}", "// shader setup of the glass highlight and its shadow\n".repeat(300));
        let mut step = |id: String, name: &str, input: Value| {
            let text = reasoning(&id, reasoning_bytes);
            written.push(text.clone());
            steps.push(think(&id, name, input, &text));
        };
        step(format!("h{i}"), "run", json!({"command": script}));
        step(format!("w{i}"), "edit", write(&format!("src/frame{i}.rs"), &source));
        step(format!("r{i}"), "read", json!({"path": format!("src/frame{i}.rs")}));
        step(format!("q{i}"), "read", json!({"path": format!("src/frame{i}.rs")}));
        step(format!("c{i}"), "run", json!({"command": "for n in $(seq 40); do echo \"error[E0308]: mismatched types at src/frame.rs:$n\"; done; exit 1"}));
    }
    steps
}

// piton: ContextRenewal.protocols
/// A. A long DeepSeek implementation renews without an invalid history:
/// each reasoning_content that goes back is exactly what the model wrote,
/// and the next request is a valid fresh request.
#[tokio::test]
async fn a_long_deepseek_implementation_renews_safely() {
    let root = spec_project("r40-a");
    let mut written = Vec::new();
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", APP)), Mock::tool("s2", "begin_implementation", json!({}))];
    steps.extend(long_implementation(8, 12_000, &mut written));
    steps.push(Mock::done("Implemented the renderer."));
    steps.push(Mock::text("The renderer is implemented."));
    let (mut agent, mock) = agent(&root, steps, "openai", 30_000, 60_000);
    let (end, events) = run(&mut agent, "implement the drawing application", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    let reports = renewals(&events);
    let at = renewed(&requests);
    assert!(!reports.is_empty() && !at.is_empty(), "the long implementation renews: {:?}", reports);
    assert!(reports.iter().all(|r| r.role == "implementer" && r.trigger == Trigger::Pressure), "{reports:?}");
    for request in requests.iter() {
        let body = crate::provider::serialize("openai", request);
        for message in body["messages"].as_array().unwrap() {
            if let Some(text) = message.get("reasoning_content").and_then(Value::as_str) {
                assert!(written.iter().any(|w| w == text), "reasoning goes back exactly as written");
            }
        }
        assert!(!serde_json::to_string(&body).unwrap().contains("earlier reasoning, removed"), "no placeholder");
        assert!(paired(&request.messages), "each call keeps its result");
    }
    let first = at[0];
    let (before, after) = (&requests[first - 1], &requests[first]);
    let text = after.messages[0].text();
    assert!(text.contains("## Operation memory") && text.contains("## Next step"), "{text}");
    assert!(text.contains("Renderer") && text.contains("physical pixels"), "the specification of the objective: {text}");
    assert!(text.contains("ended with an error: r") && text.contains("mismatched types"), "the failure survives: {text}");
    assert!(text.contains("src/frame0.rs @"), "the changed files with revisions: {text}");
    assert!(after.messages.len() == 1, "the fresh conversation starts with one message");
    // Large arguments of finished calls became references at once.
    let body = crate::tests::request_text(before);
    assert!(body.contains("replaced with a reference"), "a finished heredoc or write is a reference");
    assert!(body.contains("shows the same text at the same revision"), "a repeated read is a reference");
    let (b, a) = (bytes("openai", before), bytes("openai", after));
    assert!(a * 2 < b, "the renewed request is much smaller: {b} → {a}");
    let report = &reports[0];
    save(
        "r40-a-deepseek-renewal.md",
        &format!(
            "# A. Long DeepSeek implementation\n\nrequests: {}\nrenewals: {}\nrequest before the first renewal: {b} bytes\nrequest after it: {a} bytes\nreport: {:#?}\n\n## The first message after the renewal\n\n{text}\n",
            requests.len(),
            reports.len(),
            report
        ),
    );
}

/// The first message of each renewed request.
pub(crate) fn renewal_messages(requests: &[Request]) -> Vec<String> {
    renewed(requests).into_iter().map(|i| requests[i].messages[0].text()).collect()
}

/// Steps of exchanges with long reasoning that only read, to fill the
/// history with reasoning that the provider needs back.
pub(crate) fn pondering(mark: &str, count: usize, bytes: usize, command: &str) -> Vec<Step> {
    (0..count).map(|i| think(&format!("{mark}{i}"), "run", json!({"command": command}), &reasoning(&format!("{mark}{i}"), bytes))).collect()
}

// piton: ContextRenewal.objectives
/// B. When the work moves to another objective of a large conversation,
/// the context renews: the knowledge of the earlier objective survives as a
/// note, its tool output does not, and the new objective leads.
#[tokio::test]
async fn b_objective_transition_keeps_knowledge_and_drops_history() {
    let root = spec_project("r40-b");
    let output = "for n in $(seq 300); do echo DOC-OUTPUT-MARKER shape $n; done";
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", APP)), Mock::tool("s2", "begin_implementation", json!({}))];
    steps.push(Mock::tool("d1", "edit", write("src/document.rs", "// piton: Document.shapes\npub struct Arena;\n")));
    steps.push(Mock::tool("d2", "note", json!({"kind": "discovery", "subject": "arena", "text": "The document keeps its shapes in an arena; the renderer must reuse it.", "files": ["src/document.rs"]})));
    for i in 0..8 {
        steps.push(Mock::tool(&format!("d{}", i + 3), "run", json!({"command": output})));
    }
    steps.push(Mock::tool("e1", "edit", write("src/renderer.rs", "// piton: Renderer.frame\n// piton: Renderer.glass\n// piton: Renderer\npub fn frame() {}\n")));
    steps.push(Mock::tool("e2", "run", json!({"command": "echo drawn"})));
    steps.push(Mock::done("Implemented both."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 300_000);
    let (end, events) = run(&mut agent, "implement the drawing application", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let reports = renewals(&events);
    assert_eq!(reports.iter().map(|r| r.trigger.clone()).collect::<Vec<_>>(), vec![Trigger::Transition("Renderer".into())], "{reports:?}");
    let requests = mock.requests.lock().unwrap();
    let texts = renewal_messages(&requests);
    let text = &texts[0];
    assert!(text.contains("Renderer (1 declarations) — current"), "{text}");
    assert!(text.contains("arena; the renderer must reuse it") && text.contains("your account"), "the discovery survives as a note: {text}");
    assert!(!crate::tests::request_text(&requests[renewed(&requests)[0]]).contains("DOC-OUTPUT-MARKER"), "the output of the earlier objective is gone");
    assert!(text.find("## Renderer").unwrap() < text.find("## Document").unwrap(), "the current objective leads");
    save("r40-b-transition.md", &format!("# B. Objective transition\n\nreport: {:#?}\n\n{text}\n", reports[0]));
}

// piton: ContextRenewal.memory
/// C. A renewal during debugging keeps the failure, the source references,
/// the failed approach, the constraints and the next step.
#[tokio::test]
async fn c_active_debugging_keeps_the_failure_and_the_next_step() {
    let root = spec_project("r40-c");
    let mut steps = vec![
        Mock::tool("s0", crate::brief::TOOL, json!({"no_commit": true})),
        Mock::tool("s1", "edit", write("spec/app.pi", APP)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/calc.rs", "// piton: Renderer.frame\npub fn sum(n: u32) -> u32 { (0..n).sum() }\n")),
        Mock::tool("i2", "run", json!({"command": "echo 'thread main panicked at overflow-77 in src/calc.rs:2'; exit 101"})),
        Mock::tool("i3", "note", json!({"kind": "failed", "subject": "widening", "text": "Widening to u64 did not help: the overflow is in the loop bound.", "files": ["src/calc.rs"]})),
        Mock::tool("i4", "note", json!({"kind": "next", "text": "Clamp the loop bound in calc::sum, then run the check again."})),
    ];
    steps.extend(pondering("p", 5, 16_000, "cat src/calc.rs"));
    steps.push(Mock::done("Fixed."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let (end, events) = run(&mut agent, "implement it, and do not commit", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(!renewals(&events).is_empty());
    let requests = mock.requests.lock().unwrap();
    let text = &renewal_messages(&requests)[0];
    for expected in ["overflow-77", "Widening to u64 did not help", "Clamp the loop bound in calc::sum", "src/calc.rs @", "no commit", "Execution brief"] {
        assert!(text.contains(expected), "{expected} is missing: {text}");
    }
    assert!(text.contains("## Next step\n\nClamp the loop bound"), "the agent's next step leads: {text}");
    save("r40-c-debugging.md", &format!("# C. Active debugging\n\n{text}\n"));
}

// piton: ContextRenewal.specification
/// D. A declaration changes between two handoffs: the note that rested on
/// it shows as out of date, and the renewed context has the current text.
#[tokio::test]
async fn d_a_changed_declaration_voids_earlier_assumptions() {
    let root = spec_project("r40-d");
    let v1 = "export anchor Task:\n    description: A task has a text.\n";
    let v2 = "export anchor Task:\n    description: A task has a text and a priority: low, normal or high.\n";
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", v1)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "note", json!({"kind": "discovery", "subject": "task model", "text": "Task is a plain struct with its text only.", "declarations": ["Task"]})),
        Mock::tool("i2", "edit", write("src/task.rs", "pub struct Task { pub text: String }\n")),
        Mock::tool("i3", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/task.rs"})),
        Mock::done("Implemented."),
        Mock::text("Done."),
        Mock::tool("t1", "read", json!({"path": "spec/app.pi"})),
        Mock::tool("t2", "edit", write("spec/app.pi", v2)),
        Mock::tool("t3", "begin_implementation", json!({})),
        Mock::tool("j1", "read", json!({"path": "src/task.rs"})),
        // The context renews at its first request: the read after it
        // authorizes the edit.
        Mock::tool("j1b", "read", json!({"path": "src/task.rs"})),
        Mock::tool("j2", "edit", write("src/task.rs", "pub struct Task { pub text: String, pub priority: u8 }\n")),
        Mock::done("Implemented the priority."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = agent(&root, steps, "openai", 2_000, 3_000);
    assert_eq!(run(&mut agent, "tasks have a text", Answer::Once).await.0, TurnEnd::Done);
    let second = run(&mut agent, "now add a priority", Answer::Once).await.0;
    let requests = mock.requests.lock().unwrap();
    if second != TurnEnd::Done {
        for r in requests.iter() {
            let last = r.messages.last().map(|m| m.text()).unwrap_or_default();
            eprintln!("{} | {}", if r.system.contains("Your role: the implementer") { "impl" } else { "auth" }, last.chars().take(200).collect::<String>().replace('\n', " "));
        }
    }
    assert_eq!(second, TurnEnd::Done);
    let texts: Vec<String> = renewal_messages(&requests).into_iter().filter(|t| t.contains("Implementation task (continued)") && t.contains("priority: low, normal or high")).collect();
    let text = texts.first().expect("the second implementation renews with the current specification");
    assert!(text.contains("Task is a plain struct with its text only. [out of date: Task changed since]"), "{text}");
    save("r40-d-specification-change.md", &format!("# D. Specification change\n\n{text}\n"));
    // The stale note leaves after it showed once.
    assert!(!agent.memory.notes.iter().any(|n| n.subject == "task model"));
}

// piton: ContextRenewal.specification
/// E. A large specification: the task holds a bounded share of it, says
/// what it left out, and an omitted declaration is a query away.
#[tokio::test]
async fn e_large_specification_is_focused_and_discoverable() {
    let root = spec_project("r40-e");
    let mut spec = String::new();
    for d in 0..40 {
        spec.push_str(&format!("export anchor Part{d}:\n    description: Part {d} of the drawing application, with its own state and its own view.\n"));
        for p in 0..6 {
            spec.push_str(&format!("    rule{p}: Rule {p} of part {d}: {}\n", "the part keeps its state consistent with the document and redraws only what changed in the frame. ".repeat(4)));
        }
        spec.push('\n');
    }
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", &spec)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "piton_context", json!({"targets": ["Part39"]})),
        Mock::tool("i2", "edit", write("src/parts.rs", "pub struct Part39;\n")),
        Mock::done("Started."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = agent(&root, steps, "openai", 64_000, 128_000);
    assert_eq!(run(&mut agent, "implement all parts", Answer::Once).await.0, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    let task = requests.iter().find(|r| r.system.contains("Your role: the implementer")).map(crate::handoff_tests::first_message).unwrap();
    let share = agent.budget().specification_bytes();
    assert!(spec.len() > 3 * share, "the specification is large: {} bytes", spec.len());
    assert!(task.len() < share * 3 / 2, "the task stays within its share: {} bytes for a share of {share}", task.len());
    assert!(task.contains("Declarations of this work that are not shown") && task.contains("spec/app.pi#Part39: Part 39"), "the task says what it left out");
    let result = crate::tests::request_text(&requests[requests.len() - 3]);
    assert!(result.contains("Rule 5 of part 39"), "an omitted declaration is a query away");
    save("r40-e-large-specification.md", &format!("# E. Large specification\n\nspecification: {} bytes; task: {} bytes; share: {share} bytes\n\n{task}\n", spec.len(), task.len()));
}

// piton: ContextRenewal.safety
/// F. After a renewal, a read of the earlier conversation cannot authorize
/// an edit, also when the file changed outside the agent.
#[tokio::test]
async fn f_renewal_never_authorizes_a_stale_edit() {
    let root = spec_project("r40-f");
    let lib = root.join("src/lib.rs");
    let replace = |old: &str, new: &str| json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": old, "new": new}]});
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", APP)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "read", json!({"path": "src/lib.rs"})),
        think("i2a", "run", json!({"command": "echo a"}), &reasoning("i2a", 16_000)),
        think("i2b", "run", json!({"command": "echo b"}), &reasoning("i2b", 16_000)),
        think("i2c", "run", json!({"command": "echo c"}), &reasoning("i2c", 16_000)),
        think("i2d", "run", json!({"command": "echo d"}), &reasoning("i2d", 16_000)),
        think("i2e", "run", json!({"command": "echo e"}), &reasoning("i2e", 16_000)),
        Step::Before(Box::new(move || std::fs::write(&lib, "pub fn answer() -> u32 {\n    42\n}\n").unwrap()), Box::new(Mock::tool("i3", "edit", replace("41", "40")))),
        Mock::tool("i4", "read", json!({"path": "src/lib.rs"})),
        Mock::tool("i5", "edit", replace("42", "43")),
        Mock::done("Changed."),
        Mock::text("Done."),
    ];
    let (mut agent, _mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let (end, events) = run(&mut agent, "change the answer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(!renewals(&events).is_empty(), "the context renewed before the stale edit");
    let outputs: Vec<(String, bool)> = events.iter().filter_map(|e| if let AgentEvent::ToolDone { id, output, .. } = e { Some((id.clone(), output.is_error)) } else { None }).collect();
    assert!(outputs.contains(&("i3".into(), true)), "the stale edit is refused: {outputs:?}");
    assert!(outputs.contains(&("i5".into(), false)), "a new read authorizes the edit: {outputs:?}");
    assert!(std::fs::read_to_string(root.join("src/lib.rs")).unwrap().contains("43"));
}

// piton: ContextRenewal.safety
/// G. A cancel just after a renewal keeps the completed side effects, the
/// session records the renewal and the memory, and a resume restores them
/// and renews a large conversation without a replay.
#[tokio::test]
async fn g_cancel_near_a_renewal_and_resume() {
    let root = spec_project("r40-g");
    let mut steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", APP)),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/done.rs", "// piton: Renderer.frame\npub fn done() {}\n")),
        Mock::tool("i2", "note", json!({"kind": "next", "text": "Draw the glass highlight next."})),
    ];
    steps.extend(pondering("p", 6, 16_000, "echo pondered"));
    steps.push(Step::Hang("Working on the highlight".into()));
    let (mut agent, _mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let path = root.join("session.jsonl");
    std::fs::write(&path, format!("{}\n", serde_json::to_string(&crate::session::Entry::Header { id: "g".into(), root: root.display().to_string(), created: "now".into(), model: "opus".into(), version: "test".into() }).unwrap())).unwrap();
    agent.session = Some(crate::session::Writer::append(&path, Vec::new()).unwrap());
    let cancel = piton_source::process::Cancel::new();
    let trigger = cancel.clone();
    let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
    let watcher = tokio::spawn(async move {
        let mut events = Vec::new();
        while let Some(event) = receiver.recv().await {
            if matches!(event, AgentEvent::Text(ref t) if t.contains("Working on the highlight")) {
                trigger.cancel();
            }
            events.push(event);
        }
        events
    });
    let end = agent.run("implement the renderer", &cancel, &sender, &crate::agent::Fixed(Answer::Once)).await;
    drop(sender);
    let events = watcher.await.unwrap();
    assert_eq!(end, TurnEnd::Cancelled);
    assert!(!renewals(&events).is_empty(), "the cancel came after a renewal");
    assert!(root.join("src/done.rs").exists(), "the completed write stays");
    assert!(agent.memory.outcomes.last().is_some_and(|o| o.contains("stopped")), "{:?}", agent.memory.outcomes);
    let log = std::fs::read_to_string(&path).unwrap();
    assert!(log.contains("\"type\":\"renewal\"") && log.contains("\"kind\":\"memory\""), "the session records the renewal and the memory");

    // A resume restores the memory, and a large conversation renews at
    // its first request instead of a replay.
    let loaded = crate::session::load(&path).unwrap();
    let (mut resumed, mock) = agent_from(&root, vec![Mock::done("I will continue with the highlight.")]);
    resumed.resume(loaded);
    assert_eq!(resumed.memory, agent.memory);
    resumed.config.limits.working_tokens = 1_000;
    let (end, events) = run(&mut resumed, "continue", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let reports = renewals(&events);
    assert_eq!(reports.first().map(|r| r.trigger.clone()), Some(Trigger::Resume), "{reports:?}");
    let requests = mock.requests.lock().unwrap();
    let text = requests[0].messages[0].text();
    assert!(text.contains("1. implement the renderer") && text.contains("stopped"), "the requests and the outcome come back: {text}");
    assert_eq!(requests[0].messages.len(), 1, "no replay of the earlier conversation");
    save("r40-g-resume.md", &format!("# G. Cancel and resume\n\n{text}\n"));
}

fn agent_from(root: &Path, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    agent(root, steps, "openai", 20_000, 30_000)
}

// piton: ContextRenewal.protocols
/// H. Anthropic: the open exchange keeps its signed thinking unchanged,
/// older thinking leaves whole in a compaction, the arguments of the open
/// exchange stay, and each request keeps each call with its result.
#[tokio::test]
async fn h_anthropic_history_stays_valid() {
    let root = spec_project("r40-h");
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", APP)), Mock::tool("s2", "begin_implementation", json!({}))];
    let mut written = Vec::new();
    let script = format!("cat > /dev/null <<'EOF'\n{}EOF\necho ok", "x = 1\n".repeat(1200));
    for i in 0..8 {
        let text = reasoning(&format!("h{i}"), 16_000);
        written.push(text.clone());
        steps.push(signed(&format!("h{i}"), "run", json!({"command": script}), &text));
    }
    steps.push(Mock::tool("h9", "edit", write("src/glass.rs", "pub fn glass() {}\n")));
    steps.push(Mock::done("Done."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "anthropic", 20_000, 30_000);
    let (end, events) = run(&mut agent, "implement it", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    for request in requests.iter().filter(|r| r.system.contains("Your role: the implementer")) {
        assert!(paired(&request.messages));
        let body = crate::provider::serialize("anthropic", request);
        let messages = body["messages"].as_array().unwrap();
        let open = messages.iter().rposition(|m| m["role"] == "assistant");
        for (index, message) in messages.iter().enumerate() {
            for block in message["content"].as_array().into_iter().flatten() {
                if block["type"] == "thinking" {
                    assert!(index <= open.unwrap_or(0), "thinking belongs to an assistant message");
                    assert!(written.iter().any(|w| block["thinking"] == w.as_str()), "thinking stays exact");
                    assert!(block["signature"].as_str().is_some_and(|s| s.starts_with("sig-")));
                }
            }
        }
        if let Some(open) = open {
            let blocks = messages[open]["content"].as_array().unwrap();
            let signed_call = blocks.iter().any(|b| b["type"] == "tool_use" && b["id"].as_str().is_some_and(|id| id.len() == 2 && id.starts_with('h') && id != "h9"));
            assert!(!signed_call || blocks.iter().any(|b| b["type"] == "thinking"), "the open exchange keeps its signed thinking");
            let call = blocks.iter().find(|b| b["type"] == "tool_use").map(|b| &b["input"]["command"]);
            assert!(call.and_then(|c| c.as_str()).is_none_or(|c| !c.contains("replaced with a reference")), "the open exchange keeps its arguments");
        }
    }
    // Older signed thinking can leave whole, so an ordinary compaction
    // keeps this history in its budget without a renewal.
    let compacted: Vec<&crate::context::CompactionReport> = events.iter().filter_map(|e| if let AgentEvent::Compacted(r) = e { Some(r) } else { None }).collect();
    assert!(compacted.iter().any(|r| r.reasoning_shortened > 0), "older thinking left whole: {compacted:?}");
    assert!(renewed(&requests).is_empty(), "no renewal is needed when compaction can reduce the history");
}

/// I. A small, localized edit stays cheap: no renewal, no compaction, no
/// memory step and no extra model call; the guidance stays in its share.
#[tokio::test]
async fn i_small_task_stays_small() {
    let root = spec_project("r40-i");
    let steps = vec![
        Mock::tool("s1", "edit", write("spec/app.pi", "export anchor Answer:\n    description: The answer is 42.\n")),
        Mock::tool("s2", "begin_implementation", json!({})),
        Mock::tool("i1", "read", json!({"path": "src/lib.rs"})),
        Mock::tool("i2", "edit", json!({"changes": [{"op": "replace", "path": "src/lib.rs", "old": "41", "new": "42"}]})),
        Mock::done("Changed."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = agent(&root, steps, "openai", 64_000, 128_000);
    let (end, events) = run(&mut agent, "the answer is 42", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(renewals(&events).is_empty() && !events.iter().any(|e| matches!(e, AgentEvent::Compacted(_))));
    let requests = mock.requests.lock().unwrap();
    assert_eq!(requests.len(), 7, "one request for each scripted response, no more");
    assert!(requests.iter().all(|r| !crate::tests::request_text(r).contains("## Operation memory")));
    let budget = agent.assemblies["implementer"].selection.budget;
    assert!(budget <= 64_000 / 6, "the guidance stays within a sixth of the working size: {budget}");
}

// piton: ContextRenewal.memory
/// J. Several renewals in one operation: the memory stays bounded, no
/// renewal nests another, the objective does not drift, and the first
/// message does not grow with each renewal.
#[tokio::test]
async fn j_repeated_renewals_stay_bounded() {
    let root = spec_project("r40-j");
    let mut steps = vec![Mock::tool("s1", "edit", write("spec/app.pi", APP)), Mock::tool("s2", "begin_implementation", json!({}))];
    for round in 0..16 {
        steps.push(Mock::tool(&format!("n{round}"), "note", json!({"kind": "discovery", "subject": format!("finding {round}"), "text": format!("Finding {round} about the frame loop.")})));
        steps.extend(pondering(&format!("p{round}x"), 2, 16_000, &format!("echo frame {round}")));
    }
    steps.push(Mock::tool("e1", "edit", write("src/frame.rs", "pub fn frame() {}\n")));
    steps.push(Mock::done("Done."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let (end, events) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let reports = renewals(&events);
    assert!(reports.len() >= 3, "{} renewals", reports.len());
    assert!(reports.iter().all(|r| r.objective == reports[0].objective), "the objective does not drift");
    let requests = mock.requests.lock().unwrap();
    let texts = renewal_messages(&requests);
    assert!(texts.iter().all(|t| t.matches(RENEWED).count() == 1), "a renewal never nests another");
    let sizes: Vec<usize> = texts.iter().map(String::len).collect();
    let (least, most) = (*sizes.iter().min().unwrap(), *sizes.iter().max().unwrap());
    assert!(most < least * 2, "the first message stays bounded: {sizes:?}");
    let discoveries = agent.memory.notes.iter().filter(|n| n.kind == crate::memory::Kind::Discovery).count();
    assert!(discoveries <= 12, "{discoveries} discoveries");
    assert!(agent.memory.notes.iter().any(|n| n.subject == "finding 15") && !agent.memory.notes.iter().any(|n| n.subject == "finding 0"), "the newest notes stay, the oldest leave");
    assert!(texts.iter().all(|t| t.matches("discovery, finding").count() <= 12), "a render holds at most twelve discoveries");
    save("r40-j-repeated.md", &format!("# J. Repeated renewals\n\nrenewals: {}\nfirst-message sizes: {sizes:?}\nreports: {:#?}\n", reports.len(), reports));
}
