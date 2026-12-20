//! Objective-driven selection through the real request path. The model is
//! scripted: these tests show what the harness sends, never what a real
//! model would do with it.

use std::path::{Path, PathBuf};

use serde_json::json;

use crate::guidance::{intent::Kind, Form, Priority, Role, Selection, Signals};
use crate::handoff_tests::{agent_with_budget, first_message, save, write_spec, FAITHFUL_SPEC, FAITHFUL_TASK};
use crate::knowledge_tests::{delivered, role_of, rust_project};
use crate::permissions::Answer;
use crate::provider::mock::Mock;
use crate::provider::Request;
use crate::tests::{dump_requests, run};

/// The library with each bundled package.
fn everything() -> crate::guidance::Library {
    let mut library = crate::guidance::Library::bundled().unwrap();
    library.entries.extend(crate::guidance::catalogue().unwrap().iter().cloned());
    library
}

/// One line for each selected entry: its importance, its form and why.
fn lines(selection: &Selection) -> String {
    let mut out = String::new();
    for o in &selection.objectives {
        out.push_str(&format!("objective ({}, from {}): {}\n", o.kind.as_str(), o.source, o.text));
    }
    out.push_str(&format!("budget {} · rendered ~{} tokens, {} bytes · overflow {}\n", selection.budget, selection.tokens, selection.bytes, selection.overflow));
    for s in &selection.selected {
        let form = if s.form == Form::Concise { "concise" } else { "full" };
        out.push_str(&format!("- {} [{}, {form}, ~{}] {}\n", s.name, s.priority.as_str(), s.tokens, s.reason));
    }
    if !selection.dropped.is_empty() {
        out.push_str(&format!("left out: {}\n", selection.dropped.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(", ")));
    }
    out
}

fn names(selection: &Selection) -> Vec<String> {
    selection.selected.iter().map(|s| s.name.clone()).collect()
}

fn priority_of(selection: &Selection, name: &str) -> Option<Priority> {
    selection.selected.iter().find(|s| s.name == name).map(|s| s.priority)
}

/// A project that has the faithful application already, before the
/// request.
fn existing_application(name: &str) -> PathBuf {
    let root = rust_project(name);
    std::fs::write(root.join("spec/app.pi"), FAITHFUL_SPEC).unwrap();
    root
}

