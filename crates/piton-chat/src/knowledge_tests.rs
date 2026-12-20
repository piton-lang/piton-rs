//! Knowledge selection cases: realistic requests against the real library,
//! the real selector and the real request serializer. No network, no model.
//! With `PITON_DEMO_DIR` set, the serialized requests of each case go there.

use std::path::PathBuf;

use serde_json::json;

use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::tests::{dump_requests, install_guidance, run, spec_agent, spec_project};

/// The packages that the cases install, as a user who builds desktop and
/// terminal applications in Rust would.
pub(crate) const PACKAGES: &[&str] = &["rust", "egui", "desktop", "interface", "engineering", "graphics", "terminal", "piton"];

/// The specification of an existing application, for the cases that start
/// from one.
pub(crate) const VECTOR_SPEC: &str = "export anchor VectorEditor:\n    description: A desktop vector drawing application in Rust with egui and eframe. The user draws paths of cubic Bezier segments on a canvas, selects and moves anchor points and handles, and edits the document with undo and redo.\n    Canvas: The canvas pans and zooms smoothly; dragging a handle redraws at the frame rate of the display.\n    Tools: A toolbar holds the select, pen and shape tools. Each tool has a keyboard shortcut.\n    Document: The document is a list of layers of paths. Each edit is an undoable command.\n    Appearance: A calm, professional interface with a clear hierarchy and native desktop conventions.\n";

pub(crate) fn rust_project(name: &str) -> PathBuf {
    let root = spec_project(name);
    std::fs::write(root.join("Cargo.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\n[dependencies]\neframe = \"0.31\"\negui = \"0.31\"\n").unwrap();
    root
}

/// The empty directory of a new project: a configuration and nothing more.
pub(crate) fn empty_project(name: &str) -> PathBuf {
    let root = spec_project(name);
    for file in ["src/lib.rs", "src/other.rs"] {
        let _ = std::fs::remove_file(root.join(file));
    }
    root
}

pub(crate) async fn author_request(name: &str, root: &PathBuf, text: &str, mut steps: Vec<Step>) -> Vec<crate::provider::Request> {
    steps.push(Mock::text("Noted."));
    let (mut agent, mock) = spec_agent(root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let _ = run(&mut agent, text, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests(name, &agent, &requests);
    requests
}

pub(crate) struct Case {
    pub name: &'static str,
    pub text: &'static str,
    pub root: PathBuf,
    pub steps: Vec<Step>,
}

pub(crate) fn cases(prefix: &str) -> Vec<Case> {
    let mut out = Vec::new();
    // A: a new application in an empty project; the packages are installed.
    let root = empty_project(&format!("{prefix}case-a"));
    install_guidance(&root, PACKAGES);
    out.push(Case {
        name: "case-a",
        text: "Build a polished desktop vector drawing application in Rust using egui and eframe.",
        steps: vec![
            Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "spec/app.pi", "content": VECTOR_SPEC}]})),
            Mock::tool("a2", "begin_implementation", json!({})),
            Mock::text("I start with the document model."),
        ],
        root,
    });
    // B: a visual redesign of an existing application.
    let root = rust_project(&format!("{prefix}case-b"));
    install_guidance(&root, PACKAGES);
    std::fs::write(root.join("spec/app.pi"), VECTOR_SPEC).unwrap();
    out.push(Case { name: "case-b", text: "The interface is cluttered and visually chaotic. Simplify it, improve its hierarchy and make it feel like a professional desktop application.", steps: vec![], root });
    // C: build performance.
    let root = rust_project(&format!("{prefix}case-c"));
    install_guidance(&root, PACKAGES);
    out.push(Case { name: "case-c", text: "Compilation takes far too long and the target directory keeps getting enormous.", steps: vec![], root });
    // D: an interaction defect.
    let root = rust_project(&format!("{prefix}case-d"));
    install_guidance(&root, PACKAGES);
    out.push(Case { name: "case-d", text: "When I sort the list while editing a task, focus jumps to a different row and sometimes I edit the wrong task.", steps: vec![], root });
    // E: a combined component.
    let root = rust_project(&format!("{prefix}case-e"));
    install_guidance(&root, PACKAGES);
    out.push(Case { name: "case-e", text: "Implement a reusable animated color picker in Rust and egui. It should look beautiful, support keyboard navigation and remain responsive.", steps: vec![], root });
    // F: a trivial change.
    let root = rust_project(&format!("{prefix}case-f"));
    install_guidance(&root, PACKAGES);
    out.push(Case { name: "case-f", text: "Change the label from Save to Save document.", steps: vec![], root });
    // G: an existing specification; the user says only "Build it."
    let root = empty_project(&format!("{prefix}case-g"));
    install_guidance(&root, PACKAGES);
    std::fs::write(root.join("spec/app.pi"), VECTOR_SPEC).unwrap();
    out.push(Case { name: "case-g", text: "Build it.", steps: vec![Mock::tool("g1", "begin_implementation", json!({"outstanding": ["all"]})), Mock::text("Starting.")], root });
    // I: the packages exist in the collection, but none is installed.
    let root = empty_project(&format!("{prefix}case-i"));
    out.push(Case { name: "case-i", text: "Build a terminal dashboard in Rust with ratatui that shows the CPU load.", steps: vec![], root });
    out
}

