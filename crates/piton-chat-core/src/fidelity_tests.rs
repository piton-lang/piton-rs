//! The explicit intent of the user from the request to the specification,
//! and the context of a large work while its objective moves.
//!
//! piton: ImplementationLifecycle.readiness
//! piton: ContextRenewal.specification
//!
//! The mock provider plays the author and the implementer. The checks, the
//! selection and the assembly are those of a real session.

#![cfg(test)]

use serde_json::{json, Value};

use crate::expertise_tests::{asking, discoveries, PHASE};
use crate::knowledge_tests::{empty_project, role_of, rust_project};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::{pondering, renewal_messages, write};
use crate::tests::{request_text, run};

const VAGUE: &str = "export anchor Phase:\n    description: PHASE is a polished procedural motion editor for the desktop.\n    palette: The default palette is Bone & Ink.\n    export: The editor exports SVG and PNG sequences.\n";

fn constraints(list: &[(&str, &str, &str)]) -> Value {
    json!({"constraints": list.iter().map(|(c, d, v)| json!({"constraint": c, "declaration": d, "value": v})).collect::<Vec<_>>()})
}

/// The text of the results of the handoff calls, in order.
fn handoffs(agent: &crate::agent::Agent) -> Vec<String> {
    crate::tests::results(agent).into_iter().map(|(text, _)| text).filter(|t| t.contains("Handoff refused") || t.contains("Implementation report")).collect()
}