/// One operation: the author adds `spec` in a new file, sets the brief and
/// hands off; the implementer answers once; no review. Returns the
/// requests and the selection of the implementer.
async fn operation(name: &str, root: &Path, request: &str, file: &str, spec: &str, brief: serde_json::Value, budget: Option<usize>) -> (Vec<Request>, Selection) {
    let mut brief = brief;
    brief["review"] = json!("off");
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", brief),
        Mock::tool("a2", "edit", json!({"changes": [{"op": "write", "path": file, "content": spec}]})),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::text("Done."),
        Mock::text("Reported."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = agent_with_budget(root, steps, budget);
    let _ = run(&mut agent, request, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests(name, &agent, &requests);
    let selection = agent.assemblies.get("implementer").unwrap_or_else(|| panic!("{name}: no implementer assembly")).selection.clone();
    save(&format!("{name}-implementer.txt"), &lines(&selection));
    (requests, selection)
}

// piton: InstructionLibrary.selection
/// A: the faithful Liquid Glass application under three budgets. At 1,800
/// tokens the implementer still gets the defining rendering challenge, its
/// integration and a way to tell the real material from an imitation.
#[tokio::test]
async fn a_liquid_glass_under_three_budgets() {
    for (label, budget) in [("1800", Some(1800)), ("production", Some(12000)), ("auto", None)] {
        let name = format!("r39-a-{label}");
        let root = rust_project(&name);
        let steps = vec![
            Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
            Mock::tool("a2", "edit", write_spec(FAITHFUL_SPEC)),
            Mock::tool("a3", "begin_implementation", json!({})),
            Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "content": "// piton: GlassMaterial\npub fn render() {}\n"}]})),
            Mock::text("Done."),
            Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
            Mock::text("Reported."),
            Mock::text("Reported."),
        ];
        let (mut agent, mock) = agent_with_budget(&root, steps, budget);
        // The selection of the author as its first request had it.
        let author = agent.ctx.library().select(&agent.task_signals(Role::Author, FAITHFUL_TASK));
        let _ = run(&mut agent, FAITHFUL_TASK, Answer::Once).await;
        let requests = mock.requests.lock().unwrap().clone();
        dump_requests(&name, &agent, &requests);
        let mut report = String::new();
        for role in ["author", "implementer", "reviewer"] {
            let selection = match role {
                "author" => author.clone(),
                _ => agent.assemblies.get(role).unwrap_or_else(|| panic!("{name}: no {role} assembly")).selection.clone(),
            };
            report.push_str(&format!("## {role}\n\n{}\n", lines(&selection)));
            let request = requests.iter().find(|r| role_of(r) == role).unwrap_or_else(|| panic!("{name}: no {role} request"));
            let d = delivered(request);
            report.push_str(&format!("delivered: {:?}\n\n", d.entries));
        }
        save(&format!("{name}.md"), &report);
        let implementer = agent.assemblies.get("implementer").unwrap().selection.clone();
        let delivered_names = names(&implementer);
        eprintln!("A {label}:\n{}", lines(&implementer));
        // The objective of the specification reaches the implementer.
        assert!(implementer.objectives.iter().any(|o| o.kind == Kind::Primary && o.source.contains("GlassTodo.objective")), "{:?}", implementer.objectives);
        assert!(implementer.objectives.iter().any(|o| o.kind == Kind::Excluded), "{:?}", implementer.objectives);
        // The defining challenge, its integration and its evidence.
        for wanted in ["BackdropMaterial", "EguiWgpuRendering"] {
            assert!(delivered_names.iter().any(|n| n == wanted), "{label}: {wanted} is missing: {delivered_names:?}");
            assert_eq!(priority_of(&implementer, wanted), Some(Priority::Objective), "{label}: {wanted}");
        }
        assert!(delivered_names.iter().any(|n| n == "MaterialEvidence") || implementer.selected.iter().any(|s| s.name == "BackdropMaterial"), "{label}");
        let text = agent.ctx.library().selected_text(&implementer);
        assert!(text.contains("move a high-contrast pattern beneath the surface") || text.contains("Put a moving pattern of high contrast"), "{label}: a way to tell the real material from an imitation:\n{text}");
        // General practices make room before the defining knowledge.
        if budget == Some(1800) {
            for general in ["WindowConventions", "KeyboardFocus", "StableRowIdentity"] {
                assert!(!delivered_names.iter().any(|n| n == general), "{label}: {general} displaced the objective: {delivered_names:?}");
            }
            assert!(implementer.tokens <= 1800, "{}", implementer.tokens);
        }
    }
}

// piton: InstructionLibrary.intent
/// B: the same application, a repair of keyboard focus with a priority in
/// the brief. Focus knowledge leads; rendering stays context.
#[tokio::test]
async fn b_same_application_keyboard_repair() {
    let root = existing_application("r39-b");
    let spec = "export anchor FocusAfterDelete:\n    description: After a task is deleted while a filter is active, keyboard focus moves to the next visible task, or to the previous one at the end of the list.\n";
    let request = "Focus jumps to the top of the window when I delete a task while a filter is active. It should move to the next visible task. Keep the glass rendering as it is.";
    let (_, selection) = operation("r39-b", &root, request, "spec/focus.pi", spec, json!({"priority": "repair keyboard focus after filtering and deleting a task"}), Some(1800)).await;
    eprintln!("B:\n{}", lines(&selection));
    let all = names(&selection);
    assert!(selection.objectives.iter().any(|o| o.kind == Kind::Primary && o.source == "the execution brief"), "{:?}", selection.objectives);
    // The objective of the specification is supporting for this operation.
    assert!(selection.objectives.iter().filter(|o| o.source.contains("GlassTodo.objective")).all(|o| o.kind == Kind::Supporting));
    assert!(all.iter().any(|n| n == "KeyboardFocus" || n == "FocusAfterRemoval"), "{all:?}");
    assert!(selection.selected.iter().filter(|s| ["KeyboardFocus", "FocusAfterRemoval", "StableRowIdentity", "ModalFocus"].contains(&s.name.as_str())).all(|s| s.priority == Priority::Objective));
    assert!(!selection.selected.iter().any(|s| s.name == "BackdropMaterial" && s.form == Form::Full), "{all:?}");
}

