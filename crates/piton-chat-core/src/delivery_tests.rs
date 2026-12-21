//! What happens to a discovery or a match after it: confirmation, reach of
//! the specialized entries, withheld knowledge and the reasons that the
//! inspection shows. The model is scripted; no test uses the network.

use std::path::Path;

use serde_json::json;

use crate::expertise_tests::{asking, discoveries};
use crate::guidance::{Role, Selection, Signals};
use crate::knowledge_tests::{delivered, empty_project, role_of, rust_project};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{request_text, run, spec_project};

fn everything() -> crate::guidance::Library {
    let mut library = crate::guidance::Library::bundled().unwrap();
    library.entries.extend(crate::guidance::catalogue().unwrap().iter().cloned());
    library
}

/// The selection of a message in a project, as a session makes it.
fn select(root: &Path, role: Role, text: &str) -> Selection {
    let library = everything();
    let (agent, _) = asking(root, "deterministic", Vec::new());
    library.select(&Signals::of_message(role, &agent.ctx, &library, "opus", text, None))
}

fn has(selection: &Selection, name: &str) -> bool {
    selection.names().contains(&name.to_string())
}

// piton: InstructionLibrary.disciplines
/// A requirement of the request brings the technology before a manifest
/// exists. Ordinary words, names, comparisons and exclusions bring none.
#[test]
fn only_a_required_technology_counts() {
    let root = empty_project("delivery-technology");
    let wanted: &[(&str, &str)] = &[
        ("Make a log viewer. The application uses Ink and React.", "React"),
        ("The application uses Ink and React for its screens.", "TerminalUi"),
        ("Build the settings page with React and TypeScript.", "React"),
        ("stack: React, TypeScript and Electron", "React"),
    ];
    for (text, name) in wanted {
        let selection = select(&root, Role::Implementer, text);
        assert!(has(&selection, name), "{text}: {:?}", selection.names());
    }
    let unwanted: &[(&str, &str)] = &[
        ("Build a poster editor. The default palette is Bone & Ink.", "TerminalUi"),
        ("Build a poster editor. The palette uses Bone and Ink for its colours.", "TerminalUi"),
        ("Build a photo browser in which the buttons react to the pointer.", "React"),
        ("Build a native notes editor that starts faster than Electron.", "WebUi"),
        ("Build a photo browser with Python. The project does not use Rust.", "Rust"),
        ("Make a log viewer. The application uses Ink and React.", "WebUi"),
    ];
    for (text, name) in unwanted {
        let selection = select(&root, Role::Implementer, text);
        assert!(!has(&selection, name), "{text}: {:?}", selection.selected.iter().map(|s| (&s.name, &s.reason)).collect::<Vec<_>>());
    }
}

// piton: InstructionLibrary.selection
/// A task that shows a situation gets the specialized entry. The words
/// here are none of the recorded evaluation.
#[test]
fn a_situation_delivers_the_specialized_entry() {
    let root = rust_project("delivery-situation");
    let shown: &[(&str, Role, &str)] = &[
        ("Each small edit to one Rust crate makes the whole workspace build again. Find out why.", Role::Implementer, "RebuildCauses"),
        ("Find why cargo does a complete build after I change one comment in the Rust code.", Role::Implementer, "RebuildCauses"),
        ("A payment message sometimes arrives two times. Charge the card exactly once and record it in Postgres.", Role::Implementer, "ConstraintsAndTransactions"),
        ("A power cut during a save leaves a corrupt document. Make the save safe.", Role::Implementer, "AtomicFileWrites"),
    ];
    for (text, role, name) in shown {
        let selection = select(&root, *role, text);
        assert!(has(&selection, name), "{text}: {:?}", selection.selected.iter().map(|s| (&s.name, &s.reason)).collect::<Vec<_>>());
    }
    // A generic question of the same discipline loads no special entry.
    for text in ["Rename the Rust struct Row to Line.", "What does this Rust function return?", "Add a Rust function that adds two numbers."] {
        let selection = select(&root, Role::Implementer, text);
        for name in ["RebuildCauses", "BuildAnatomy", "CompileCost", "BuildScripts", "AtomicFileWrites"] {
            assert!(!has(&selection, name), "{text}: {:?}", selection.names());
        }
    }
}

// piton: InstructionLibrary.selection
/// A change next to an unchanged part gets the knowledge of the change.
/// The reason of the withheld discipline is there to inspect.
#[test]
fn an_unchanged_language_stays_out() {
    let root = rust_project("delivery-beside");
    for text in ["Add an importer in Python next to the service. The Rust service must not change.", "Write the report tool in Python. Leave the Rust daemon untouched."] {
        let selection = select(&root, Role::Implementer, text);
        let names = selection.names();
        assert!(names.contains(&"Python".to_string()), "{text}: {names:?}");
        assert!(!names.iter().any(|n| n.starts_with("Rust") || n == "OwnershipChoices"), "{text}: {names:?}");
        assert!(selection.withheld.iter().any(|(n, _)| n == "RustEngineering"), "{text}: {:?}", selection.withheld);
    }
    // The work on both languages keeps both.
    let both = select(&root, Role::Implementer, "Add an importer in Python and a Rust endpoint that receives its rows.");
    assert!(has(&both, "Python") && has(&both, "Rust"), "{:?}", both.names());
}

