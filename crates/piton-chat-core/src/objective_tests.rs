//! Objective-driven selection through the real request path. The model is
//! scripted: these tests show what the harness sends, never what a real
//! model would do with it.

use std::path::{Path, PathBuf};

use crate::guidance::{intent::Kind, Form, Priority, Role, Selection, Signals};
use crate::fixtures::{agent_with_budget, save, FAITHFUL_SPEC, FAITHFUL_TASK};
use crate::knowledge_tests::rust_project;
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

/// One request to the agent of conventional coding, which answers once.
/// Returns the request and the selection.
async fn operation(name: &str, root: &Path, request: &str, budget: Option<usize>) -> (Vec<Request>, Selection) {
    let (mut agent, mock) = agent_with_budget(root, vec![Mock::text("Done.")], budget);
    let _ = run(&mut agent, request, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests(name, &agent, &requests);
    let selection = agent.inspector.lock().unwrap().selections.get("implementer").cloned().unwrap_or_default();
    save(&format!("{name}.txt"), &lines(&selection));
    (requests, selection)
}

// piton: InstructionLibrary.selection
/// A: the Liquid Glass application under three budgets. At 1,800 tokens the
/// agent still gets the defining rendering challenge and its integration.
#[tokio::test]
async fn a_liquid_glass_under_three_budgets() {
    for (label, budget) in [("1800", Some(1800)), ("production", Some(12000)), ("auto", None)] {
        let name = format!("r39-a-{label}");
        let root = rust_project(&name);
        let (_, selection) = operation(&name, &root, FAITHFUL_TASK, budget).await;
        let all = names(&selection);
        eprintln!("A {label}:\n{}", lines(&selection));
        assert!(selection.objectives.iter().any(|o| o.kind == Kind::Primary), "{:?}", selection.objectives);
        assert!(selection.objectives.iter().any(|o| o.kind == Kind::Excluded), "{:?}", selection.objectives);
        for wanted in ["BackdropMaterial", "EguiWgpuRendering"] {
            assert!(all.iter().any(|n| n == wanted), "{label}: {wanted} is missing: {all:?}");
            assert_eq!(priority_of(&selection, wanted), Some(Priority::Objective), "{label}: {wanted}");
        }
        // General practices make room before the defining knowledge.
        if budget == Some(1800) {
            for general in ["WindowConventions", "KeyboardFocus", "StableRowIdentity"] {
                assert!(!all.iter().any(|n| n == general), "{label}: {general} displaced the objective: {all:?}");
            }
            assert!(selection.tokens <= 1800, "{}", selection.tokens);
        }
    }
}

// piton: InstructionLibrary.intent
/// B: the same application, a repair of keyboard focus. Focus
/// knowledge leads; rendering stays context.
#[tokio::test]
async fn b_same_application_keyboard_repair() {
    let root = existing_application("r39-b");
    let request = "Focus jumps to the top of the window when I delete a task while a filter is active. It should move to the next visible task. Keep the glass rendering as it is.";
    let (_, selection) = operation("r39-b", &root, request, Some(1800)).await;
    eprintln!("B:\n{}", lines(&selection));
    let all = names(&selection);
    assert!(all.iter().any(|n| n == "KeyboardFocus" || n == "FocusAfterRemoval"), "{all:?}");
    assert!(["KeyboardFocus", "FocusAfterRemoval"].contains(&all[0].as_str()), "{all:?}");
    assert!(!selection.selected.iter().any(|s| s.name == "BackdropMaterial" && s.form == Form::Full), "{all:?}");
}

/// C: the same application, slow compilation.
#[tokio::test]
async fn c_same_application_build_speed() {
    let root = existing_application("r39-c");
    let request = "Investigate why Rust compilation is slow and why small edits cause large incremental rebuilds.";
    let (_, selection) = operation("r39-c", &root, request, Some(1800)).await;
    eprintln!("C:\n{}", lines(&selection));
    let all = names(&selection);
    assert!(all.iter().any(|n| n == "RustBuild" || n == "RebuildCauses"), "{all:?}");
    assert!(!all.iter().any(|n| n == "BackdropMaterial"), "{all:?}");
    assert!(["RustBuild", "RebuildCauses", "BuildPerformance", "TargetDirectory", "CargoInvestigation", "CargoTimings"].contains(&all[0].as_str()), "{all:?}");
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
    let root = existing_application("r39-f1");
    let (_, a) = operation("r39-f1", &root, one, Some(1800)).await;
    let root = existing_application("r39-f2");
    let (_, b) = operation("r39-f2", &root, two, Some(1800)).await;
    eprintln!("F1:\n{}\nF2:\n{}", lines(&a), lines(&b));
    let (a, b) = (names(&a), names(&b));
    assert_ne!(a, b);
    assert!(["Graphics", "BackdropMaterial", "GraphicsVerification", "MaterialEvidence"].contains(&a[0].as_str()), "{a:?}");
    assert!(b[0].contains("Performance"), "{b:?}");
}

// piton: InstructionLibrary.intent
/// G: the objectives keep behaviour to preserve and exclusions, and an
/// excluded feature selects no guidance.
#[tokio::test]
async fn g_explicit_constraints() {
    let root = existing_application("r39-g");
    let request = "Tasks must keep their order of creation. Do not add undo or drag sorting. Keep the current appearance of the task rows, and focus only on the order.";
    let (_, selection) = operation("r39-g", &root, request, None).await;
    eprintln!("G:\n{}", lines(&selection));
    assert!(selection.objectives.iter().any(|o| o.kind == Kind::Excluded && o.text.to_lowercase().contains("undo")), "{:?}", selection.objectives);
    assert!(selection.objectives.iter().any(|o| o.kind == Kind::Preserved), "{:?}", selection.objectives);
    for s in &selection.selected {
        assert!(!s.reason.contains("undo") && !s.reason.contains("drag"), "{} came from an excluded feature: {}", s.name, s.reason);
    }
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