/// What a serialized request delivers of the guidance: the entries by
/// their headings, how many are concise, the index of disciplines, and the
/// estimated tokens of the guidance text. It reads the request body that
/// the provider gets, never the selection.
pub(crate) struct Delivery {
    pub entries: Vec<String>,
    pub concise: usize,
    pub disciplines: Vec<String>,
    pub tokens: u64,
    pub unavailable: Vec<String>,
    pub body: String,
}

pub(crate) fn delivered(request: &crate::provider::Request) -> Delivery {
    let body = crate::provider::serialize("anthropic", request);
    let body_text = body.to_string();
    let mut parts: Vec<String> = Vec::new();
    // The guidance part of the system prompt.
    if let Some(start) = request.system.find("# Guidance for this work") {
        let rest = &request.system[start..];
        let end = rest[1..].find("\n# ").map(|e| e + 1).unwrap_or(rest.len());
        parts.push(rest[..end].to_string());
    }
    // The guidance blocks of the harness in the messages.
    for message in &request.messages {
        for block in &message.content {
            if let crate::provider::Block::Text { text } = block {
                if text.starts_with(crate::inspect::TASK_GUIDANCE) || text.starts_with(crate::inspect::ACTIVITY_GUIDANCE) {
                    parts.push(text.clone());
                }
            }
        }
    }
    let mut out = Delivery { entries: Vec::new(), concise: 0, disciplines: Vec::new(), tokens: 0, unavailable: Vec::new(), body: body_text };
    for part in &parts {
        // Each part must be in the serialized body, as the provider gets it.
        let escaped = serde_json::to_string(part).unwrap();
        assert!(out.body.contains(escaped.trim_matches('"')), "a guidance part is not in the serialized request");
        out.tokens += crate::usage::estimate_tokens(part);
        out.concise += part.matches("(Concise form.").count();
        let mut index = false;
        for line in part.lines() {
            if line.starts_with("Knowledge for this work, by discipline:") {
                index = true;
                continue;
            }
            if index {
                match line.strip_prefix("- ") {
                    Some(item) if !item.contains("guidance_query") => out.disciplines.push(item.split(':').next().unwrap_or("").to_string()),
                    _ => index = false,
                }
            }
            if let Some(name) = line.strip_prefix("## ") {
                if name != "More guidance" {
                    out.entries.push(name.to_string());
                }
            }
            if let Some(rest) = line.strip_prefix("Not installed: the package ") {
                out.unavailable.push(rest.split(' ').next().unwrap_or("").to_string());
            }
        }
    }
    out
}

