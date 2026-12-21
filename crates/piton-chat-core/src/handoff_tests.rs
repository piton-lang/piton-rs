//! Fixtures of the role guidance, the handoffs and the rendered budgets.
//! They run offline with scripted responses. A scripted response shows
//! what the harness builds, keeps and refuses; it never shows what a real
//! model would write or detect.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::{json, Value};

use crate::agent::Agent;
use crate::config::{Config, ProjectFile, UserFile};
use crate::guidance::{Role, Signals};
use crate::knowledge_tests::{delivered, empty_project, role_of, rust_project};
use crate::permissions::{Answer, Mode};
use crate::provider::mock::{Mock, Step};
use crate::provider::{Block, Request};
use crate::tests::{dump_requests, request_text, run, spec_project};

/// The task of the scope-faithful fixture, as the user gave it. It is
/// fixture data: no test builds this application.
pub const FAITHFUL_TASK: &str = "Build a simple, polished desktop todo application in Rust, eframe and egui. Support creating, editing, completing and deleting tasks with active and completed filters. Keep everything in memory. Prioritize visual fidelity to Apple's Liquid Glass. Create a reusable material with actual backdrop blur, optical refraction, edge distortion, specular highlights, adaptive tint and depth, against a visually rich background. Include spring motion, hover, press and focus feedback, and light and dark appearances. Use wgpu shaders and egui callbacks where necessary. Study the design references, run the application, inspect rendered output and refine it. Keep the scope small and avoid extensive test infrastructure.";

/// A faithful handoff of that task: what the user asked for, with the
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

/// A spec-first agent whose library has a guidance budget.
pub(crate) fn agent_with_budget(root: &Path, steps: Vec<Step>, budget: Option<usize>) -> (Agent, Arc<Mock>) {
    let mut config = Config::merge(UserFile::default(), ProjectFile::default(), "user".into(), None);
    config.mode = Mode::Full;
    config.harness.guidance.selection = Some("deterministic".into());
    config.harness.brief = false;
    config.harness.strategies = false;
    config.harness.spec_first = true;
    config.harness.guidance.budget = budget;
    let ctx = Arc::new(crate::setup::tool_context(&root.to_path_buf(), &config));
    let mock = Arc::new(Mock::new(steps));
    let mut agent = Agent::new(mock.clone(), "opus", config, ctx).unwrap();
    agent.approval.interactive = false;
    (agent, mock)
}

pub(crate) fn write_spec(text: &str) -> Value {
    json!({"changes": [{"op": "write", "path": "spec/app.pi", "content": text}]})
}

fn write_code(path: &str, text: &str) -> Value {
    json!({"changes": [{"op": "write", "path": path, "content": text}]})
}

/// The first user message of a request, as text.
pub(crate) fn first_message(request: &Request) -> String {
    request.messages.first().map(|m| m.text()).unwrap_or_default()
}