// piton: InstructionLibrary.assistance
/// Each message asks, a question too. One or two words ask nothing.
#[test]
fn each_message_asks() {
    let root = rust_project("delivery-question");
    let library = everything();
    let (agent, _) = asking(&root, "auto", Vec::new());
    let verdict = |text: &str| {
        let signals = Signals::of_message(Role::Author, &agent.ctx, &library, "opus", text, None);
        crate::selector::decide(crate::selector::Mode::Auto, &signals, &library.select(&signals))
    };
    for text in ["Which of these are still open?", "Change the text of the Save button.", "Make the moon phases agree with the almanac of the harbour office."] {
        assert!(verdict(text).is_ok(), "{text}: {:?}", verdict(text));
    }
    assert!(verdict("Go ahead").is_err());
}

/// The author gets the knowledge of a defect and of React behaviour.
#[test]
fn the_author_has_defect_and_react_knowledge() {
    let root = empty_project("delivery-author");
    let selection = select(&root, Role::Author, "The application uses React. The list shows stale rows after a filter change; this is a bug, fix it.");
    assert!(has(&selection, "ReactBehaviour"), "{:?}", selection.names());
    assert!(has(&selection, "BehaviourOrDefect"), "{:?}", selection.names());
    let library = everything();
    let text = library.get("ReactBehaviour").unwrap().text_for(Role::Author);
    assert!(!text.contains("useEffect") && !text.contains("useMemo"), "the durable requirements hold no technique: {text}");
}

const KILN: &str = "use @piton/guidance\n\nexport discipline GlazeSchedules:\n    summary: How this pottery plans a firing: cone equivalents, soak steps and the crash cool.\n    entries: [ConeLedger]\n\nexport guidance ConeLedger:\n    discipline: GlazeSchedules\n    summary: Which cone a soak reaches, and how a late soak moves it.\n    roles: [author, implementer, reviewer]\n    knowledge: Two soaks within one hour count as one. Name the witness cone beside each peak.\n";

/// Discovery finds the knowledge of a project by its meaning: no word of
/// the request is in the discipline. Both roles get it. A near miss for
/// which the model chooses nothing gets nothing.
#[tokio::test]
async fn the_meaning_finds_project_knowledge() {
    let spec = "from ./knowledge export *\n\nexport anchor Workshop:\n    description: The plan of the oven of a ceramics studio.\n";
    let project = |name: &str| {
        let root = spec_project(name);
        std::fs::write(root.join("spec/knowledge.pi"), KILN).unwrap();
        std::fs::write(root.join("spec/index.pi"), spec).unwrap();
        root
    };
    let answer = |ids: &[&str]| Mock::text(&json!({"primary": ids.iter().map(|i| json!({"id": i, "reason": "it plans the heat"})).collect::<Vec<_>>(), "supporting": [], "priorities": [], "unavailable": []}).to_string());
    let request = "The bowls come out of the oven too matt when it holds its top heat twice in a row. Make the plan treat this properly.";
    let root = project("delivery-kiln");
    assert!(!has(&select(&root, Role::Author, request), "ConeLedger"), "words alone do not find it");
    let steps: Vec<Step> = vec![
        answer(&["project/GlazeSchedules"]),
        Mock::tool("a1", "edit", write("spec/plan.pi", "export anchor HeatPlan:\n    description: Two holds of the top heat that follow each other count as one.\n")),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/plan.rs", "// piton: HeatPlan\npub fn plan() {}\n")),
        Mock::done("Done."),
        Mock::text("Done."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    let _ = run(&mut agent, request, Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(discoveries(&requests), 1);
    assert!(request_text(&requests[0]).contains("GlazeSchedules"), "the catalogue offers the discipline of the project");
    for role in ["author", "implementer"] {
        let found = requests.iter().skip(1).filter(|r| role_of(r) == role).any(|r| delivered(r).entries.iter().any(|e| e == "Cone Ledger"));
        assert!(found, "{role}: {:?}", requests.iter().map(role_of).collect::<Vec<_>>());
    }
    // The near miss: the same project, another subject.
    let root = project("delivery-kiln-miss");
    let (mut agent, mock) = asking(&root, "auto", vec![answer(&[]), Mock::text("Noted.")]);
    let _ = run(&mut agent, "Make the opening hours of the studio shop visible on the first screen and sort the days of the week.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert!(requests.iter().filter(|r| r.system.contains("Your role")).all(|r| !request_text(r).contains("witness cone") && !r.system.contains("witness cone")));
}

/// The inspection and the preview say why a choice delivers nothing.
#[test]
fn the_preview_explains_what_stays_out() {
    let root = rust_project("delivery-preview");
    let selection = select(&root, Role::Implementer, "Add an importer in Python next to the service. The Rust service must not change.");
    let why = &selection.withheld.iter().find(|(n, _)| n == "RustEngineering").unwrap().1;
    assert!(!why.trim().is_empty());
    let text = crate::preview::run(&root, "Add an importer in Python next to the service. The Rust service must not change.", &crate::preview::Options { role: Role::Implementer, text: false, assisted: false }).unwrap();
    assert!(text.contains("Not used: RustEngineering"), "{text}");
}