pub(crate) fn role_of(request: &crate::provider::Request) -> &'static str {
    if request.system.contains("Your role: the implementer") {
        "implementer"
    } else if request.system.contains("Your role: the independent reviewer") {
        "reviewer"
    } else {
        "author"
    }
}

/// Captures the requests of each case. Run it with `PITON_DEMO_DIR` set
/// to keep them; it prints the guidance that each role got.
#[tokio::test]
async fn knowledge_cases_capture() {
    for case in cases("capture-") {
        let requests = author_request(case.name, &case.root, case.text, case.steps).await;
        let mut seen = std::collections::BTreeSet::new();
        for request in &requests {
            let role = role_of(request);
            if !seen.insert(role) {
                continue;
            }
            let d = delivered(request);
            eprintln!("{} {role}: ~{} tokens of guidance, {} entries ({} concise); disciplines: {}; unavailable: {:?}\n    {}", case.name, d.tokens, d.entries.len(), d.concise, d.disciplines.join(", "), d.unavailable, d.entries.join(" | "));
        }
    }
}


pub(crate) fn has(d: &Delivery, names: &[&str]) -> Vec<String> {
    names.iter().filter(|n| !d.entries.contains(&crate::guidance::title(n))).map(|n| n.to_string()).collect()
}

pub(crate) fn lacks(d: &Delivery, names: &[&str]) -> Vec<String> {
    names.iter().filter(|n| d.entries.contains(&crate::guidance::title(n))).map(|n| n.to_string()).collect()
}

// piton: InstructionLibrary.disciplines
/// Each realistic request delivers the knowledge of each discipline that it
/// concerns, in the request that the provider gets. The cases are data of
/// the test; the selector knows none of them.
#[tokio::test]
async fn realistic_requests_receive_each_discipline() {
    let mut by_case: std::collections::BTreeMap<(String, String), Delivery> = Default::default();
    for case in cases("cover-") {
        let requests = author_request(case.name, &case.root, case.text, case.steps).await;
        for request in &requests {
            let key = (case.name.to_string(), role_of(request).to_string());
            by_case.entry(key).or_insert_with(|| delivered(request));
        }
    }
    let get = |case: &str, role: &str| by_case.get(&(case.to_string(), role.to_string())).unwrap_or_else(|| panic!("no {role} request in {case}"));
    // A: a new application in an empty project. The author gets the
    // knowledge before it writes the specification; Cargo.toml does not
    // exist yet.
    let a = get("case-a", "author");
    assert!(has(a, &["Egui", "DesktopUi", "VisualHierarchy", "Graphics", "DrawingApplication", "AuthoritativeState", "CommandsAndMenus"]).is_empty(), "{:?}", a.entries);
    let ai = get("case-a", "implementer");
    assert!(has(ai, &["Rust", "RustErrors", "Egui", "EguiIds", "EguiFrameCost", "DesktopUi", "VisualHierarchy", "KeyboardFocus", "ImplementationArchitecture", "AuthoritativeState", "Graphics", "GraphicsVerification", "RuntimePerformance", "InterfaceVerification"]).is_empty(), "{:?}", ai.entries);
    assert!(ai.tokens <= 20_000 && ai.tokens >= 8_000, "{}", ai.tokens);
    // piton: GuidancePackages.activation
    // Bundled packages are activated, not reported as missing.
    assert!(ai.unavailable.is_empty(), "{:?}", ai.unavailable);
    // B: a redesign, in the words of a user.
    let b = get("case-b", "author");
    assert!(has(b, &["VisualHierarchy", "GroupingAndClutter", "VisualSpecification", "InterfaceDesign", "DesktopUi"]).is_empty(), "{:?}", b.entries);
    assert!(lacks(b, &["Rust", "RustBuild", "BorrowDiagnosis"]).is_empty(), "{:?}", b.entries);
    // C: build time, with no visual design.
    let c = get("case-c", "author");
    // The speed of a build is no matter of the specification, so the author
    // gets none of it.
    assert!(lacks(c, &["BuildPerformance", "RustBuild", "TargetDirectory"]).is_empty(), "{:?}", c.entries);
    if let Some(ci) = by_case.get(&("case-c".to_string(), "implementer".to_string())) {
        assert!(has(ci, &["RustBuild"]).is_empty(), "{:?}", ci.entries);
    }
    assert!(lacks(c, &["VisualHierarchy", "InterfaceDesign", "GroupingAndClutter"]).is_empty(), "{:?}", c.entries);
    // D: an interaction defect.
    let d = get("case-d", "author");
    assert!(has(d, &["KeyboardFocus"]).is_empty(), "{:?}", d.entries);
    // E: a combined component.
    let e = get("case-e", "author");
    assert!(has(e, &["Egui", "ColorRoles", "KeyboardFocus", "AccessibilityBasics", "MotionDesign", "RuntimePerformance", "VisualHierarchy"]).is_empty(), "{:?}", e.entries);
    // F: a trivial change gets no curriculum.
    let f = get("case-f", "author");
    assert!(f.tokens < 700 && lacks(f, &["Rust", "Egui", "InterfaceDesign", "ImplementationArchitecture", "RuntimePerformance"]).is_empty(), "{} {:?}", f.tokens, f.entries);
    // G: "Build it." The implementer selects from the specification.
    let g = get("case-g", "implementer");
    assert!(has(g, &["Rust", "Egui", "DesktopUi", "VisualHierarchy", "AuthoritativeState", "Graphics"]).is_empty(), "{:?}", g.entries);
    // I: a bundled package that the project did not tether is activated
    // for the task, not missed.
    // piton: GuidancePackages.activation
    let i = get("case-i", "author");
    assert!(i.unavailable.is_empty(), "{:?}", i.unavailable);
    assert!(has(i, &["TerminalUi"]).is_empty() && lacks(i, &["Rust"]).is_empty(), "{:?}", i.entries);
}