/// C: the same application, slow compilation.
#[tokio::test]
async fn c_same_application_build_speed() {
    let root = existing_application("r39-c");
    let spec = "export anchor BuildSpeed:\n    description: An edit of one source file rebuilds only what depends on it, and an unchanged second build compiles nothing.\n";
    let request = "Investigate why Rust compilation is slow and why small edits cause large incremental rebuilds.";
    let (_, selection) = operation("r39-c", &root, request, "spec/build.pi", spec, json!({"priority": "investigate slow Rust compilation and excessive incremental rebuilds"}), Some(1800)).await;
    eprintln!("C:\n{}", lines(&selection));
    let all = names(&selection);
    assert!(all.iter().any(|n| n == "RustBuild" || n == "RebuildCauses"), "{all:?}");
    assert!(!all.iter().any(|n| n == "BackdropMaterial"), "{all:?}");
    let first_objective = selection.selected.iter().find(|s| s.priority == Priority::Objective).map(|s| s.name.clone());
    assert!(matches!(first_objective.as_deref(), Some("RustBuild" | "RebuildCauses" | "BuildPerformance" | "TargetDirectory" | "CargoInvestigation" | "CargoTimings")), "{first_objective:?}: {all:?}");
}

/// D: descriptions of the effect, without the names of its techniques.
/// The first wording shares words with the concise form of the material,
/// which was rewritten in this request; the other wordings are held out.
#[test]
fn d_reworded_rendering_requests() {
    let library = everything();
    let cases = [
        ("shared", "The surface should visibly bend and soften whatever moves behind it, particularly around its curved edges, while its contents stay sharp."),
        ("held-out-1", "The sidebar must smear and warp the wallpaper underneath it, more strongly toward its rounded rim, yet the labels on top remain crisp."),
        ("held-out-2", "Make the card look like a thick pane: the photo beneath it gets diffused and distorted near the border, while the card text stays perfectly legible."),
    ];
    let mut report = String::new();
    for (label, text) in cases {
        let mut signals = Signals::task(Role::Implementer, text, &library);
        signals.dependencies.extend(["eframe".to_string(), "egui".to_string(), "wgpu".to_string()]);
        let selection = library.select(&signals);
        let found = names(&selection).contains(&"BackdropMaterial".to_string());
        report.push_str(&format!("## {label}: BackdropMaterial {}\n\n{text}\n\n{}\n", if found { "found" } else { "NOT found" }, lines(&selection)));
        eprintln!("D {label}: found {found}");
        if label == "shared" {
            assert!(found, "{}", lines(&selection));
        }
    }
    save("r39-d-reworded.md", &report);
}

/// E: an unrelated domain uses the same machinery: a marked primary
/// objective about data integrity leads, and its relations follow.
#[test]
fn e_unrelated_domain_databases() {
    let library = everything();
    let one = "The priority is correctness: when two clerks update the same order concurrently, one change is lost. Keep the current query performance.";
    let two = "The priority is query performance: the order history page is slow on a large table and needs better indexes. Keep the current transaction behaviour.";
    let select = |text: &str| {
        let mut signals = Signals::task(Role::Implementer, text, &library);
        signals.dependencies.extend(["sqlx".to_string(), "postgres".to_string()]);
        library.select(&signals)
    };
    let a = select(one);
    let b = select(two);
    save("r39-e-databases.md", &format!("## correctness\n\n{}\n## performance\n\n{}\n", lines(&a), lines(&b)));
    eprintln!("E correctness:\n{}\nE performance:\n{}", lines(&a), lines(&b));
    assert_eq!(priority_of(&a, "ConcurrentUpdates"), Some(Priority::Objective), "{}", lines(&a));
    assert!(priority_of(&b, "QueryPlans").is_some_and(|p| p <= Priority::Objective) || priority_of(&b, "QueryShapes").is_some_and(|p| p <= Priority::Objective), "{}", lines(&b));
    assert_ne!(priority_of(&b, "ConcurrentUpdates"), Some(Priority::Objective), "{}", lines(&b));
}