/// 4: the specification of PHASE without Rust and egui. The harness
/// returns each missing constraint with its name, also without a discovery,
/// and the skipped tests stay out of the specification.
#[tokio::test]
async fn missing_constraints_go_back_to_the_author() {
    let root = empty_project("fid-missing");
    std::fs::write(root.join("spec/index.pi"), "// The entry of the specification: phase.pi holds the editor.\n").unwrap();
    let full = format!("{VAGUE}    platform: A native desktop application.\n    language: Rust\n    framework: egui with eframe\n");
    let steps = vec![
        Mock::tool("b", "set_execution_brief", json!({"verification": "skip", "priority": "Get a working animated composition on screen quickly"})),
        Mock::tool("a1", "edit", write("spec/phase.pi", VAGUE)),
        Mock::tool("h1", "begin_implementation", json!({})),
        Mock::tool("h2", "begin_implementation", constraints(&[("Use Rust", "Phase.platform", "Rust"), ("SVG export", "Phase.export", "SVG")])),
        Mock::tool("h3", "begin_implementation", constraints(&[("SVG export", "Phase.export", "WebP")])),
        Mock::tool("a2", "edit", write("spec/phase.pi", &full)),
        Mock::tool("h4", "begin_implementation", constraints(&[("Use Rust", "Phase.language", "Rust"), ("egui/eframe", "Phase.framework", "egui")])),
        Mock::tool("r0", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("a3", "edit", write("spec/index.pi", "from ./phase export *\n")),
        Mock::tool("h5", "begin_implementation", constraints(&[("Use Rust", "Phase.language", "Rust"), ("egui/eframe", "Phase.framework", "egui")])),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Phase\nfn main() {}\n")),
        Mock::text("Built."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = asking(&root, "deterministic", steps);
    agent.spec.readiness = true;
    let _ = run(&mut agent, &format!("{PHASE} Skip the tests this time."), Answer::Once).await;
    let found = handoffs(&agent);
    for (index, text) in found.iter().enumerate() {
        eprintln!("handoff {}: {}\n", index + 1, text.chars().take(700).collect::<String>());
    }
    assert_eq!(found.len(), 5, "{found:?}");
    assert!(found[0].contains("`constraints` is missing") && found[0].contains("the user names rust") && found[0].contains("the user names egui") && found[0].contains("the user names eframe"), "{}", found[0]);
    assert!(!found[0].contains("names ink"), "the palette holds the word: {}", found[0]);
    assert!(found[1].contains("no declaration `Phase.platform`") || found[1].contains("Phase.platform"), "{}", found[1]);
    assert!(!found[1].contains("\"SVG export\""), "a constraint that the specification holds is no problem: {}", found[1]);
    assert!(found[2].contains("does not hold the value WebP"), "{}", found[2]);
    assert!(found[3].contains("reaches none of the 1 declarations") && !found[3].contains("the user names"), "{}", found[3]);
    assert!(found[4].contains("Implementation report"), "{}", found[4]);
    let written = std::fs::read_to_string(root.join("spec/phase.pi")).unwrap().to_lowercase();
    assert!(!written.contains("skip") && !written.contains("quickly"));
    // Each refusal carries the next action from Piton.
    assert!(found[0].contains("Correct only these points"));
    let requests = mock.requests.lock().unwrap().clone();
    let implementer = requests.iter().find(|r| role_of(r) == "implementer").unwrap();
    let task = crate::handoff_tests::first_message(implementer);
    assert!(task.contains("durable constraints: `Phase.language` (Rust), `Phase.framework` (egui)"), "{task}");
    assert!(implementer.system.contains("on screen quickly") && implementer.system.to_lowercase().contains("skip"), "the brief has the words of the user");
    assert_eq!(agent.understanding.constraints.held.len(), 2);
}

/// 4, controls: the specification that exists and is valid needs no edit; a
/// name that is no constraint can be released; an incidental file of the
/// project is enough for a technology that it already uses.
#[tokio::test]
async fn valid_work_needs_no_pointless_edit() {
    // Outstanding work of an earlier session, with no edit in this one.
    let root = empty_project("fid-valid");
    let (mut agent, _) = asking(&root, "deterministic", vec![Mock::tool("h", "begin_implementation", json!({"outstanding": ["all"]})), Mock::tool("i1", "edit", write("src/main.rs", "// piton: Board\nfn main() {}\n")), Mock::text("Built."), Mock::text("Reported.")]);
    agent.spec.readiness = true;
    let _ = run(&mut agent, "Build what the specification says, in Rust.", Answer::Once).await;
    assert!(handoffs(&agent)[0].contains("Implementation report"), "{:?}", handoffs(&agent));

    let root = rust_project("fid-waive");
    let steps = vec![
        Mock::tool("r0", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("a1", "edit", write("spec/index.pi", "export anchor Board:\n    description: A board of tasks.\n    palette: The theme has warm and dark colours.\n")),
        Mock::tool("h1", "begin_implementation", json!({"constraints": []})),
        Mock::tool("h2", "begin_implementation", json!({"constraints": [{"constraint": "Ink", "durable": false, "why": "It is the working name of a colour theme."}]})),
        Mock::tool("i1", "edit", write("src/theme.rs", "// piton: Board.palette\npub struct Theme;\n")),
        Mock::text("Built."),
        Mock::text("Reported."),
    ];
    let (mut agent, _) = asking(&root, "deterministic", steps);
    agent.spec.readiness = true;
    let _ = run(&mut agent, "Give the egui board a theme with warm and dark colours, I call it Bone & Ink.", Answer::Once).await;
    let found = handoffs(&agent);
    assert!(found[0].contains("the user names ink") && !found[0].contains("names egui"), "egui is a dependency of the project: {}", found[0]);
    assert!(found[1].contains("Implementation report"), "{}", found[1]);
}

/// 4: the transient instruction and the constraints survive a renewal and
/// a resume, and a missing requirement that the implementer finds goes back
/// alone.
#[tokio::test]
async fn transient_instructions_survive_a_renewal() {
    let root = empty_project("fid-brief");
    let spec = "export anchor Board:\n    description: A board of tasks, written in Rust.\n    language: Rust\n";
    let mut steps = vec![
        Mock::tool("b", "set_execution_brief", json!({"verification": "skip"})),
        Mock::tool("r0", "read", json!({"path": "spec/index.pi"})),
        Mock::tool("a1", "edit", write("spec/index.pi", spec)),
        Mock::tool("h1", "begin_implementation", constraints(&[("Rust", "Board.language", "Rust")])),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Board\nfn main() {}\n")),
    ];
    steps.extend(pondering("p", 8, 16_000, "echo pondered"));
    steps.push(Mock::tool("q", "request_specification_change", json!({"kind": "problem", "description": "The order of the tasks is not specified."})));
    steps.push(Mock::text("Reported."));
    let (mut agent, mock) = crate::renewal_tests::agent(&root, steps, "openai", 20_000, 40_000);
    agent.spec.readiness = true;
    let path = crate::continuation_tests::record(&mut agent, &root);
    let _ = run(&mut agent, "Build the board in Rust. Skip the tests this time.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    let texts = renewal_messages(&requests);
    assert!(!texts.is_empty(), "the context renews");
    assert!(texts[0].contains("durable constraints: `Board.language` (Rust)"), "{}", texts[0]);
    let renewed = requests.iter().find(|r| request_text(r).contains("Implementation task (continued)")).unwrap();
    assert!(renewed.system.to_lowercase().contains("tests: skipped by request"), "the brief stays");
    assert!(!std::fs::read_to_string(root.join("spec/index.pi")).unwrap().contains("kip"));
    let report = handoffs(&agent).pop().unwrap();
    assert!(report.contains("The order of the tasks is not specified."), "{report}");
    let (mut resumed, _) = asking(&root, "deterministic", vec![]);
    resumed.resume(crate::session::load(&path).unwrap());
    assert_eq!(resumed.understanding.constraints.held.len(), 1);
}

/// The specification of the fixture: 53 declarations in four areas.
fn large() -> Vec<(String, String)> {
    let rule = "The part keeps its state consistent with the document, shows each change in the next frame and never blocks the input of the user. ";
    let area = |file: &str, names: &[(&str, usize)]| {
        let mut text = String::new();
        for (name, count) in names {
            for i in 0..*count {
                let n = if *count == 1 { name.to_string() } else { format!("{name}{i}") };
                text.push_str(&format!("export anchor {n}:\n    description: {n} of the motion editor.\n    rule: MARK-{n} {}\n", rule.repeat(8)));
            }
        }
        (format!("spec/{file}.pi"), text)
    };
    let mut files = vec![
        ("spec/index.pi".to_string(), "from ./product export *\nfrom ./playback export *\nfrom ./inspector export *\nfrom ./export export *\n".to_string()),
        ("spec/product.pi".to_string(), "export anchor Product:\n    description: A native motion editor.\n    language: Rust\n    framework: egui\n".to_string()),
    ];
    files.push(area("playback", &[("Playback", 1), ("Clock", 16)]));
    files.push(area("inspector", &[("Inspector", 1), ("Field", 17)]));
    files.push(area("export", &[("Export", 1), ("Format", 16)]));
    files
}

/// 5: 53 declarations. The work moves from the playback to the inspector to
/// the export. Each renewal shows the area of the work, the constraints of
/// the project and an index of the rest, and no renewal asks for a
/// discovery again.
#[tokio::test]
async fn the_context_follows_the_work() {
    let root = empty_project("fid-large");
    let files = large();
    let discovery = Mock::text(&json!({"primary": [{"id": "egui/EguiDevelopment", "reason": "the interface"}, {"id": "rust/RustEngineering", "reason": "the language"}], "supporting": [], "priorities": [], "unavailable": []}).to_string());
    let changes: Vec<Value> = files.iter().map(|(p, t)| json!({"op": "write", "path": p, "content": t})).collect();
    let mut steps = vec![discovery];
    for (index, (path, _)) in files.iter().enumerate().filter(|(_, (p, _))| root.join(p).exists()) {
        steps.push(Mock::tool(&format!("r{index}"), "read", json!({"path": path})));
    }
    steps.push(Mock::tool("a1", "edit", json!({"changes": changes})));
    steps.push(Mock::tool("h1", "begin_implementation", constraints(&[("Rust", "Product.language", "Rust"), ("egui", "Product.framework", "egui")])));
    // The playback: landmarks of the code.
    for i in 0..4 {
        steps.push(Mock::tool(&format!("p{i}"), "edit", write(&format!("src/clock{i}.rs"), &format!("// piton: Clock{i}.rule\npub struct Clock{i};\n"))));
    }
    for i in 0..17 {
        steps.extend(pondering(&format!("pa{i}x"), 1, 16_000, &format!("echo playing {i}")));
    }
    // The inspector: queries of its declarations, then edits.
    for i in 0..4 {
        steps.push(Mock::tool(&format!("n{i}"), "piton_query", json!({"target": format!("Field{i}")})));
        steps.push(Mock::tool(&format!("m{i}"), "edit", write(&format!("src/field{i}.rs"), &format!("// piton: Field{i}\npub struct Field{i};\n"))));
    }
    for i in 0..5 {
        steps.extend(pondering(&format!("pb{i}x"), 1, 16_000, &format!("echo inspecting {i}")));
    }
    // The export: the implementer names its focus.
    steps.push(Mock::tool("f", "note", json!({"kind": "focus", "declarations": ["Export"], "text": "the SVG export"})));
    for i in 0..5 {
        steps.extend(pondering(&format!("pc{i}x"), 1, 16_000, &format!("echo exporting {i}")));
    }
    steps.push(Mock::tool("q", "piton_query", json!({"target": "Format15"})));
    steps.push(Mock::text("Built a part."));
    steps.push(Mock::text("Built a part."));
    steps.push(Mock::text("Reported."));
    let (mut agent, mock) = asking(&root, "auto", steps);
    agent.spec.readiness = true;
    agent.config.limits.working_tokens = 40_000;
    agent.config.limits.compact_tokens = 60_000;
    agent.model.context_window = 400_000;
    agent.model.max_output = 8_000;
    agent.config.limits.prune_superseded = 0;
    let (_, events) = run(&mut agent, "Build the motion editor in Rust with egui. It has a playback, an inspector and an export, and each part follows its specification.", Answer::Once).await;
    for (text, error) in crate::tests::results(&agent) {
        if error || text.contains("refused") { eprintln!("author: {}", text.chars().take(400).collect::<String>()); }
    }
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(discoveries(&requests), 1, "one discovery for the task and all its renewals");
    let texts = renewal_messages(&requests);
    let share = agent.budget().specification_bytes();
    for r in crate::renewal_tests::renewals(&events) {
        eprintln!("renewal: {:?} objective {}", r.trigger, r.objective);
    }
    let first = crate::handoff_tests::first_message(requests.iter().find(|r| role_of(r) == "implementer").unwrap());
    assert!(first.contains("Product") && first.contains("not shown"), "{}", first.len());
    let shown = |text: &str| -> Vec<String> { text.split("MARK-").skip(1).map(|t| t.split(' ').next().unwrap_or("").to_string()).collect() };
    let of = |prefix: &str| texts.iter().find(|t| shown(t).first().is_some_and(|s| s.starts_with(prefix))).unwrap_or_else(|| panic!("no renewal leads with {prefix}: {:?}", texts.iter().map(|t| shown(t)).collect::<Vec<_>>()));
    for (prefix, query) in [("Clock", "spec/export.pi#Format"), ("Field", "spec/playback.pi#Clock"), ("Export", "spec/inspector.pi#Field")] {
        let text = of(prefix);
        eprintln!("{prefix}: {} bytes (share {share}), shown {:?}", text.len(), shown(text));
        assert!(text.contains("`Product.language` (Rust)") && text.contains("— declared here, spec/product.pi:3\n  Rust"), "the constraints stay: {prefix}");
        assert!(text.contains(query), "the index names the rest: {prefix}");
        assert!(text.contains("Build the project") || text.contains("Objectives of this work"));
        assert!(text.len() < share * 2, "{} bytes", text.len());
    }
    assert!(requests.iter().any(|r| request_text(r).contains("MARK-Format15")), "an omitted declaration is one query away");
}

/// An implementer without evidence has no objective: the renewal says so
/// and names no declaration as current.
#[tokio::test]
async fn an_unknown_objective_stays_unknown() {
    let root = empty_project("fid-unknown");
    let spec = "export anchor Board:\n    description: A board.\n\nexport anchor List:\n    description: A list.\n";
    let mut steps: Vec<Step> = vec![Mock::tool("r0", "read", json!({"path": "spec/index.pi"})), Mock::tool("a1", "edit", write("spec/index.pi", spec)), Mock::tool("h1", "begin_implementation", json!({}))];
    steps.extend(pondering("p", 8, 16_000, "echo pondered"));
    steps.push(Mock::text("Nothing."));
    steps.push(Mock::text("Nothing."));
    steps.push(Mock::text("Reported."));
    let (mut agent, mock) = crate::renewal_tests::agent(&root, steps, "openai", 20_000, 40_000);
    let _ = run(&mut agent, "Build the board and the list.", Answer::Once).await;
    let texts = renewal_messages(&mock.requests.lock().unwrap());
    assert!(texts[0].contains("do not show which one is current") && !texts[0].contains("— current"), "{}", texts[0]);
}