/// The text of each tool result of a request.
fn tool_results(request: &Request) -> Vec<String> {
    let mut out = Vec::new();
    for message in &request.messages {
        for block in &message.content {
            if let Block::ToolResult { content, .. } = block {
                out.push(content.clone());
            }
        }
    }
    out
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
/// The faithful and the overextended handoff get different implementation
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
/// One subject, three roles: what the feature must do, how to approach
/// it, and what exposes a plausible fake. The passages are the real
/// rendered text.
#[test]
fn each_role_reads_its_own_part() {
    let library = crate::guidance::catalogue().unwrap();
    let get = |name: &str| library.iter().find(|e| e.name == name).unwrap();
    let material = get("BackdropMaterial");
    let evidence = get("MaterialEvidence");
    let author = material.text_for(Role::Author);
    let implementer = material.text_for(Role::Implementer);
    let reviewer = material.text_for(Role::Reviewer);
    save("r38-role-passages.md", &format!("# Author\n\n{author}\n\n# Implementer\n\n{implementer}\n\n# Reviewer\n\n{reviewer}\n\n# Reviewer: MaterialEvidence\n\n{}\n", evidence.text_for(Role::Reviewer)));
    assert!(author.contains("by what a person sees") && author.contains("reference it"), "{author}");
    assert!(!author.contains("reduced resolution") && !author.contains("Ask which stage"), "{author}");
    assert!(implementer.contains("reduced resolution") && !implementer.contains("by what a person sees") && !implementer.contains("Ask which stage"), "{implementer}");
    assert!(reviewer.contains("Ask which stage") && !reviewer.contains("reduced resolution") && !reviewer.contains("by what a person sees"), "{reviewer}");
    // The common chain reaches each role.
    for text in [author, implementer, reviewer] {
        assert!(text.contains("never passes through the blur"), "{text}");
    }
    assert!(!evidence.for_role(Role::Author));
    assert!(evidence.text_for(Role::Reviewer).contains("Blur alone never bends a line"));
}

// piton: IndependentReview.context
/// The faithful fixture through the whole offline workflow with a guidance
/// budget of 1,800 tokens. The reviewer gets a task rendered at the start
/// of its round, a run schema without background processes, and only the
/// supported finding goes back to the implementer.
#[tokio::test]
async fn faithful_workflow_with_a_small_budget() {
    let root = rust_project("r38-faithful");
    let regression = json!({"category": "regression", "significance": "high", "declaration": "GlassMaterial.backdrop", "location": "src/glass.rs:3", "condition": "the backdrop moves behind a task row", "explanation": "The material samples a snapshot of the backdrop that is taken once, so the surface does not show the live content behind it.", "evidence": "src/glass.rs:3 samples BACKDROP_SNAPSHOT, which src/glass.rs:2 fills once.", "correction": "Sample the backdrop texture of the current frame."});
    let preference = json!({"category": "improvement", "significance": "low", "explanation": "A larger blur radius would look closer to my taste."});
    let unsupported = json!({"category": "defect", "significance": "medium", "explanation": "The springs probably feel wrong."});
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", write_spec(FAITHFUL_SPEC)),
        Mock::tool("a3", "begin_implementation", json!({})),
        // The implementer adds the landmark after the handoff.
        Mock::tool("i1", "edit", write_code("src/glass.rs", "// piton: GlassMaterial\nstatic BACKDROP_SNAPSHOT: &[u8] = &[];\npub fn sample() -> &'static [u8] { BACKDROP_SNAPSHOT }\n")),
        Mock::tool("i2", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/glass.rs"})),
        Mock::done("Done."),
        // The reviewer, round 1.
        Mock::tool("r1", "run", json!({"command": "cargo run", "background": true})),
        Mock::tool("r2", "submit_review", json!({"summary": "The material does not show the live backdrop.", "findings": [regression, preference, unsupported]})),
        // The implementer corrects the regression.
        Mock::tool("i3", "edit", write_code("src/glass.rs", "// piton: GlassMaterial\npub fn sample(frame: &[u8]) -> &[u8] { frame }\n")),
        Mock::tool("i4", "run", json!({"command": "sh /tmp/piton-check-runner.sh test -f src/glass.rs"})),
        Mock::text("Fixed."),
        // The reviewer, round 2.
        Mock::tool("r3", "submit_review", json!({"summary": "The material samples the current frame.", "findings": []})),
        Mock::text("Reported."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = agent_with_budget(&root, steps, Some(1800));
    let _ = run(&mut agent, FAITHFUL_TASK, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("r38-faithful", &agent, &requests);

    // The implementer: the guidance as rendered fits the budget, with the
    // same estimate at selection and at assembly.
    let implementer = requests.iter().find(|r| role_of(r) == "implementer").expect("an implementer request");
    let d = delivered(implementer);
    let assembly = agent.assemblies.get("implementer").expect("the implementer assembly");
    let selection = &assembly.selection;
    let rendered = agent.ctx.library().selected_text(selection);
    let summary = format!(
        "budget {} · selection estimate {} · rendered estimate {} · rendered bytes {} · overflow {} · delivered part estimate {}\nentries: {:?}\ndisciplines: {:?}\ndropped: {:?}\n",
        selection.budget,
        selection.tokens,
        crate::usage::estimate_tokens(&rendered),
        rendered.len(),
        selection.overflow,
        d.tokens,
        d.entries,
        d.disciplines,
        selection.dropped.iter().map(|(n, _)| n).collect::<Vec<_>>()
    );
    save("r38-faithful-budget.txt", &summary);
    eprintln!("{summary}");
    assert_eq!(selection.budget, 1800);
    assert_eq!(selection.tokens, crate::usage::estimate_tokens(&rendered), "one estimate at selection and at assembly");
    assert_eq!(selection.bytes, rendered.len());
    assert!(selection.tokens <= 1800 || selection.overflow > 0, "{summary}");
    assert!(implementer.system.contains(&rendered), "the request holds the rendered guidance");

    // The reviewer.
    let reviewer = requests.iter().find(|r| role_of(r) == "reviewer").expect("a reviewer request");
    let task = first_message(reviewer);
    save("r38-faithful-review-task.md", &task);
    assert!(task.starts_with("# Review task"), "{task}");
    assert!(!task.contains("Implement the specification changes"), "{task}");
    assert!(task.contains("src/glass.rs:1:") && !task.contains("No code landmarks"), "current landmarks: {task}");
    assert!(task.contains("is unknown"), "{task}");
    assert!(task.contains("test -f src/glass.rs"), "{task}");
    let run_tool = reviewer.tools.iter().find(|t| t.name == "run").expect("run");
    assert!(run_tool.schema["properties"].get("background").is_none(), "{}", run_tool.schema);
    assert!(!run_tool.description.contains("process"), "{}", run_tool.description);
    assert!(!reviewer.tools.iter().any(|t| t.name == "process"));
    // The background run was refused.
    let later = requests.iter().filter(|r| role_of(r) == "reviewer").nth(1).expect("a second reviewer request");
    assert!(tool_results(later).iter().any(|t| t.contains("a background process needs the process tool")), "{:?}", tool_results(later));

    // Only the supported regression goes back to the implementer.
    let correction = requests.iter().filter(|r| role_of(r) == "implementer").find(|r| request_text(r).contains("BACKDROP_SNAPSHOT")).expect("a correction request");
    let text = request_text(correction);
    assert!(text.contains("live content behind it"), "the regression reaches the implementer");
    assert!(!text.contains("closer to my taste") && !text.contains("springs probably feel wrong"), "the preference and the unsupported claim do not");
}

// piton: IndependentReview.findings
/// The negative fixture: a stub renderer, an unrelated successful command
/// and an empty scripted review. The report stays explicit about what no
/// check observed. A scripted reviewer cannot show that a real reviewer
/// detects the stub.
#[tokio::test]
async fn stub_renderer_stays_unverified() {
    let root = rust_project("r38-stub");
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", write_spec(FAITHFUL_SPEC)),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write_code("src/glass.rs", "// piton: GlassMaterial\npub fn render() {}\n")),
        Mock::tool("i2", "run", json!({"command": "echo ok"})),
        Mock::done("Done. The glass material is complete and looks exactly like Liquid Glass."),
        Mock::tool("r1", "submit_review", json!({"summary": "Looks fine.", "findings": []})),
        Mock::text("Reported."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = agent_with_budget(&root, steps, None);
    let _ = run(&mut agent, FAITHFUL_TASK, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("r38-stub", &agent, &requests);
    let reviewer = requests.iter().find(|r| role_of(r) == "reviewer").expect("a reviewer request");
    let task = first_message(reviewer);
    assert!(task.contains("No check ran."), "`echo ok` is not a check: {task}");
    let author = requests.iter().rev().find(|r| role_of(r) == "author").unwrap();
    let report = request_text(author);
    let start = report.find("Implementation report of the harness").expect("the report");
    let report = &report[start..(start + 2400).min(report.len())];
    save("r38-stub-report.txt", report);
    assert!(report.contains("Checks that the harness saw: none ran"), "{report}");
    assert!(report.contains("its claims, not facts"), "{report}");
    assert!(!report.contains("Status: completed") && !report.contains("Status: Completed"), "{report}");
}

/// An empty project for the selection of the faithful task.
#[allow(dead_code)]
fn faithful_project() -> PathBuf {
    empty_project("r38-empty")
}
