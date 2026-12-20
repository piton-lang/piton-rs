//! The focused cases of knowledge discovery and delivery: activation of
//! bundled packages, follow-up continuity,
//! deep relations, lifetime after compaction, concise delivery under a
//! small budget, and a substantial multidisciplinary operation. Each case
//! runs the real selection and the real request serializer on the mock
//! provider. With `PITON_DEMO_DIR` set, the serialized requests go there.

use std::path::PathBuf;

use serde_json::json;

use crate::guidance::{Form, Role, Signals, Strength};
use crate::knowledge_tests::{delivered, empty_project, has, lacks, role_of, rust_project, PACKAGES};
use crate::permissions::Answer;
use crate::provider::mock::Mock;
use crate::tests::{dump_requests, install_guidance, run, spec_agent};

fn demo(name: &str, text: &str) {
    if let Some(dir) = std::env::var_os("PITON_DEMO_DIR") {
        let path = PathBuf::from(dir).join(name);
        let _ = std::fs::write(path, text);
    }
}

// piton: GuidancePackages.activation
/// A: an empty directory gets the bundled Rust, egui and desktop knowledge
/// at once, with no tethered package and no install line.
#[tokio::test]
async fn a_empty_project_activates_bundled_knowledge() {
    let root = empty_project("disc-a");
    let requests = crate::knowledge_tests::author_request("disc-a", &root, "Build a polished desktop application in Rust using egui.", vec![]).await;
    let author = delivered(requests.iter().find(|r| role_of(r) == "author").unwrap());
    eprintln!("A author: ~{} tokens, {:?}", author.tokens, author.entries);
    // piton: InstructionLibrary.selection
    // The author gets the design judgment of the technologies, not the
    // recipes of the language: Rust has text only for the implementer.
    assert!(has(&author, &["Egui", "DesktopUi", "VisualHierarchy"]).is_empty(), "{:?}", author.entries);
    assert!(!author.entries.iter().any(|e| e == "Rust"), "{:?}", author.entries);
    assert!(author.unavailable.is_empty() && !author.body.contains("Not installed"), "{:?}", author.unavailable);
}