/// The library with each bundled package installed.
fn everything() -> crate::guidance::Library {
    let mut library = crate::guidance::Library::bundled().unwrap();
    library.entries.extend(crate::guidance::catalogue().unwrap().iter().cloned());
    library
}

// piton: InstructionLibrary.disciplines
/// Ordinary language finds knowledge without the name of a discipline.
#[test]
fn ordinary_language_finds_knowledge() {
    use crate::guidance::{Role, Signals};
    let library = everything();
    let cases: &[(&str, Role, &[&str])] = &[
        ("Make this look professional", Role::Author, &["InterfaceDesign", "VisualHierarchy"]),
        ("This interface is too busy", Role::Author, &["GroupingAndClutter"]),
        ("The controls feel awkward", Role::Implementer, &["KeyboardFocus", "StateCatalogue", "CommandsAndMenus"]),
        ("Make this feel like a native desktop application", Role::Author, &["DesktopUi"]),
        ("The application is sluggish when dragging", Role::Implementer, &["RuntimePerformance", "PerformanceInvestigation", "EguiFrameCost"]),
        ("Compilation takes forever", Role::Implementer, &["BuildPerformance", "RustBuild"]),
        ("This is difficult to maintain", Role::Implementer, &["ImplementationArchitecture"]),
        ("The wrong item gets edited after sorting", Role::Implementer, &["StableRowIdentity"]),
        ("Builds keep taking ages and the target dir is huge", Role::Implementer, &["TargetDirectory"]),
        ("Everything feels cramped and messy, can you tidy the layout", Role::Author, &["GroupingAndClutter"]),
    ];
    for (text, role, any) in cases {
        let selection = library.select(&Signals::task(*role, text, &library));
        let names = selection.names();
        assert!(any.iter().any(|n| names.contains(&n.to_string())), "{text}: {names:?} {:?}", selection.disciplines);
    }
}