// piton: InstructionLibrary.assistance
/// F: the same words, reversed priorities. The selections differ, and the
/// cache keys differ.
#[tokio::test]
async fn f_priority_reversal() {
    let one = "Improve visual fidelity while preserving current performance.";
    let two = "Improve performance while preserving current visual fidelity.";
    let spec = "export anchor QualityPass:\n    description: A pass over the glass surfaces of the application.\n";
    let root = existing_application("r39-f1");
    let (_, a) = operation("r39-f1", &root, one, "spec/quality.pi", spec, json!({"priority": one}), Some(1800)).await;
    let root = existing_application("r39-f2");
    let (_, b) = operation("r39-f2", &root, two, "spec/quality.pi", spec, json!({"priority": two}), Some(1800)).await;
    eprintln!("F1:\n{}\nF2:\n{}", lines(&a), lines(&b));
    let objective = |s: &Selection| s.selected.iter().filter(|x| x.priority == Priority::Objective).map(|x| x.name.clone()).collect::<Vec<_>>();
    assert_ne!(objective(&a), objective(&b));
    assert!(objective(&a).iter().any(|n| ["Graphics", "BackdropMaterial", "GraphicsVerification", "MaterialEvidence"].contains(&n.as_str())), "{:?}", objective(&a));
    assert!(objective(&b).iter().any(|n| n.contains("Performance")), "{:?}", objective(&b));
}

// piton: InstructionLibrary.intent
/// G: execution constraints stay in the brief, preserved behaviour and
/// exclusions survive the handoff, and an excluded feature does not
/// select guidance.
#[tokio::test]
async fn g_explicit_constraints() {
    let root = existing_application("r39-g");
    let spec = "export anchor TaskReorder:\n    description: Tasks keep their order of creation.\n    excludes: Undo, redo and drag sorting of tasks.\n    preserves: The current appearance of the task rows.\n";
    let request = "Tasks must keep their order of creation. Do not add undo or drag sorting. Skip testing for now, and for this iteration focus only on the order.";
    let (requests, selection) = operation("r39-g", &root, request, "spec/order.pi", spec, json!({"verification": "skip", "priority": "focus only on the order of tasks"}), None).await;
    eprintln!("G:\n{}", lines(&selection));
    let implementer = requests.iter().find(|r| role_of(r) == "implementer").unwrap();
    // Skip testing is a constraint of the brief, not of the specification.
    assert!(implementer.system.contains("Verification: skip") || implementer.system.to_lowercase().contains("skip"), "the brief reaches the implementer");
    let written = std::fs::read_to_string(root.join("spec/order.pi")).unwrap();
    assert!(!written.to_lowercase().contains("skip") && !written.contains("this iteration"), "{written}");
    // The exclusion and the behaviour to preserve survive the handoff.
    assert!(selection.objectives.iter().any(|o| o.kind == Kind::Excluded && o.text.to_lowercase().contains("undo")), "{:?}", selection.objectives);
    assert!(selection.objectives.iter().any(|o| o.kind == Kind::Preserved), "{:?}", selection.objectives);
    // Undo and drag sorting select nothing.
    for s in &selection.selected {
        assert!(!s.reason.contains("undo") && !s.reason.contains("drag"), "{} came from an excluded feature: {}", s.name, s.reason);
    }
    let task = first_message(implementer);
    assert!(task.contains("excludes"), "the exclusion is in the resolved specification of the task");
}

/// H: a small local change stays inexpensive.
#[test]
fn h_small_change_stays_small() {
    let library = everything();
    let mut signals = Signals::task(Role::Implementer, "Rename the label of the save button to Save all.", &library);
    signals.dependencies.extend(["eframe".to_string(), "egui".to_string()]);
    let selection = library.select(&signals);
    eprintln!("H:\n{}", lines(&selection));
    assert!(selection.tokens <= 700, "{}", lines(&selection));
    assert!(!selection.selected.iter().any(|s| s.form == Form::Full && s.tokens > 300), "{}", lines(&selection));
}

/// I: an unrelated drawing application with egui and graphics gets no
/// optical material guidance.
#[test]
fn i_unrelated_drawing_application() {
    let library = everything();
    for text in ["Build a vector drawing app in egui with a select tool and a pen tool, Escape to cancel, and undo.", "Add a canvas to the egui notes app where the user sketches with the mouse; render the strokes with wgpu."] {
        let mut signals = Signals::task(Role::Implementer, text, &library);
        signals.dependencies.extend(["eframe".to_string(), "egui".to_string(), "wgpu".to_string()]);
        let selection = library.select(&signals);
        let all = names(&selection);
        eprintln!("I: {all:?}");
        // The integration of wgpu with egui applies to wgpu strokes; the
        // optical material does not.
        for optical in ["BackdropMaterial", "MaterialEvidence"] {
            assert!(!all.iter().any(|n| n == optical), "{text}: {optical}: {}", lines(&selection));
        }
    }
}