// piton: InstructionLibrary.placement
/// B: in an existing egui application, "Add a preferences dialog" is
/// feature work. The author knows the framework, the desktop conventions
/// and the interaction of a dialog, without the user naming them.
#[tokio::test]
async fn b_existing_project_informs_the_author() {
    let root = rust_project("disc-b");
    install_guidance(&root, PACKAGES);
    std::fs::write(root.join("spec/app.pi"), "export anchor NotesApp:\n    description: A desktop notes application in Rust with egui and eframe, with a sidebar of notebooks and an editor.\n    appearance: Native desktop conventions, a calm hierarchy and keyboard access to every command.\n").unwrap();
    let (mut agent, mock) = spec_agent(&root, vec![Mock::text("Noted.")]);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let _ = run(&mut agent, "Add a preferences dialog.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("disc-b", &agent, &requests);
    let author = delivered(&requests[0]);
    eprintln!("B author: ~{} tokens, {:?}", author.tokens, author.entries);
    let selection = agent.inspector.lock().unwrap().selections.get("author").cloned().unwrap();
    assert!(selection.tier >= crate::guidance::Tier::Ordinary, "{:?}", selection.tier);
    assert!(author.entries.iter().any(|e| ["Egui", "Desktop Ui", "Window Conventions"].contains(&e.as_str())), "framework: {:?}", author.entries);
    assert!(author.entries.iter().any(|e| ["Commands And Menus", "Keyboard Focus", "Form Design", "Modal Focus", "State Catalogue"].contains(&e.as_str())), "interaction: {:?}", author.entries);
}

/// A fixture entry: a copy of an existing entry with another name, words
/// and relations.
fn fixture(library: &crate::guidance::Library, from: &str, name: &str, words: &[&str]) -> crate::guidance::Entry {
    let mut entry = library.get(from).unwrap().clone();
    entry.name = name.into();
    entry.words = words.iter().map(|w| w.to_string()).collect();
    entry.companions.clear();
    entry.specializations.clear();
    entry.includes.clear();
    entry.verified_by.clear();
    entry
}

// piton: InstructionLibrary.relationships
/// E: implication reaches two disciplines deep with less weight, and a
/// chain of specializations reaches deep knowledge that the work matches,
/// without the branches that it does not match.
#[test]
fn e_deep_relations_follow_relevance() {
    let root = empty_project("disc-e");
    let config = crate::config::Config::merge(crate::config::UserFile::default(), crate::config::ProjectFile::default(), "user".into(), None);
    let ctx = crate::setup::tool_context(&root, &config);
    let mut library = (*ctx.library()).clone();
    // egui implies interaction, which implies interface evidence. The
    // fixture leaves out the direct link of desktop applications.
    for entry in &mut library.entries {
        if entry.name == "DesktopApplications" || entry.name == "EguiDevelopment" {
            entry.implies.retain(|n| n != "InterfaceEvidence");
        }
    }
    let selection = library.select(&Signals::task(Role::Implementer, "Write an egui panel for the notes.", &library));
    let evidence = selection.disciplines.iter().find(|d| d.name == "InterfaceEvidence").expect("two steps of implication");
    assert_eq!((evidence.strength, evidence.depth), (Strength::Implied, 2), "{evidence:?}");
    assert!(evidence.weight < selection.disciplines.iter().find(|d| d.name == "InteractionDesign").unwrap().weight);
    // Keyboard focus → modal focus → a focus trap specialization; a
    // companion of an unrelated topic stays out.
    let deep = fixture(&library, "ModalFocus", "FocusTrapRecovery", &["focus trap", "trapped focus"]);
    let side = fixture(&library, "SearchAndFilters", "UnrelatedCompanion", &["spreadsheet import"]);
    library.entries.push(deep);
    library.entries.push(side);
    for entry in &mut library.entries {
        match entry.name.as_str() {
            "KeyboardFocus" => {
                entry.specializations = vec!["ModalFocus".into()];
                entry.companions = vec!["UnrelatedCompanion".into()];
            }
            "ModalFocus" => entry.specializations = vec!["FocusTrapRecovery".into()],
            _ => {}
        }
    }
    let text = "Keyboard navigation of the desktop app is broken: focus jumps, and the focus trap of the modal dialog loses focus when it closes.";
    let selection = library.select(&Signals::task(Role::Implementer, text, &library));
    let reason = |n: &str| selection.selected.iter().find(|s| s.name == n).map(|s| s.reason.clone());
    eprintln!("E: {:?}", selection.selected.iter().map(|s| (&s.name, &s.reason)).collect::<Vec<_>>());
    assert!(reason("KeyboardFocus").is_some());
    assert!(reason("FocusTrapRecovery").is_some(), "the deep specialization is reached");
    assert!(reason("UnrelatedCompanion").is_none(), "an unmatched branch is not expanded");
    // A cycle is harmless.
    for entry in &mut library.entries {
        if entry.name == "FocusTrapRecovery" {
            entry.specializations = vec!["KeyboardFocus".into()];
        }
    }
    let again = library.select(&Signals::task(Role::Implementer, text, &library));
    let names = again.names();
    let unique: std::collections::BTreeSet<&String> = names.iter().collect();
    assert_eq!(unique.len(), names.len(), "no duplicates");
}

// piton: InstructionLibrary.placement
/// F: activity knowledge that compaction removed comes again when the work
/// needs it; while the context holds it, it does not.
#[tokio::test]
async fn f_compaction_brings_knowledge_back() {
    let root = rust_project("disc-f");
    install_guidance(&root, PACKAGES);
    let (mut agent, _mock) = crate::tests::agent(&root, crate::permissions::Mode::Full, vec![]);
    let events = "src renderer rs\n";
    let first = agent.activity_guidance(events, "", "").expect("the renderer brings rendering knowledge");
    assert!(first.contains("## Graphics"), "{first}");
    agent.conversation.messages.push(crate::provider::Message::user(first.clone()));
    agent.conversation.messages.push(crate::provider::Message { role: crate::provider::Role::Assistant, content: vec![crate::provider::Block::Text { text: "Working.".into() }] });
    assert!(agent.activity_guidance(events, "", "").is_none(), "present knowledge is not sent again");
    // Compaction replaces the history with a summary.
    for i in 0..6 {
        agent.conversation.messages.push(crate::provider::Message::user(format!("step {i}")));
        agent.conversation.messages.push(crate::provider::Message { role: crate::provider::Role::Assistant, content: vec![crate::provider::Block::Text { text: format!("done {i}") }] });
    }
    let report = agent.compact("test", true);
    let library = agent.ctx.library();
    let present = crate::inspect::present(&library, agent.current_system(), &agent.conversation.messages);
    eprintln!("F: compaction {:?}; present after it {:?}", report.as_ref().map(|r| r.summarized_messages), present.contains("Graphics"));
    assert!(!present.contains("Graphics"), "compaction removed the block");
    let again = agent.activity_guidance(events, "", "").expect("the knowledge comes again");
    assert!(again.contains("## Graphics"), "{again}");
    let reason = agent.inspector.lock().unwrap().task.get("author").and_then(|m| m.get("Graphics").cloned()).unwrap_or_default();
    assert!(reason.contains("delivered again"), "{reason}");
}

// piton: InstructionLibrary.selection
/// G: under a small budget, each discipline keeps its knowledge in a
/// concise form that starts with the brief: decisions, not a topic.
#[test]
fn g_small_budget_delivers_useful_concise_knowledge() {
    let root = empty_project("disc-g");
    let config = crate::config::Config::merge(crate::config::UserFile::default(), crate::config::ProjectFile::default(), "user".into(), None);
    let ctx = crate::setup::tool_context(&root, &config);
    let mut library = (*ctx.library()).clone();
    library.settings.budget = Some(1800);
    let task = "Build a polished, fast desktop photo organizer in Rust with egui, with keyboard navigation, accessible controls and quick builds.";
    let selection = library.select(&Signals::task(Role::Implementer, task, &library));
    let text = library.selected_text(&selection);
    demo("disc-g-concise.md", &text);
    let concise: Vec<_> = selection.selected.iter().filter(|s| s.form == Form::Concise).collect();
    let disciplines: std::collections::BTreeSet<&String> = selection.selected.iter().map(|s| &s.discipline).collect();
    eprintln!("G: ~{} tokens, {} entries, {} concise, {} disciplines", selection.tokens, selection.selected.len(), concise.len(), disciplines.len());
    assert!(selection.tokens <= 1800 + 600, "{}", selection.tokens);
    assert!(concise.len() >= 3 && disciplines.len() >= 4, "{concise:?} {disciplines:?}");
    for s in &concise {
        let entry = library.get(&s.name).unwrap();
        // A concise form that costs more than the full text is not used.
        if let Some(brief) = &entry.brief {
            assert!(text.contains(brief.as_str()) || text.contains(entry.text_for(Role::Implementer)), "the concise form of {} starts with its brief", s.name);
        }
    }
    let briefed = concise.iter().filter(|s| library.get(&s.name).unwrap().brief.is_some()).count();
    assert!(briefed * 2 >= concise.len(), "most concise entries have a brief: {briefed} of {}", concise.len());
}

const LIQUID_SPEC: &str = "export anchor GlassTodo:\n    description: A visually exceptional todo application in Rust with egui and wgpu, in a Liquid Glass style.\n    material: Panels refract the content behind them with real optical refraction and a backdrop blur, rendered by a reusable wgpu component.\n    motion: Adding, completing and reordering a task animates smoothly and independently of the frame rate.\n    list: Tasks can be added, edited in place, completed, reordered by drag and by keyboard, and deleted with undo.\n\nexport anchor GlassRenderer:\n    description: The reusable rendering component of GlassTodo that draws refracting, blurred glass panels with wgpu.\n";

// piton: InstructionLibrary.placement
/// H: a substantial multidisciplinary operation. Each role gets the
/// disciplines of the work, each entry once, with no install line.
#[tokio::test]
async fn h_liquid_glass_operation_covers_each_role() {
    let root = rust_project("disc-h");
    let steps = vec![
        Mock::tool("a1", "set_execution_brief", json!({"review": "always"})),
        Mock::tool("a2", "edit", json!({"changes": [{"op": "write", "path": "spec/app.pi", "content": LIQUID_SPEC}]})),
        Mock::tool("a3", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", json!({"changes": [{"op": "write", "path": "src/glass_renderer.rs", "content": "// piton: GlassRenderer\npub struct GlassRenderer;\n"}]})),
        Mock::tool("i2", "run", json!({"command": "true"})),
        Mock::text("Done."),
        Mock::tool("r1", "submit_review", json!({"summary": "Fine.", "findings": []})),
        Mock::text("Reported."),
    ];
    let (mut agent, mock) = spec_agent(&root, steps);
    let _ = run(&mut agent, "Build a visually exceptional Liquid Glass todo application in Rust using egui and wgpu, with real optical refraction, backdrop blur, animated interactions and reusable rendering components.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("disc-h", &agent, &requests);
    for role in ["author", "implementer", "reviewer"] {
        let request = requests.iter().find(|r| role_of(r) == role).unwrap_or_else(|| panic!("no {role} request"));
        let d = delivered(request);
        let unique: std::collections::BTreeSet<&String> = d.entries.iter().collect();
        eprintln!("H {role}: ~{} tokens, {} entries, {} concise: {:?}", d.tokens, d.entries.len(), d.concise, d.entries);
        assert_eq!(unique.len(), d.entries.len(), "{role}: an entry appears once");
        assert!(d.unavailable.is_empty(), "{role}: {:?}", d.unavailable);
        let rendering = ["Graphics", "Wgpu", "Backdrop Material", "Material Evidence", "Graphics Verification", "Visual Review"];
        assert!(d.entries.iter().any(|e| rendering.contains(&e.as_str())), "{role} rendering: {:?}", d.entries);
        assert!(d.entries.iter().any(|e| e == "Egui"), "{role} egui: {:?}", d.entries);
    }
    let author = delivered(requests.iter().find(|r| role_of(r) == "author").unwrap());
    assert!(has(&author, &["MotionDesign", "Graphics"]).is_empty(), "{:?}", author.entries);
    assert!(author.entries.iter().any(|e| ["Visual Direction", "Visual Hierarchy", "Interface Design"].contains(&e.as_str())), "{:?}", author.entries);
    let implementer = delivered(requests.iter().find(|r| role_of(r) == "implementer").unwrap());
    assert!(has(&implementer, &["Wgpu", "Rust", "EguiFrameCost"]).is_empty(), "{:?}", implementer.entries);
    assert!(lacks(&implementer, &["Localization", "QueryPlans"]).is_empty(), "{:?}", implementer.entries);
}

// piton: InstructionLibrary.budget
/// I: a trivial edit gets almost no knowledge, also with every package.
#[tokio::test]
async fn i_minimal_change_stays_small() {
    let root = rust_project("disc-i");
    install_guidance(&root, PACKAGES);
    let requests = crate::knowledge_tests::author_request("disc-i", &root, "Change the text of the Save button.", vec![]).await;
    let author = delivered(&requests[0]);
    eprintln!("I author: ~{} tokens, {:?}", author.tokens, author.entries);
    assert!(author.tokens < 800, "{}", author.tokens);
    assert!(lacks(&author, &["Rust", "Egui", "ImplementationArchitecture", "RuntimePerformance"]).is_empty(), "{:?}", author.entries);
}

// piton: GuidancePackages.bundled
/// A request that names a past system gets that style and no other one,
/// and an ordinary request gets no style of the past.
#[tokio::test]
async fn a_named_past_system_brings_its_style() {
    let cases = [
        ("Make the whole app look like old CDE.", Some("CdeMotif")),
        ("The design should look like an Amiga Workbench 1 desktop.", Some("AmigaWorkbench1")),
        ("Restyle the settings window like BeOS.", Some("BeOs")),
        ("It should look like it is off of a NeXTSTEP machine.", Some("NextStep")),
        ("Make it look like Windows 95.", Some("Windows95")),
        ("Build a Windows 11 settings page for the program manager.", None),
        ("Add a retro board for the sprint with three columns.", None),
        ("Make the toolbar look cleaner and give the buttons an aqua colour.", None),
    ];
    for (i, (text, style)) in cases.into_iter().enumerate() {
        let name = format!("disc-style-{i}");
        let root = rust_project(&name);
        let requests = crate::knowledge_tests::author_request(&name, &root, text, vec![]).await;
        let author = delivered(&requests[0]);
        eprintln!("style {i}: ~{} tokens, {:?}", author.tokens, author.entries);
        let others = ["CdeMotif", "BeOs", "IrixInteractive", "MacAqua", "AppleLisa", "NextStep", "Windows1", "Windows95"];
        match style {
            Some(style) => {
                assert!(has(&author, &[style, "HistoricalStyle"]).is_empty(), "{text}: {:?}", author.entries);
                let others: Vec<&str> = others.into_iter().filter(|o| *o != style).collect();
                assert!(lacks(&author, &others).is_empty(), "{text}: {:?}", author.entries);
            }
            None => assert!(lacks(&author, &[&others[..], &["HistoricalStyle"]].concat()).is_empty(), "{text}: {:?}", author.entries),
        }
    }
}

// piton: InstructionLibrary.assistance
/// A question about what there is gets the contents of that subject, made
/// from the library. It works for each discipline and for everything.
#[tokio::test]
async fn an_overview_answers_what_there_is() {
    use crate::expertise_tests::{asking, discoveries};
    for (i, (id, names)) in [("historical-interfaces/HistoricalInterfaces", vec!["- Windows95: ", "- PackardBellNavigator: "]), ("rust/RustEngineering", vec!["- OwnershipChoices: "]), ("all", vec!["+ EngineeringPractice (", "+ PitonItself ("])].into_iter().enumerate() {
        let root = rust_project(&format!("disc-overview-{i}"));
        let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(&json!({"primary": [], "supporting": [], "overview": [id]}).to_string()), Mock::text("These.")]);
        let _ = run(&mut agent, "What do you know about this subject?", Answer::Once).await;
        let requests = mock.requests.lock().unwrap().clone();
        assert_eq!((requests.len(), discoveries(&requests)), (2, 1));
        let sent = crate::tests::request_text(&requests[1]);
        for name in names {
            assert!(sent.contains(name), "{id}: {name}");
        }
    }
}

// piton: InstructionLibrary.assistance
/// A chosen entry arrives itself and in full, also for a question, and the
/// start points of its discipline stay back.
#[tokio::test]
async fn a_chosen_entry_arrives_alone() {
    use crate::expertise_tests::asking;
    let root = rust_project("disc-entry");
    let answer = json!({"primary": [{"id": "piton/ProjectConfig", "reason": "the settings"}], "supporting": [{"id": "ModalFocus", "reason": "x"}]});
    let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(&answer.to_string()), Mock::text("Like this.")]);
    let _ = run(&mut agent, "How do I turn that thing on in here?", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    let selection = agent.inspector.lock().unwrap().selections.get("author").cloned().unwrap();
    let names = selection.names();
    assert!(names.contains(&"piton/ProjectConfig".to_string()) && names.contains(&"ModalFocus".to_string()), "{names:?}");
    assert!(!names.contains(&"AccessibilityBasics".to_string()), "{names:?}");
    let sent = crate::tests::request_text(&requests[1]);
    assert!(sent.contains("belay-config BelayFrameworkConfig") && sent.contains("with everything that you, Piton Chat"), "{sent}");
}