// piton: InstructionLibrary.selection
/// Many strong Rust matches never crowd out the other disciplines of the
/// task. Under a small budget each discipline keeps its best entry, in
/// its concise form if need be.
#[test]
fn one_discipline_never_crowds_out_another() {
    use crate::guidance::{Role, Signals, Strength};
    let mut library = everything();
    let text = "Fix the borrow checker errors and lifetimes, the ownership of the cache, the unwrap panics with thiserror, the trait generics, unsafe ffi, clippy lints, allocation in the hot path and mutex contention. The settings dialog is cluttered and hard to use, the code is difficult to maintain, and add regression tests.";
    for budget in [None, Some(3000)] {
        library.settings.budget = budget;
        let selection = library.select(&Signals::task(Role::Implementer, text, &library));
        let task: Vec<&str> = selection.disciplines.iter().filter(|d| d.strength == Strength::Task).map(|d| d.name.as_str()).collect();
        for discipline in ["RustEngineering", "VisualDesign", "InteractionDesign", "SoftwareArchitecture", "Verification"] {
            assert!(task.contains(&discipline), "{discipline} not recognized: {task:?}");
            assert!(selection.selected.iter().any(|s| s.discipline == discipline), "{budget:?}: {discipline} has no entry: {:?}", selection.selected);
        }
        if budget.is_some() {
            assert!(selection.selected.iter().any(|s| s.form == crate::guidance::Form::Concise), "a small budget keeps concise forms");
            assert!(!selection.dropped.is_empty(), "what does not fit is reported");
        }
    }
}

// piton: InstructionLibrary.relationships
/// Relations add prerequisites once, companions only when the work matches
/// them, and verification for the implementer, never in a cycle.
#[test]
fn relations_expand_one_step() {
    use crate::guidance::{Role, Signals};
    let library = everything();
    let selection = library.select(&Signals::task(Role::Implementer, "When I sort the list while editing a task in egui, focus jumps to a different row", &library));
    let names = selection.names();
    let reason = |n: &str| selection.selected.iter().find(|s| s.name == n).map(|s| s.reason.clone()).unwrap_or_default();
    assert!(names.contains(&"StableRowIdentity".to_string()) && names.contains(&"EguiIds".to_string()), "{names:?}");
    assert!(names.contains(&"DefectVerification".to_string()), "verification of the entry: {names:?}");
    let unique: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "each entry once");
    // The author never gets implementation verification by relation.
    let author = library.select(&Signals::task(Role::Author, "When I sort the list while editing a task in egui, focus jumps to a different row", &library));
    assert!(!author.selected.iter().any(|s| s.reason.starts_with("verifies")), "{:?}", author.selected);
    let _ = reason;
}

/// Each relation and start point names an entry of the bundled collection.
#[test]
fn relations_name_existing_guidance() {
    let library = everything();
    let mut broken = Vec::new();
    for entry in &library.entries {
        for name in entry.includes.iter().chain(&entry.companions).chain(&entry.verified_by).chain(&entry.conflicts).chain(&entry.members) {
            if library.get(name).is_none() {
                broken.push(format!("{} -> {name}", entry.name));
            }
        }
        for name in &entry.implies {
            if library.get(name).is_none_or(|e| e.level != "discipline") {
                broken.push(format!("{} implies {name}", entry.name));
            }
        }
        if let Some(d) = &entry.discipline {
            if library.get(d).is_none_or(|e| e.level != "discipline") {
                broken.push(format!("{} in discipline {d}", entry.name));
            }
        }
    }
    assert!(broken.is_empty(), "{broken:#?}");
}

