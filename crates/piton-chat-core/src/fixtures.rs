//! Fixtures that several tests share, and the parts of the guidance that
//! each role reads. They run offline.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::json;

use crate::agent::Agent;
use crate::config::{Config, ProjectFile, UserFile};
use crate::guidance::{Role, Signals};
use crate::permissions::Mode;
use crate::provider::mock::{Mock, Step};
use crate::tests::spec_project;

/// The task of the scope-faithful fixture, as the user gave it. It is
/// fixture data: no test builds this application.
pub const FAITHFUL_TASK: &str = "Build a simple, polished desktop todo application in Rust, eframe and egui. Support creating, editing, completing and deleting tasks with active and completed filters. Keep everything in memory. Prioritize visual fidelity to Apple's Liquid Glass. Create a reusable material with actual backdrop blur, optical refraction, edge distortion, specular highlights, adaptive tint and depth, against a visually rich background. Include spring motion, hover, press and focus feedback, and light and dark appearances. Use wgpu shaders and egui callbacks where necessary. Study the design references, run the application, inspect rendered output and refine it. Keep the scope small and avoid extensive test infrastructure.";

/// A faithful specification of that task: what the user asked for, with the
/// shared material as one declaration that its consumers reference. No
/// undo, drag sorting, completed group, menus or implementation path.
pub const FAITHFUL_SPEC: &str = "\
export anchor GlassTodo:
    description: A small desktop todo application in Rust with eframe and egui. Tasks live in memory only.
    objective: Visual fidelity to Apple's Liquid Glass is the defining quality, through a reusable material with real backdrop blur, optical refraction and edge distortion.
    scope: The features stay small; create, edit, complete and delete tasks with active and completed filters.
    excludes: Extensive test infrastructure.
    screen: The task input, the filter bar and the task list, on the backdrop.
    appearances: A light and a dark appearance.
    verification: The implementer runs the application, inspects rendered frames over the moving backdrop and refines the material. The work adds no extensive test infrastructure.

export anchor Task:
    description: One task, with its text and whether it is complete.
    actions: Create a task, edit its text, complete it or make it active again, and delete it.

export anchor Filter:
    description: The list shows all tasks, the active tasks or the completed tasks.

export anchor GlassMaterial:
    description: The reusable Liquid Glass material of each glass surface. Visual fidelity to Apple's Liquid Glass comes first.
    backdrop: The surface shows the live content behind it in the current frame, never a captured image.
    blur: Fine detail behind the surface loses contrast, and wide shapes stay readable.
    refraction: Straight lines behind the surface bend across it, as a thick glass slab bends them.
    edges: The distortion is strongest along the edges, which read as a rounded rim.
    highlights: Specular highlights follow the shape of the surface and brighten on hover and press.
    tint: The tint adapts to the backdrop, so that text on the surface keeps its contrast in both appearances.
    depth: Each surface casts a soft shadow on the backdrop.
    motion: Hover, press and keyboard focus change the material with spring motion.
    technique: wgpu shaders through egui callbacks where egui cannot draw the material.

export anchor Backdrop:
    description: A visually rich, slowly moving background behind all glass surfaces, with enough contrast and detail to show blur and refraction.

export anchor TaskInput:
    description: A text field that creates a task on Enter.
    material: @{GlassMaterial}

export anchor FilterBar:
    description: Chooses the filter of the list.
    filter: @{Filter}
    material: @{GlassMaterial}

export anchor TaskRow:
    description: One task of the list, with its text, its completion and its delete control. Hover, press and keyboard focus are visible.
    task: @{Task}
    material: @{GlassMaterial}
";

/// The overextended fixture: requirements that the user did not ask for,
/// and fewer of those that the user did ask for. The test names the
/// guidance that each difference changes.
pub const OVEREXTENDED_SPEC: &str = "\
export anchor GlassTodo:
    description: A desktop todo application in Rust with eframe and egui, in a Liquid Glass style.
    list: Tasks can be added, edited in place, completed, reordered by drag and drop and by keyboard, and deleted with undo and redo.
    groups: Completed tasks collapse into a separate completed group at the end of the list.
    menus: Each row has a context menu with duplicate, move to top and delete.
    material: Panels refract the content behind them with a backdrop blur, rendered by a reusable wgpu component.
";

/// An agent of conventional coding whose library has a guidance budget.
pub(crate) fn agent_with_budget(root: &Path, steps: Vec<Step>, budget: Option<usize>) -> (Agent, Arc<Mock>) {
    let mut config = Config::merge(UserFile::default(), ProjectFile::default(), "user".into(), None);
    config.mode = Mode::Full;
    config.harness.guidance.selection = Some("deterministic".into());
    config.harness.brief = false;
    config.harness.spec_first = false;
    config.harness.guidance.budget = budget;
    let ctx = Arc::new(crate::setup::tool_context(&root.to_path_buf(), &config));
    let mock = Arc::new(Mock::new(steps));
    let mut agent = Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    agent.approval.interactive = false;
    (agent, mock)
}

fn git(root: &Path, args: &[&str]) {
    let status = std::process::Command::new("git").args(["-c", "user.name=fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false"]).args(args).current_dir(root).output().unwrap();
    assert!(status.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&status.stderr));
}

