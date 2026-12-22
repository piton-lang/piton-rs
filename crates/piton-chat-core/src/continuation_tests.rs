//! Recovery across renewals, offline: scenarios. Each one runs the
//! real loop with scripted responses and inspects the requests as the
//! provider gets them. A scripted response shows what the harness builds,
//! keeps and refuses. It never shows what a real model does with it.
//!
//! piton: ExecutionReliability.drafts

use std::path::Path;

use serde_json::json;

use crate::agent::TurnEnd;
use crate::fixtures::save;
use crate::permissions::Answer;
use crate::provider::mock::Mock;
use crate::renewal_tests::{agent, pondering, renewal_messages, renewals, write};
use crate::tests::{run, spec_project};

/// The content of a file that a model sends with a tool that does not
/// exist.
const GLASS: &str = "// piton: Renderer.glass\npub fn glass(alpha: f32) -> f32 {\n    alpha.clamp(0.0, 1.0) * 0.8\n}\n\npub fn shadow(depth: f32) -> f32 {\n    depth * 0.25\n}\n";

fn texts(mock: &Mock) -> Vec<String> {
    mock.requests.lock().unwrap().iter().map(crate::tests::request_text).collect()
}

/// Records the session of an agent in its project.
pub(crate) fn record(agent: &mut crate::agent::Agent, root: &Path) -> std::path::PathBuf {
    // Outside the project: a file that changes at each call there is a
    // change of the project.
    let path = root.with_extension("session.jsonl");
    let header = crate::session::Entry::Header { id: "s".into(), root: root.display().to_string(), created: "now".into(), model: "opus".into(), version: "test".into() };
    std::fs::write(&path, format!("{}\n", serde_json::to_string(&header).unwrap())).unwrap();
    agent.session = Some(crate::session::Writer::append(&path, Vec::new()).unwrap());
    path
}

// piton: ExecutionReliability.drafts
/// S1: a file sent with a tool that does not exist becomes a draft. A
/// renewal comes at once. The renewed context names the draft, and an
/// explicit edit applies it through the usual checks.
#[tokio::test]
async fn s1_an_invalid_write_then_a_renewal_keeps_the_draft() {
    let root = spec_project("cont-s1");
    let mut steps = Vec::new();
    steps.push(Mock::tool("w1", "write_file", json!({"path": "src/glass.rs", "content": GLASS})));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "draft": "d1"}]})));
    steps.push(Mock::tool("a2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/glass.rs"})));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let session = record(&mut agent, &root);
    let (end, events) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(!renewals(&events).is_empty(), "the context renewed");
    let all = texts(&mock);
    let refusal = all.iter().find(|t| t.contains("kept as draft d1")).expect("the refusal names the draft");
    let start = refusal.find("There is no `write_file` call").expect("the refusal names the tool");
    let correction = &refusal[start..start + 600.min(refusal.len() - start)];
    assert!(correction.contains("operation write") && correction.contains("draft") && correction.contains("call edit with"), "the refusal names the correct call: {correction}");
    assert!(!refusal.contains("cat >"), "no shell rewrite is recommended");
    let requests = mock.requests.lock().unwrap();
    let renewed = renewal_messages(&requests);
    assert!(renewed.iter().any(|t| t.contains("Unfinished draft: d1") && t.contains("src/glass.rs")), "the renewal names the draft: {renewed:?}");
    drop(requests);
    assert_eq!(std::fs::read_to_string(root.join("src/glass.rs")).unwrap(), GLASS, "the explicit edit applied the draft");
    assert!(agent.reliability.drafts.drafts.is_empty(), "an applied draft leaves");
    let log = std::fs::read_to_string(&session).unwrap();
    assert!(log.contains("\"drafts\""), "the session keeps the drafts for a resume");
    save("cont-s1-draft.md", &format!("# S1. Invalid write, then a renewal\n\nrenewals: {}\n\n## Refusal\n\n{refusal}\n", renewals(&events).len()));
}

/// S2: the destination of a draft changed after the refusal. The edit
/// with the draft takes the check of a fresh read, and the draft stays.
#[tokio::test]
async fn s2_a_stale_destination_refuses_the_draft() {
    let root = spec_project("cont-s2");
    let mut steps = Vec::new();
    steps.push(Mock::tool("w1", "create_file", json!({"file_path": "src/glass.rs", "file_text": GLASS})));
    steps.push(Mock::tool("w2", "run", json!({"command": "mkdir -p src && printf 'pub fn other() {}\\n' > src/glass.rs"})));
    steps.push(Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "draft": "d1"}]})));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 200_000, 300_000);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(std::fs::read_to_string(root.join("src/glass.rs")).unwrap(), "pub fn other() {}\n", "the draft did not replace the file");
    assert_eq!(agent.reliability.drafts.drafts.len(), 1, "a refused draft stays");
    let all = texts(&mock);
    let refused = all.iter().rev().find(|t| t.contains("\"a1\"")).unwrap();
    let at = refused.rfind("\"id\":\"a1\"").unwrap();
    let result = &refused[at..];
    assert!(result.contains("read"), "the refusal asks for a read: {result}");
}

// piton: ExecutionReliability.checks
/// S3: a pipe after a build hides its failure. The harness reports the
/// status of the build, and the renewed context keeps the failure.
#[tokio::test]
async fn s3_a_masked_compiler_failure_stays_the_active_error() {
    let root = spec_project("cont-s3");
    std::fs::write(root.join("build.sh"), "echo 'error[E0583]: file not found for module `glass`'\nexit 101\n").unwrap();
    let mut steps = Vec::new();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\nmod glass;\n")));
    steps.push(Mock::tool("b1", "run", json!({"command": "sh build.sh build 2>&1 | tail -5"})));
    steps.push(Mock::tool("l1", "run", json!({"command": "ls -la"})));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::text("The build fails."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let (end, events) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("hid the failure of the check") && t.contains("exited 101")), "the real status shows");
    let requests = mock.requests.lock().unwrap();
    let renewed = renewal_messages(&requests);
    assert!(!renewals(&events).is_empty() && !renewed.is_empty());
    let text = renewed.last().unwrap();
    assert!(text.contains("- Failure r") && text.contains("E0583"), "the listing did not resolve the failure: {text}");
    save("cont-s3-masked.md", &format!("# S3. Masked compiler failure\n\n{text}\n"));
}

/// The display facts come from the harness, without a command.
#[test]
fn s6_display_facts_need_no_command() {
    let bin = std::env::temp_dir().join(format!("piton-chat-bin-{}", std::process::id()));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("grim"), "").unwrap();
    let env = |name: &str| match name {
        "WAYLAND_DISPLAY" => Some("wayland-1".into()),
        "PATH" => Some(bin.clone().into_os_string()),
        _ => None,
    };
    let facts = crate::card::display_facts_from(env).unwrap();
    assert!(facts.contains("WAYLAND_DISPLAY=wayland-1") && facts.contains("screen tools on PATH: grim") && facts.contains("a capture can wait"), "{facts}");
    assert!(crate::card::display_facts_from(|_| None).is_none(), "no display, no facts");
    let _ = std::fs::remove_dir_all(&bin);
}