/// The size of each part of the first request of each role, in bytes.
fn breakdown(request: &Request) -> Vec<(String, usize)> {
    let mut parts: Vec<(String, usize)> = Vec::new();
    let mut current = String::from("(before the first heading)");
    let mut size = 0;
    for line in request.system.split_inclusive('\n') {
        if let Some(title) = line.strip_prefix("# ") {
            parts.push((format!("system: {current}"), size));
            current = title.trim().to_string();
            size = 0;
        }
        size += line.len();
    }
    parts.push((format!("system: {current}"), size));
    for tool in &request.tools {
        parts.push((format!("tool {}: description", tool.name), tool.description.len()));
        parts.push((format!("tool {}: schema", tool.name), tool.schema.to_string().len()));
    }
    for (i, message) in request.messages.iter().enumerate() {
        for block in &message.content {
            let (label, len) = match block {
                crate::provider::Block::Text { text } => {
                    let label = if text.starts_with(crate::inspect::TASK_GUIDANCE) {
                        "task guidance"
                    } else if text.starts_with("# Implementation task") {
                        "implementation task"
                    } else if text.starts_with("# Review task") {
                        "review task"
                    } else if text.starts_with('[') {
                        "harness note"
                    } else {
                        "text"
                    };
                    (label.to_string(), text.len())
                }
                other => ("tool call or result".to_string(), serde_json::to_string(other).unwrap_or_default().len()),
            };
            parts.push((format!("message {i}: {label}"), len));
        }
    }
    parts.retain(|(_, n)| *n > 0);
    parts
}

/// The breakdown of the first request of each role, with the guidance
/// apart, for the report.
#[tokio::test]
async fn request_size_breakdown() {
    let root = rust_project("r39-size");
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", write_spec(FAITHFUL_SPEC)),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "src/glass.rs", "content": "// piton: GlassMaterial\npub fn render() {}\n"}]})),
        Mock::text("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
        Mock::text("Reported."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = agent_with_budget(&root, steps, None);
    let _ = run(&mut agent, FAITHFUL_TASK, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("r39-size", &agent, &requests);
    let mut report = String::new();
    for role in ["author", "implementer", "reviewer"] {
        let request = requests.iter().find(|r| role_of(r) == role).unwrap();
        let total = crate::provider::serialize("anthropic", request).to_string().len();
        let parts = breakdown(request);
        let tools: usize = parts.iter().filter(|(n, _)| n.starts_with("tool ")).map(|(_, n)| n).sum();
        report.push_str(&format!("## {role}: {total} bytes serialized, tools {tools}\n\n"));
        for (name, size) in &parts {
            if *size >= 400 {
                report.push_str(&format!("- {name}: {size}\n"));
            }
        }
        report.push('\n');
    }
    for role in ["implementer", "reviewer"] {
        if let Some(a) = agent.assemblies.get(role) {
            save(&format!("r39-size-{role}-selection.txt"), &lines(&a.selection));
        }
    }
    save("r39-size.md", &report);
    eprintln!("{report}");
}

// piton: InstructionLibrary.intent
/// The relative importance of the statements of a request.
#[test]
fn intent_keeps_relative_importance() {
    use crate::guidance::intent::read;
    let library = crate::guidance::Library::bundled().unwrap();
    let kinds = |text: &str| read(&library, text, "the request").into_iter().map(|o| (o.kind, o.text)).collect::<Vec<_>>();
    let one = kinds("Build a simple todo application. The functionality is deliberately minimal. The primary challenge is visual fidelity. Reproduce realistic optical materials, refraction and motion.");
    assert_eq!(one.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [Kind::Limited, Kind::Limited, Kind::Primary, Kind::Supporting], "{one:?}");
    let two = kinds("Improve visual fidelity while preserving current performance.");
    assert_eq!(two.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [Kind::Supporting, Kind::Preserved], "{two:?}");
    let three = kinds("Keep the scope small and avoid extensive test infrastructure. Keep the glass rendering as it is.");
    assert_eq!(three.iter().map(|(k, _)| *k).collect::<Vec<_>>(), [Kind::Excluded, Kind::Preserved], "{three:?}");
    // Without a mark, no statement is primary.
    assert!(kinds("Add a settings dialog. Store the window size.").iter().all(|(k, _)| *k == Kind::Supporting));
}