// piton: InstructionLibrary.assistance
/// An empty answer tells the agent that there is nothing to look for.
#[tokio::test]
async fn nothing_that_fits_is_an_answer() {
    use crate::expertise_tests::asking;
    let root = rust_project("disc-nothing");
    let (mut agent, mock) = asking(&root, "auto", vec![Mock::text(r#"{"primary": [], "supporting": []}"#), Mock::text("No.")]);
    let _ = run(&mut agent, "Which beers go well with oysters?", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert!(crate::tests::request_text(&requests[1]).contains("nothing fits"));
}

// piton: InstructionLibrary.tools
/// A search gives no weak matches, says when the library has nothing, and
/// a query of a discipline gives its entries.
#[test]
fn a_guidance_search_is_honest() {
    let mut library = crate::guidance::Library::bundled().unwrap();
    library.activate();
    let tree = crate::tree::of_library(&library);
    let names = |query: &str| {
        let hits = tree.search(query, 20, 20);
        let best = hits.first().map(|h| h.score).unwrap_or(0.0);
        hits.iter().filter(|h| h.score * 2.0 >= best && h.score >= crate::tools::guidance::WEAK).map(|h| h.id.to_string()).collect::<Vec<_>>()
    };
    assert!(names("oysters beer").is_empty(), "{:?}", names("oysters beer"));
    assert!(!names("UI style").iter().any(|n| n == "BuildScripts"), "{:?}", names("UI style"));
    assert!(names("belay plugin")[0].to_lowercase().contains("belay"), "{:?}", names("belay plugin"));
    // The words of a name in the specification of Piton match too.
    assert!(names("workstation glyphs")[0] == "piton/WorkstationGlyphs", "{:?}", names("workstation glyphs"));
    assert!(names("windows 95").len() < 12, "{:?}", names("windows 95"));
    assert!(library.overview("VisualDesign").lines().count() > 3);
}

// piton: Chat.tools
/// A search stays below its path, and reads a literal pattern with
/// alternatives as a regular expression when it has no match.
#[tokio::test]
async fn a_search_stays_below_its_path() {
    let root = rust_project("disc-search");
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/a.rs"), "// marker one\n").unwrap();
    std::fs::write(root.join("src/b.rs"), "// marker two\n").unwrap();
    std::fs::write(root.join("notes.txt"), "marker three\n").unwrap();
    let steps = vec![
        Mock::tool("s1", "search", json!({"pattern": "marker", "path": "src/a.rs"})),
        Mock::tool("s2", "search", json!({"pattern": "marker", "path": "src"})),
        Mock::tool("s3", "search", json!({"pattern": "marker one|marker two", "path": "src", "glob": "src/**/*.rs"})),
        Mock::text("Done."),
    ];
    let requests = crate::knowledge_tests::author_request("disc-search", &root, "Where is the marker?", steps).await;
    let sent = serde_json::to_string(&requests.last().unwrap().messages).unwrap();
    let result = |id: &str| sent.split("[r").find(|p| p.starts_with(id)).unwrap_or_default().to_string();
    let (one, dir, either) = (result("1]"), result("2]"), result("3]"));
    assert!(one.contains("src/a.rs:1") && !one.contains("b.rs") && !one.contains("notes.txt"), "{one}");
    assert!(dir.contains("src/a.rs:1") && dir.contains("src/b.rs:1") && !dir.contains("notes.txt"), "{dir}");
    assert!(either.contains("read as a regular expression") && either.contains("src/b.rs:1"), "{either}");
}

// piton: InstructionLibrary.placement
/// J: a follow-up continues the earlier task: "Make it feel more
/// professional" after a request for an egui vector editor concerns visual
/// design and the egui desktop application, not a new subject.
#[tokio::test]
async fn j_follow_up_continues_the_task() {
    let root = empty_project("disc-j");
    let (mut agent, mock) = spec_agent(&root, vec![Mock::text("Here is the plan."), Mock::text("Noted.")]);
    agent.config.harness.review.mode = Some(crate::review::Mode::Off);
    let _ = run(&mut agent, "Build a desktop vector drawing application in Rust using egui, with layers and a pen tool.", Answer::Once).await;
    let _ = run(&mut agent, "Make it feel more professional.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("disc-j", &agent, &requests);
    let selection = agent.inspector.lock().unwrap().selections.get("author").cloned().unwrap();
    let names: Vec<(&str, Strength)> = selection.disciplines.iter().map(|d| (d.name.as_str(), d.strength)).collect();
    eprintln!("J: {:?} tier {:?} selected {:?}", names, selection.tier, selection.names());
    assert!(names.contains(&("VisualDesign", Strength::Task)), "{names:?}");
    assert!(names.iter().any(|(n, s)| ["EguiDevelopment", "DesktopApplications", "Rendering"].contains(n) && *s != Strength::Project), "the earlier task continues: {names:?}");
    assert!(selection.tier >= crate::guidance::Tier::Ordinary);
    let second = delivered(&requests[1]);
    assert!(!second.entries.is_empty(), "new knowledge for the refinement");
}

/// The entries of the task guidance block of the last user message of a
/// request, and the names of its catalogue.
fn last_task_block(request: &crate::provider::Request) -> (Vec<String>, Vec<String>) {
    let message = request.messages.iter().rev().find(|m| m.role == crate::provider::Role::User).unwrap();
    let mut entries = Vec::new();
    let mut listed = Vec::new();
    for block in &message.content {
        let crate::provider::Block::Text { text } = block else { continue };
        if !text.starts_with(crate::inspect::TASK_GUIDANCE) {
            continue;
        }
        let mut catalogue = false;
        for line in text.lines() {
            if let Some(name) = line.strip_prefix("## ") {
                catalogue = name == "More guidance";
                if !catalogue {
                    entries.push(name.to_string());
                }
            } else if catalogue {
                if let Some(item) = line.strip_prefix("- ") {
                    listed.push(crate::guidance::title(item.split(':').next().unwrap_or("")));
                }
            }
        }
    }
    (entries, listed)
}

// piton: InstructionLibrary.placement
/// K: two consecutive author messages on the same work. The second task
/// block repeats no entry that the first delivered unchanged, and its
/// catalogue names no delivered entry.
#[tokio::test]
async fn k_consecutive_messages_do_not_repeat_guidance() {
    let root = empty_project("disc-k");
    let steps = vec![Mock::text("Noted."), Mock::text("Noted again."), Mock::text("Fine."), Mock::text("Fine.")];
    let (mut agent, mock) = spec_agent(&root, steps);
    let _ = run(&mut agent, "Build a vector drawing app with a select tool and a pen tool, Escape to cancel, and undo.", Answer::Once).await;
    let _ = run(&mut agent, "Also add a rectangle tool to the drawing app, with the same undo and Escape behaviour.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    let authors: Vec<_> = requests.iter().filter(|r| role_of(r) == "author").collect();
    let (first, first_listed) = last_task_block(authors[0]);
    let second_request = authors.iter().rev().find(|r| r.messages.iter().filter(|m| m.role == crate::provider::Role::User).count() >= 2).unwrap();
    let (second, listed) = last_task_block(second_request);
    eprintln!("K first: {first:?} {first_listed:?}\nK second: {second:?} {listed:?}");
    assert!(!first.is_empty(), "the first message has task guidance");
    let repeated: Vec<&String> = second.iter().filter(|e| first.contains(e)).collect();
    assert!(repeated.is_empty(), "repeated: {repeated:?}");
    let named: Vec<&String> = listed.iter().filter(|n| first.contains(n) || second.contains(n)).collect();
    assert!(named.is_empty(), "the catalogue names delivered entries: {named:?}");
    // The second block is empty because the conversation holds the entries.
    let text = "Also add a rectangle tool to the drawing app, with the same undo and Escape behaviour.";
    let present = agent.task_signals(Role::Author, text).present;
    let titles: Vec<String> = present.iter().map(|n| crate::guidance::title(n)).collect();
    assert!(first.iter().all(|e| titles.contains(e)), "present: {titles:?}");
    // Guidance that left the context, as after a compaction, comes back.
    agent.conversation.messages.clear();
    let (again, _) = agent.task_guidance(text).expect("the evicted guidance returns");
    let returned: Vec<String> = again.selected.iter().map(|s| crate::guidance::title(&s.name)).filter(|n| first.contains(n)).collect();
    assert!(!returned.is_empty(), "{:?}", again.names());
}