// piton: InstructionLibrary.levels
/// The consumers of the shared material are discoverable with the real
/// queries after a change of the material alone, and a declaration that
/// does not use it is not.
#[test]
fn material_change_reaches_its_consumers() {
    let root = spec_project("r38-material");
    std::fs::write(root.join("spec/index.pi"), FAITHFUL_SPEC).unwrap();
    git(&root, &["init", "-q"]);
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-q", "-m", "fixture"]);
    let changed = FAITHFUL_SPEC.replace("as a thick glass slab bends them.", "as a thin glass lens bends them, more at the centre.");
    std::fs::write(root.join("spec/index.pi"), &changed).unwrap();
    let tools = piton_dev::tools::Tools::new(&root);
    let diff = tools.call("piton_diff", &json!({"from": "HEAD", "to": "working"})).unwrap();
    let relations = tools.call("piton_relations", &json!({"target": "GlassMaterial", "direction": "dependents"})).unwrap();
    save("r38-material-diff.txt", &format!("{diff}\n\n---\n\n{relations}"));
    assert!(diff.contains("GlassMaterial"), "{diff}");
    for consumer in ["TaskInput", "FilterBar", "TaskRow"] {
        assert!(relations.contains(consumer), "{consumer}: {relations}");
    }
    assert!(!relations.contains("Task:") && !relations.contains("#Task ") && !relations.lines().any(|l| l.trim_end().ends_with("#Task")), "Task does not use the material: {relations}");
    let task = tools.call("piton_relations", &json!({"target": "Task", "direction": "dependents"})).unwrap();
    assert!(!task.contains("GlassMaterial"), "{task}");
}

/// Writes a capture below `PITON_DEMO_DIR`, when it is set.
pub(crate) fn save(name: &str, text: &str) {
    if let Some(dir) = std::env::var_os("PITON_DEMO_DIR") {
        let _ = std::fs::write(PathBuf::from(dir).join(name), text);
    }
}

// piton: InstructionLibrary.selection
/// The faithful and the overextended specification get different implementation
/// guidance, and the difference comes from the requirements that the user
/// did not ask for.
#[test]
fn overextended_requirements_change_the_guidance() {
    let mut library = crate::guidance::Library::bundled().unwrap();
    library.entries.extend(crate::guidance::catalogue().unwrap().iter().cloned());
    let names = |text: &str| -> Vec<String> {
        let mut signals = Signals::task(Role::Implementer, text, &library);
        signals.dependencies.extend(["eframe".to_string(), "egui".to_string(), "wgpu".to_string()]);
        let selection = library.select(&signals);
        selection.selected.iter().map(|s| s.name.clone()).chain(selection.catalogue.iter().cloned()).collect()
    };
    let faithful = names(FAITHFUL_SPEC);
    let over = names(OVEREXTENDED_SPEC);
    let only_over: Vec<&String> = over.iter().filter(|n| !faithful.contains(n)).collect();
    let only_faithful: Vec<&String> = faithful.iter().filter(|n| !over.contains(n)).collect();
    save("r38-overextended.txt", &format!("faithful: {faithful:?}\noverextended: {over:?}\nonly overextended: {only_over:?}\nonly faithful: {only_faithful:?}\n"));
    eprintln!("only overextended: {only_over:?}\nonly faithful: {only_faithful:?}");
    // Keyboard reordering, editing in place and undo and redo bring input
    // and feature paths. The spring motion and the adaptive tint, which
    // only the faithful contract keeps, bring motion and contrast.
    assert!(only_over.iter().any(|n| *n == "TextInputAndShortcuts") && only_over.iter().any(|n| *n == "EveryPathOfAFeature"), "{only_over:?}");
    assert!(only_faithful.iter().any(|n| *n == "MotionEvidence") && only_faithful.iter().any(|n| *n == "ContrastInContext"), "{only_faithful:?}");
    // The material of the faithful contract reaches its chain.
    assert!(faithful.iter().any(|n| n == "BackdropMaterial"), "{faithful:?}");
}

// piton: InstructionLibrary.levels
/// One subject, two roles: what the feature must do, and how to approach
/// it. The passages are the real rendered text.
#[test]
fn each_role_reads_its_own_part() {
    let library = crate::guidance::catalogue().unwrap();
    let get = |name: &str| library.iter().find(|e| e.name == name).unwrap();
    let material = get("BackdropMaterial");
    let evidence = get("MaterialEvidence");
    let author = material.text_for(Role::Author);
    let implementer = material.text_for(Role::Implementer);
    assert!(author.contains("by what a person sees") && author.contains("reference it"), "{author}");
    assert!(!author.contains("reduced resolution"), "{author}");
    assert!(implementer.contains("reduced resolution") && !implementer.contains("by what a person sees"), "{implementer}");
    // The common chain reaches each role.
    for text in [author, implementer] {
        assert!(text.contains("never passes through the blur"), "{text}");
    }
    assert!(!evidence.for_role(Role::Author));
}

/// The names of the declarations that the saved state gives as outstanding.
pub(crate) fn outstanding(root: &Path) -> Vec<String> {
    let ledger = crate::ledger::Ledger::load(root).unwrap().unwrap();
    ledger.obligations(&piton_dev::tools::Tools::new(root).snapshot()).iter().map(|o| crate::ledger::short(&o.key).to_string()).collect()
}
