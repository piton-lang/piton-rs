//! Recovery across renewals, offline: scenarios S1 to S8. Each one runs the
//! real loop with scripted responses and inspects the requests as the
//! provider gets them. A scripted response shows what the harness builds,
//! keeps and refuses. It never shows what a real model does with it.
//!
//! piton: ContextRenewal.continuation

use std::path::Path;

use serde_json::{json, Value};

use crate::agent::TurnEnd;
use crate::handoff_tests::save;
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::{agent, pondering, renewal_messages, renewals, write, APP};
use crate::tests::{run, spec_project};

/// The content of a file that a model sends with a tool that does not
/// exist.
const GLASS: &str = "// piton: Renderer.glass\npub fn glass(alpha: f32) -> f32 {\n    alpha.clamp(0.0, 1.0) * 0.8\n}\n\npub fn shadow(depth: f32) -> f32 {\n    depth * 0.25\n}\n";

fn texts(mock: &Mock) -> Vec<String> {
    mock.requests.lock().unwrap().iter().map(crate::tests::request_text).collect()
}

/// The start of each scenario: a specification and its handoff.
fn start() -> Vec<Step> {
    vec![Mock::tool("s1", "edit", write("spec/app.pi", APP)), Mock::tool("s2", "begin_implementation", json!({}))]
}

/// The totals of the last `implementation_end` event of a session file.
fn totals(path: &Path) -> Value {
    let log = std::fs::read_to_string(path).unwrap();
    log.lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .filter(|e| e.to_string().contains("implementation_end"))
        .last()
        .and_then(|e| e.pointer("/data/totals").or_else(|| e.pointer("/totals")).cloned().or_else(|| find(&e, "totals")))
        .expect("an implementation_end event")
}

fn find(value: &Value, key: &str) -> Option<Value> {
    match value {
        Value::Object(map) => map.get(key).cloned().or_else(|| map.values().find_map(|v| find(v, key))),
        Value::Array(items) => items.iter().find_map(|v| find(v, key)),
        _ => None,
    }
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
    let mut steps = start();
    steps.push(Mock::tool("w1", "write_file", json!({"path": "src/glass.rs", "content": GLASS})));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "draft": "d1"}]})));
    steps.push(Mock::tool("a2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/glass.rs"})));
    steps.push(Mock::done("Implemented the glass."));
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
    let totals = totals(&session);
    save("cont-s1-draft.md", &format!("# S1. Invalid write, then a renewal\n\nrenewals: {}\n\n## Refusal\n\n{refusal}\n\n## Totals\n\n{totals:#}\n", renewals(&events).len()));
}

/// S2: the destination of a draft changed after the refusal. The edit
/// with the draft takes the check of a fresh read, and the draft stays.
#[tokio::test]
async fn s2_a_stale_destination_refuses_the_draft() {
    let root = spec_project("cont-s2");
    let mut steps = start();
    steps.push(Mock::tool("w1", "create_file", json!({"file_path": "src/glass.rs", "file_text": GLASS})));
    steps.push(Mock::tool("w2", "run", json!({"command": "mkdir -p src && printf 'pub fn other() {}\\n' > src/glass.rs"})));
    steps.push(Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "draft": "d1"}]})));
    steps.push(Mock::done_with("The file changed.", &["src/glass.rs"]));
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
/// status of the build, and the renewed context keeps it as the active
/// error.
#[tokio::test]
async fn s3_a_masked_compiler_failure_stays_the_active_error() {
    let root = spec_project("cont-s3");
    std::fs::write(root.join("build.sh"), "echo 'error[E0583]: file not found for module `glass`'\nexit 101\n").unwrap();
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\nmod glass;\n")));
    steps.push(Mock::tool("b1", "run", json!({"command": "sh build.sh build 2>&1 | tail -5"})));
    steps.push(Mock::tool("l1", "run", json!({"command": "ls -la"})));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::done("The build fails."));
    steps.push(Mock::text("It still fails."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    let (end, events) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("hid the failure of the check") && t.contains("exited 101")), "the real status shows");
    let requests = mock.requests.lock().unwrap();
    let renewed = renewal_messages(&requests);
    assert!(!renewals(&events).is_empty() && !renewed.is_empty());
    let text = renewed.last().unwrap();
    assert!(text.contains("Active error") && text.contains("E0583"), "the listing did not resolve the failure: {text}");
    assert!(text.contains("This is advice from the harness"), "the next step is apart from the facts");
    save("cont-s3-masked.md", &format!("# S3. Masked compiler failure\n\n{text}\n"));
}

