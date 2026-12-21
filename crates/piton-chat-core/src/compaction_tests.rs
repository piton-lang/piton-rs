//! Compaction of a long autonomous turn, offline. The conversation is
//! built directly, as the loop records it, and the requests are measured
//! as the provider would get them.

use serde_json::{json, Value};

use crate::agent::Agent;
use crate::handoff_tests::save;
use crate::permissions::Mode;
use crate::provider::{Block, Message, Role};

/// An agent with a small threshold, so that a test conversation passes it.
fn small_agent(name: &str) -> Agent {
    let root = crate::knowledge_tests::rust_project(name);
    let (mut agent, _) = crate::tests::agent(&root, Mode::Full, vec![]);
    agent.config.limits.compact_tokens = 40_000;
    agent.config.limits.prune_superseded = 0;
    agent.model.context_window = 400_000;
    agent.model.max_output = 8_000;
    agent
}

/// One exchange: reasoning, a call and its result.
fn exchange(agent: &mut Agent, id: &str, tool: &str, input: Value, output: &str, observed: Vec<(String, String)>, reasoning: usize) {
    let mut content = Vec::new();
    if reasoning > 0 {
        content.push(Block::Thinking { text: "Plan the next step. ".repeat(reasoning / 20), signature: None });
    }
    content.push(Block::ToolUse { id: id.into(), name: tool.into(), input });
    agent.conversation.push(Message { role: Role::Assistant, content });
    let text = agent.conversation.record_result(id, tool, &format!("{tool} {id}"), output, observed);
    agent.conversation.push(Message { role: Role::User, content: vec![Block::ToolResult { id: id.into(), content: text, is_error: false }] });
}