// piton: InstructionLibrary.placement
/// Case H: the knowledge follows the activity of the implementation, from
/// the data model to the interface to a compiler error, once each, with no
/// model call for selection.
#[tokio::test]
async fn knowledge_follows_the_activity() {
    let root = rust_project("case-h");
    install_guidance(&root, PACKAGES);
    let spec = "export anchor Notes:\n    description: A Rust program that keeps notes.\n";
    // piton: InstructionLibrary.placement
    // The events select: the files that the agent opens and writes and the
    // diagnostics of a failed build. The prose of the agent alone selects
    // nothing.
    let steps = vec![
        Mock::tool("a1", "edit", json!({"changes": [{"op": "write", "path": "spec/notes.pi", "content": spec}]})),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::say("Next the cluttered visual hierarchy and the source of truth.", "i0", "run", json!({"command": "true"})),
        Mock::say("Next the drawing.", "i1", "edit", json!({"changes": [{"op": "write", "path": "src/renderer.rs", "content": "pub struct Renderer;\n"}]})),
        Mock::say("Next the list.", "i2", "edit", json!({"changes": [{"op": "write", "path": "src/editable_rows.rs", "content": "pub fn rows() {}\n"}]})),
        Mock::say("I build it.", "i3", "run", json!({"command": "echo 'error[E0502]: cannot borrow `doc` as mutable because it is also borrowed as immutable' >&2; exit 101"})),
        Mock::text("The borrow is fixed."),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = crate::tests::spec_agent(&root, steps);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let _ = run(&mut agent, "Make the notes program", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("case-h", &agent, &requests);
    let implementer: Vec<&crate::provider::Request> = requests.iter().filter(|r| role_of(r) == "implementer").collect();
    assert!(implementer.len() >= 5, "{}", implementer.len());
    // The activity block of each step, in the last message of the request.
    let block = |r: &crate::provider::Request| -> String {
        r.messages.last().unwrap().content.iter().filter_map(|b| match b {
            crate::provider::Block::Text { text } if text.starts_with(crate::inspect::ACTIVITY_GUIDANCE) => Some(text.clone()),
            _ => None,
        }).collect::<Vec<_>>().join("\n")
    };
    let steps: Vec<String> = implementer.iter().skip(1).map(|r| block(r)).collect();
    for (i, s) in steps.iter().enumerate() {
        let names: Vec<&str> = s.lines().filter_map(|l| l.strip_prefix("## ")).collect();
        eprintln!("step {}: {names:?}", i + 1);
    }
    assert!(steps[0].is_empty(), "prose alone selects nothing: {}", steps[0]);
    assert!(steps[1].contains("## Graphics"), "the renderer: {}", steps[1]);
    assert!(steps[2].contains("## Editable Rows Implementation"), "the editable rows: {}", steps[2]);
    assert!(!steps[2].contains("## Graphics"), "never sent twice");
    assert!(steps[3].contains("## Borrow Diagnosis"), "the compiler error: {}", steps[3]);
    assert!(agent.ledger.by_role().iter().all(|(r, _)| r != "guidance selection"), "activity never calls a model");
}

// piton: InstructionLibrary.placement
/// The reviewer of a graphical application gets visual and interaction
/// review knowledge, also when the build passed.
#[tokio::test]
async fn a_graphical_review_gets_visual_review_knowledge() {
    let root = rust_project("case-review");
    install_guidance(&root, PACKAGES);
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", json!({"changes": [{"op": "write", "path": "spec/app.pi", "content": VECTOR_SPEC}]})),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "src/canvas.rs", "content": "// piton: VectorEditor.Canvas\npub fn canvas() {}\n"}]})),
        Mock::tool("i2", "run", json!({"command": "true"})),
        Mock::text("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = crate::tests::spec_agent(&root, steps);
    let _ = run(&mut agent, "Build the editor", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("case-review", &agent, &requests);
    let reviewer = requests.iter().find(|r| role_of(r) == "reviewer").expect("a review ran");
    let d = delivered(reviewer);
    eprintln!("reviewer: ~{} tokens, {:?}", d.tokens, d.entries);
    assert!(has(&d, &["InterfaceReview", "VisualReview"]).is_empty(), "{:?}", d.entries);
    assert!(d.entries.iter().any(|e| ["Keyboard Focus", "Commands And Menus", "State Catalogue"].contains(&e.as_str())), "interaction: {:?}", d.entries);
}