/// A fake dependency in a cargo registry, outside the project.
fn registry(name: &str, files: &[(&str, &str)]) -> std::path::PathBuf {
    let base = std::env::temp_dir().join(format!("piton-chat-registry-{name}-{}", std::process::id()));
    let package = base.join(".cargo/registry/src/index.crates.io-0/winit-0.30.5/src");
    std::fs::create_dir_all(&package).unwrap();
    for (file, text) in files {
        std::fs::write(package.join(file), text).unwrap();
    }
    package
}

// piton: ProgressAwareness.patterns
/// S4: varied searches of one dependency that show the same few lines get
/// one note. It names the package and the interface that it showed.
#[tokio::test]
async fn s4_varied_registry_searches_get_a_focused_note() {
    let root = spec_project("cont-s4");
    // A source of twenty functions: each search shows them all again.
    let source: String = ["inner_size", "outer_size", "request_redraw", "set_title", "set_visible", "set_cursor", "set_theme", "focus", "scale", "position", "set_position", "set_resizable", "set_decorations", "set_maximized", "set_minimized", "set_fullscreen", "id", "title", "theme", "has_focus"]
        .iter()
        .map(|name| format!("pub fn {name}(window: &Window, value: u32) -> (u32, u32) {{ (value, 0) }}\n"))
        .collect();
    let package = registry("s4", &[("window.rs", source.as_str())]);
    let dir = package.display().to_string();
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\n")));
    for (i, pattern) in ["pub", "fn", "Window", "window", "value", "u32", "->", "&"].iter().enumerate() {
        steps.push(Mock::tool(&format!("g{i}"), "run", json!({"command": format!("grep -rn '{pattern}' {dir}")})));
    }
    steps.push(Mock::done("Investigated."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 200_000, 300_000);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    let note = all.iter().find(|t| t.contains("of them shown before")).unwrap_or_else(|| panic!("the diminishing reads get a note: {}", all.iter().rev().find(|t| t.contains("\"g7\"")).unwrap()));
    assert!(note.contains("winit-0.30.5") && note.contains("pub fn inner_size"), "{note}");
    assert!(note.contains("focused docs lookup"), "the recovery offers a focused lookup: {note}");
    let _ = std::fs::remove_dir_all(package.ancestors().nth(5).unwrap());
}

/// S5: a legitimate investigation of a dependency finds new lines at each
/// call and gets no note.
#[tokio::test]
async fn s5_a_legitimate_dependency_investigation_continues() {
    let root = spec_project("cont-s5");
    let files: Vec<(String, String)> = (0..8).map(|i| (format!("part{i}.rs"), ["alpha", "beta", "gamma", "delta", "omega", "sigma"].iter().map(|w| format!("pub fn {w}_{}(value: u32) -> u32 {{ value }}\n", ["red", "green", "blue", "cyan", "teal", "gold", "rose", "jade"][i])).collect())).collect();
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let package = registry("s5", &refs);
    let mut steps = start();
    for i in 0..8 {
        steps.push(Mock::tool(&format!("g{i}"), "run", json!({"command": format!("cat {}/part{i}.rs", package.display())})));
    }
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\n")));
    steps.push(Mock::done("Implemented."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 200_000, 300_000);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(texts(&mock).iter().all(|t| !t.contains("of them shown before")), "productive research gets no note");
    let _ = std::fs::remove_dir_all(package.ancestors().nth(5).unwrap());
}

// piton: ExecutionReliability.optional
/// S6: the display facts come from the harness, without a command or a
/// permission. An approval wait counts in the record.
#[tokio::test]
async fn s6_display_facts_need_no_command_and_permission_waits_count() {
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

    let root = spec_project("cont-s6");
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\n")));
    steps.push(Mock::tool("c1", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/render.rs"})));
    steps.push(Mock::done("Implemented."));
    steps.push(Mock::text("Done."));
    let (mut agent, _mock) = agent(&root, steps, "openai", 200_000, 300_000);
    agent.config.mode = crate::permissions::Mode::Ask;
    agent.policy.mode = crate::permissions::Mode::Ask;
    let session = record(&mut agent, &root);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let totals = totals(&session);
    for key in ["permission_wait_ms", "tool_wall_ms", "first_build_ms", "first_launch_ms", "repeated_result_bytes", "guidance_deliveries", "guidance_held", "redundant_after_renewal", "model_ms"] {
        assert!(totals.get(key).is_some(), "{key} is in the record: {totals}");
    }
}

/// S7: a command that names an image but did not write it shows an earlier
/// capture. The harness says so.
#[tokio::test]
async fn s7_a_stale_screenshot_is_named() {
    let root = spec_project("cont-s7");
    std::fs::write(root.join("shot.png"), "old").unwrap();
    // The capture is an hour old.
    std::process::Command::new("touch").args(["-d", "1 hour ago"]).arg(root.join("shot.png")).status().unwrap();
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\n")));
    steps.push(Mock::tool("c1", "run", json!({"command": "ls shot.png && echo captured shot.png"})));
    steps.push(Mock::tool("c2", "run", json!({"command": "printf 'new' > fresh.png"})));
    steps.push(Mock::done("Captured."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 200_000, 300_000);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let all = texts(&mock);
    assert!(all.iter().any(|t| t.contains("this command did not write shot.png")), "the stale capture is named");
    assert!(all.iter().all(|t| !t.contains("did not write fresh.png")), "a fresh capture is not named");
}

/// S8: a renewal after a successful visual change keeps the capture and
/// the commands that worked, and advises to finish.
#[tokio::test]
async fn s8_a_renewal_after_a_visual_change_advises_to_finish() {
    let root = spec_project("cont-s8");
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.glass\npub fn glass() -> f32 { 0.8 }\n")));
    steps.push(Mock::tool("c1", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/render.rs"})));
    steps.push(Mock::tool("l1", "run", json!({"command": "sleep 30", "background": true})));
    steps.push(Mock::tool("k1", "run", json!({"command": "printf 'png' > shot.png"})));
    steps.extend(pondering("p", 5, 16_000, "echo pondered"));
    steps.push(Mock::done("The glass shows."));
    steps.push(Mock::text("Done."));
    let (mut agent, mock) = agent(&root, steps, "openai", 20_000, 30_000);
    agent.workflow.brief = Some(crate::brief::Brief { priority: Some("the quality of the glass effect".into()), persistent: true, ..Default::default() });
    let session = record(&mut agent, &root);
    let (end, events) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(!renewals(&events).is_empty());
    let requests = mock.requests.lock().unwrap();
    let text = renewal_messages(&requests).last().unwrap().clone();
    drop(requests);
    for expected in ["## Continuation", "Last useful action", "Launch that worked: `sleep 30`", "Capture that worked: `printf 'png' > shot.png`", "Last capture: shot.png, after the last change", "Signatures of src/render.rs", "pub fn glass() -> f32", "That alone does not finish the work", "Finish when the requested scope works", "speculative refinement", "The user put first: \"the quality of the glass effect\""] {
        assert!(text.contains(expected), "{expected} is missing: {text}");
    }
    let totals = totals(&session);
    assert!(totals["first_build_ms"].is_null(), "`test -f` is a check, not a build");
    assert!(totals["first_launch_ms"].is_u64(), "the launch is measured: {totals}");
    save("cont-s8-finish.md", &format!("# S8. Renewal after a visual change\n\n{text}\n\n## Totals\n\n{totals:#}\n"));
    let _ = mock;
}

// piton: ContextRenewal.memory
/// S9: an interrupted handoff saves its operational state in the session.
/// A resume restores it, and the next handoff gets what still holds, with
/// secret values hidden.
#[tokio::test]
async fn s9_operational_state_survives_a_resume() {
    let root = spec_project("cont-s9");
    std::fs::write(root.join("build.sh"), "echo 'error[E0583]: file not found for module `glass`'\nexit 101\n").unwrap();
    let mut steps = start();
    steps.push(Mock::tool("e1", "edit", write("src/render.rs", "// piton: Renderer.frame\npub fn frame() {}\nmod glass;\n")));
    steps.push(Mock::tool("l1", "run", json!({"command": "API_TOKEN=s3cr3tvalue0123456789abcdefXYZ sleep 30", "background": true})));
    steps.push(Mock::tool("k1", "run", json!({"command": "printf 'png' > shot.png"})));
    steps.push(Mock::tool("b1", "run", json!({"command": "sh build.sh build 2>&1 | tail -5"})));
    steps.push(Mock::done("The build fails; I stop here."));
    steps.push(Mock::text("It still fails."));
    steps.push(Mock::text("Done."));
    let (mut agent, _mock) = agent(&root, steps, "openai", 200_000, 300_000);
    let session = record(&mut agent, &root);
    let (end, _) = run(&mut agent, "implement the renderer", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let saved = agent.memory.operations.clone();
    assert!(saved.failures.iter().any(|(s, d, _)| s.contains("build") || d.contains("E0583")), "the failure is saved: {saved:?}");
    let log = std::fs::read_to_string(&session).unwrap();
    let memory_events: Vec<&str> = log.lines().filter(|l| l.contains("\"memory\"")).collect();
    assert!(!memory_events.is_empty() && memory_events.iter().all(|l| !l.contains("s3cr3tvalue")), "no secret value in the saved state");

    // A new process resumes the session, and the next handoff continues.
    let loaded = crate::session::load(&session).unwrap();
    let resumed_steps = vec![
        Mock::tool("t1", "begin_implementation", json!({"outstanding": ["all"]})),
        Mock::done("Continuing from the saved state."),
        Mock::text("Nothing changed yet."),
        Mock::text("Done."),
        Mock::text("Done."),
    ];
    let (mut resumed, mock) = crate::renewal_tests::agent(&root, resumed_steps, "openai", 200_000, 300_000);
    resumed.resume(loaded);
    assert_eq!(resumed.memory.operations, saved, "the resume restores the state");
    let (end, _) = run(&mut resumed, "continue", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let requests = mock.requests.lock().unwrap();
    let first = requests.iter().find(|r| r.system.contains("Your role: the implementer")).unwrap_or_else(|| panic!("a handoff ran: {}", crate::tests::request_text(requests.last().unwrap())));
    let text = first.messages[0].text();
    for expected in ["State that the harness saved before the interruption", "Unresolved failure", "E0583", "Launch that worked: `API_TOKEN=<hidden> sleep 30`", "Capture that worked: `printf 'png' > shot.png`", "the harness runs none of these commands"] {
        assert!(text.contains(expected), "{expected} is missing: {text}");
    }
    assert!(!text.contains("s3cr3tvalue"));
    save("cont-s9-resume.md", &format!("# S9. Resume\n\n{text}\n"));
}

#[test]
fn saved_state_hides_secrets_and_refreshes() {
    use crate::memory::{sanitize, Operations};
    assert_eq!(sanitize("OPENAI_API_KEY=sk-abc cargo run"), "OPENAI_API_KEY=<hidden> cargo run");
    assert_eq!(sanitize("curl -H Authorization: Bearer abc.def http://x"), "curl -H Authorization: Bearer <hidden> http://x");
    assert_eq!(sanitize("tool --password hunter2 --verbose"), "tool --password <hidden> --verbose");
    assert_eq!(sanitize("run aZ9aZ9aZ9aZ9aZ9aZ9aZ9aZ9aZ9aZ9aZ9aZ9 now"), "run <hidden> now");
    assert_eq!(sanitize("cargo run --release -- --scale 2"), "cargo run --release -- --scale 2");
    let root = spec_project("cont-saved");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "one").unwrap();
    let revision = crate::memory::revision_of(&root, "src/a.rs");
    let mut operations = Operations {
        objective: "Renderer".into(),
        failures: vec![("run `cargo build`: exit code 101".into(), "error[E0583]".into(), vec![("src/a.rs".into(), revision)])],
        patterns: vec!["`ls src` gave the same result 3 times".into()],
        declarations: vec![("Renderer".into(), "fp1".into())],
        launch: Some("cargo run".into()),
        environment: crate::memory::environment(&root),
        ..Default::default()
    };
    let same: std::collections::BTreeMap<String, String> = [("Renderer".to_string(), "fp1".to_string())].into();
    operations.refresh(&root, &same);
    assert_eq!(operations.patterns.len(), 1, "unchanged declarations keep the patterns");
    assert!(!operations.render(&root).contains("out of date"));
    std::fs::write(root.join("src/a.rs"), "two").unwrap();
    assert!(operations.render(&root).contains("may be out of date: src/a.rs changed since"), "a changed file marks the failure");
    let changed: std::collections::BTreeMap<String, String> = [("Renderer".to_string(), "fp2".to_string())].into();
    operations.refresh(&root, &changed);
    assert!(operations.patterns.is_empty(), "a changed declaration is new work: its old patterns leave");
    std::fs::write(root.join("Cargo.lock"), "changed dependencies").unwrap();
    operations.refresh(&root, &changed);
    assert!(operations.launch.is_none(), "a changed environment drops the commands");
}