/// A long implementation turn: heredoc scripts, a large file written and
/// read again after each change, repeated diagnostics and reasoning.
fn long_turn(agent: &mut Agent, rounds: usize) {
    agent.conversation.push(Message::user(format!("# Implementation task\n\n{}", "Implement the glass material as the specification says. ".repeat(60))));
    let script = format!("python3 - <<'EOF'\n{}\nEOF", "print('measure the frame times of the glass panel')\n".repeat(120));
    let source = "pub fn glass() { /* shader setup */ }\n".repeat(1400);
    for i in 0..rounds {
        exchange(agent, &format!("s{i}"), "run", json!({"command": script}), &"frame 16.6 ms\n".repeat(200), vec![], 6000);
        exchange(agent, &format!("w{i}"), "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "content": source}]}), "Created src/glass.rs", vec![("src/glass.rs".into(), format!("v{i}"))], 2000);
        exchange(agent, &format!("r{i}"), "read", json!({"path": "src/glass.rs"}), &source[..20_000], vec![("src/glass.rs".into(), format!("v{i}"))], 1000);
        exchange(agent, &format!("c{i}"), "run", json!({"command": "cargo check"}), &"error[E0308]: mismatched types\n  --> src/glass.rs:12:5\n".repeat(120), vec![], 1000);
    }
}

/// The serialized size of the request that the provider would get.
fn request_bytes(agent: &Agent) -> usize {
    crate::provider::serialize("openai", &agent.request()).to_string().len()
}

/// Each call has its result in the next message, and the first message
/// is from the user.
fn paired(messages: &[Message]) -> bool {
    if messages.first().is_none_or(|m| m.role != Role::User) {
        return false;
    }
    messages.windows(2).all(|pair| {
        let calls: Vec<String> = pair[0].content.iter().filter_map(|b| match b { Block::ToolUse { id, .. } => Some(id.clone()), _ => None }).collect();
        calls.iter().all(|id| pair[1].content.iter().any(|b| matches!(b, Block::ToolResult { id: r, .. } if r == id)))
    })
}

// piton: Chat.context
/// A long autonomous turn compacts: before the correction it had one user
/// message, so nothing counted as old and each compaction did nothing.
/// Now it reaches the low-water mark, the request becomes smaller, the
/// calls stay paired, and ordinary calls after it do not compact again.
#[test]
fn long_turn_compaction_creates_headroom() {
    let mut agent = small_agent("compact-long");
    long_turn(&mut agent, 10);
    let threshold = agent.threshold();
    let local = agent.conversation.local_estimate(agent.fixed_tokens());
    // The provider counts more than the local estimate, as in the live
    // session: the report must not compare the two.
    agent.conversation.note_usage(local + local / 14);
    let bytes_before = request_bytes(&agent);
    let largest_before = agent.conversation.largest(5);
    let report = agent.compact("the context passed the threshold", false).expect("the context passed the threshold");
    let bytes_after = request_bytes(&agent);
    let request = agent.request();
    let mut out = format!(
        "threshold {threshold} · low water {}\nlocal estimate before {} (provider count set to {})\n{}\nrequest bytes {bytes_before} → {bytes_after}\nlargest before: {largest_before:?}\nlargest after: {:?}\n",
        threshold / 2,
        report.before_tokens,
        local + local / 14,
        report.describe(),
        agent.conversation.largest(5)
    );
    assert_eq!(report.before_tokens, local, "one estimator before and after");
    assert!(report.shortfall.is_none(), "{}", report.describe());
    assert!(report.after_tokens <= threshold / 2, "{}", report.describe());
    assert!(report.elided_calls > 0 && report.stubbed > 0, "{}", report.describe());
    assert!(bytes_after * 2 < bytes_before, "{bytes_before} → {bytes_after}");
    assert!(paired(&request.messages), "each call keeps its result");
    // The task stays first; the arguments of a written file come back by recall.
    let first = request.messages[0].text();
    assert!(first.contains("# Implementation task"), "{first}");
    let write = agent.conversation.results.get("w0").expect("the first write");
    assert!(write.arguments.as_deref().is_some_and(|a| a.len() > 40_000), "the arguments are kept for recall");
    let recalled = agent.ctx.recall.lock().unwrap().get(&write.rid).map(|r| r.text.clone()).unwrap_or_default();
    assert!(recalled.contains("[The arguments of the call"), "{}", &recalled[..recalled.len().min(200)]);
    // A resumed session keeps the arguments.
    let saved = serde_json::to_string(&agent.conversation).unwrap();
    let loaded: crate::context::Conversation = serde_json::from_str(&saved).unwrap();
    assert!(loaded.results["w0"].recall_text().contains("[The arguments of the call"));
    // Ordinary calls after the compaction do not compact again.
    for i in 0..5 {
        exchange(&mut agent, &format!("n{i}"), "read", json!({"path": format!("src/n{i}.rs")}), &"let x = 1;\n".repeat(150), vec![(format!("src/n{i}.rs"), "1".into())], 400);
        assert!(agent.compact("the context passed the threshold", false).is_none(), "call {i} compacted again");
    }
    out.push_str(&format!("after five more ordinary calls: local estimate {}, no compaction\n", agent.conversation.local_estimate(agent.fixed_tokens())));
    save("r39-compaction-long-turn.md", &out);
    eprintln!("{out}");
}

// piton: Chat.context
/// A context of protected material: the latest exchange holds most of it.
/// The compaction says why it could not reclaim enough, does not repeat on
/// an unchanged context, runs again after growth, and the hard limit still
/// forces a deep compaction.
#[test]
fn protected_context_is_reported_once() {
    let mut agent = small_agent("compact-protected");
    agent.conversation.push(Message::user("Measure the frames."));
    exchange(&mut agent, "big", "run", json!({"command": "cat frames.log"}), &"frame 16.6 ms\n".repeat(16_000), vec![], 0);
    let first = agent.compact("the context passed the threshold", false).expect("over the threshold");
    assert!(first.shortfall.is_some(), "{}", first.describe());
    assert!(agent.compact("the context passed the threshold", false).is_none(), "an ineffective compaction does not repeat");
    // The context grows by more than a tenth of the threshold.
    for i in 0..4 {
        exchange(&mut agent, &format!("g{i}"), "read", json!({"path": "x"}), &"y\n".repeat(4_000), vec![], 0);
    }
    assert!(agent.compact("the context passed the threshold", false).is_some(), "it runs again after growth");
    // The hard limit forces a deep compaction, also after an ineffective one.
    let local = agent.conversation.local_estimate(agent.fixed_tokens());
    agent.model.context_window = local + 9_000;
    let deep = agent.compact("the context passed the threshold", false).expect("the hard limit forces it");
    save("r39-compaction-protected.md", &format!("first: {}\nforced: {}\n", first.describe(), deep.describe()));
    assert!(paired(&agent.request().messages));
}

/// The report says what each step did, in words a person reads.
#[test]
fn report_distinguishes_the_steps() {
    let mut agent = small_agent("compact-report");
    long_turn(&mut agent, 10);
    let report = agent.compact("requested with /compact", true).unwrap();
    let line = report.describe();
    assert!(line.contains("results replaced with references") && line.contains("call arguments replaced with references"), "{line}");
    assert!(!line.contains("0 results stubbed"));
}

/// With a provider that needs the reasoning of earlier calls, such as
/// DeepSeek with tools, a compaction never edits reasoning: each block that
/// stays is exactly as the model wrote it, and none is a placeholder.
// piton: ContextRenewal.protocols
#[test]
fn required_reasoning_stays_exact() {
    let mut agent = small_agent("compact-reasoning");
    long_turn(&mut agent, 6);
    let written: Vec<String> = agent.conversation.messages.iter().flat_map(|m| &m.content).filter_map(|b| match b { Block::Thinking { text, .. } => Some(text.clone()), _ => None }).collect();
    let rules = crate::provider::history_rules("openai");
    agent.conversation.compact(agent.fixed_tokens(), 20_000, 6_000, 2, true, "test", rules);
    for message in &agent.conversation.messages {
        for block in &message.content {
            if let Block::Thinking { text, .. } = block {
                assert!(written.contains(text), "reasoning changed: {}", &text[..text.len().min(80)]);
            }
        }
    }
    // Anthropic: older signed thinking leaves whole; the open exchange keeps its own.
    let mut conversation = crate::context::Conversation::default();
    conversation.push(Message::user("go"));
    for i in 0..3 {
        conversation.push(Message { role: Role::Assistant, content: vec![Block::Thinking { text: format!("t{i}"), signature: Some(format!("s{i}")) }, Block::ToolUse { id: format!("c{i}"), name: "read".into(), input: json!({}) }] });
        let text = conversation.record_result(&format!("c{i}"), "read", "read", "x", vec![]);
        conversation.push(Message { role: Role::User, content: vec![Block::ToolResult { id: format!("c{i}"), content: text, is_error: false }] });
    }
    conversation.compact(0, u64::MAX, 0, 1, false, "test", crate::provider::history_rules("anthropic"));
    let signed: Vec<&String> = conversation.messages.iter().flat_map(|m| &m.content).filter_map(|b| match b { Block::Thinking { signature: Some(s), .. } => Some(s), _ => None }).collect();
    assert_eq!(signed, vec!["s2"], "only the open exchange keeps its signed thinking");
}

/// Replays a compaction snapshot of a real session, read from the path in
/// PITON_SNAPSHOT, with the defaults of the live session: a threshold of
/// 240k tokens, an implementation context and reasoning that goes back.
#[test]
#[ignore]
fn replay_a_real_snapshot() {
    let Some(path) = std::env::var_os("PITON_SNAPSHOT") else { return };
    let mut conversation: crate::context::Conversation = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let fixed = 8_000;
    let before_bytes = serde_json::to_string(&conversation.messages).unwrap().len();
    let report = conversation.compact(fixed, 120_000, 40_000, 2, true, "replay", crate::provider::history_rules("openai"));
    let after_bytes = serde_json::to_string(&conversation.messages).unwrap().len();
    let out = format!("{}\nmessages bytes {before_bytes} → {after_bytes}\nlargest after: {:?}\n", report.describe(), conversation.largest(6));
    save("r39-compaction-replay.md", &out);
    eprintln!("{out}");
}

// piton: ContextRenewal.window
/// The threshold follows the model, and the shares of the guidance do not.
#[test]
fn the_threshold_follows_the_model() {
    let limits = crate::config::Limits::default();
    let of = |window, output| crate::renewal::Budget::new(&limits, window, output);
    let (large, small) = (of(1_000_000, 64_000), of(32_000, 8_000));
    assert_eq!((large.threshold, large.working, large.share), (750_000, 375_000, 64_000));
    assert!(large.threshold < large.hard);
    assert_eq!((small.threshold, small.working, small.share), (24_000, 12_000, 18_000));
    let capped = crate::config::Limits { compact_tokens: 128_000, ..limits };
    assert_eq!(crate::renewal::Budget::new(&capped, 1_000_000, 64_000).threshold, 128_000);
}

/// What the provider reports applies at the next step, and the answer gets a
/// part of it. A window that the user wrote is not asked for.
#[test]
fn a_reported_window_applies_to_the_session() {
    let root = crate::knowledge_tests::empty_project("window");
    let (mut agent, _) = crate::tests::spec_agent(&root, Vec::new());
    assert!(!agent.config.states_window("opus"));
    let before = agent.budget().threshold;
    agent.live.lock().unwrap().push(crate::live::Change::Window("opus".into(), 200_000));
    agent.apply_live();
    assert_eq!((agent.model.context_window, agent.model.max_output, agent.budget().threshold), (200_000, 50_000, 150_000));
    assert!(before > 150_000);
    let path = root.join("chat.toml");
    std::fs::write(&path, "[models.a]\nprovider = \"ollama\"\nid = \"a\"\n[models.b]\nprovider = \"ollama\"\nid = \"b\"\ncontext_window = 9000\n").unwrap();
    let config = crate::config::Config::merge(crate::config::read_user(&path).unwrap(), Default::default(), path, None);
    assert!(!config.states_window("a") && config.states_window("b"));
}
