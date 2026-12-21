//! The knowledge of games, engines and interactive scenes: which task gets
//! it, what each role gets, and what never reaches a prompt.
//!
//! piton: GuidancePackages.realTime

#![cfg(test)]

use serde_json::json;

use crate::expertise_tests::{asking, discoveries};
use crate::guidance::{catalogue, Library, Role, Signals};
use crate::knowledge_tests::{delivered, empty_project, role_of};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::provider::Request;
use crate::renewal_tests::write;
use crate::tests::{dump_requests, request_text, run};

const SHARED: &str = "RealTimeScenes";

/// The requests with the concerns that fit, and those that get nothing.
const CASES: &[(&str, &[&str], &[&str])] = &[
    ("Make the daylight courtyard look like a real place. It feels miniature.", &["SceneRealism"], &["FrameTime"]),
    ("Wet asphalt loses the sign as I turn, and its reflection leaves a trail.", &["ReflectionsAndTransparency", "TemporalReconstruction"], &["Foliage", "GameRulesAndFeel"]),
    ("My SDF terrain is slow and has holes at brick boundaries.", &["DistanceFields", "FrameTime"], &["VoxelWorlds", "TerrainAndRoads"]),
    ("The next chunk stalls the first time I drive into it.", &["ResourceStreaming", "FrameTime"], &["VehiclePhysics"]),
    ("Jump feels different at 30 and 144 Hz.", &["GameLoop"], &["Graphics", "FrameTime", "SceneRealism"]),
    ("The headless match server counts a hit twice after rollback.", &["MultiplayerState"], &["Graphics", "SceneRealism", "GameRulesAndFeel"]),
    ("Why would you use an irradiance probe here?", &["IndirectLight"], &["RayTracing"]),
    ("Build a small snake game for the browser.", &["GameRulesAndFeel"], &["SceneRealism", "RayTracing"]),
    ("Change the billing form and update its tests.", &[], &[]),
    ("Render the invoice PDF and add a drop shadow.", &[], &[]),
    ("Fix the SQL query that loads the game sales dashboard.", &[], &[]),
    ("Render this markdown file as a static website.", &[], &[]),
];

fn everything() -> Library {
    let mut library = Library::bundled().unwrap();
    library.entries.extend(catalogue().unwrap().iter().cloned());
    library
}

/// The entries of the packages graphics and games.
fn real_time(library: &Library, names: &[String]) -> Vec<String> {
    names.iter().filter(|n| library.get(n).is_some_and(|e| matches!(e.origin.as_str(), "guidance-graphics" | "guidance-games"))).cloned().collect()
}

/// The text of the last message of the user, with its guidance.
fn last_user(request: &Request) -> String {
    let message = request.messages.iter().rev().find(|m| m.role == crate::provider::Role::User).unwrap();
    serde_json::to_string(message).unwrap()
}

fn choose(names: &[&str]) -> Step {
    let list: Vec<_> = names.iter().map(|n| json!({"id": n, "reason": "fits"})).collect();
    Mock::text(&json!({"primary": list, "supporting": []}).to_string())
}

// piton: InstructionLibrary.disciplines
/// The selection by words alone, for the author and the implementer.
#[test]
fn the_words_of_a_task_select_its_concerns() {
    let library = everything();
    for role in [Role::Author, Role::Implementer] {
        for (task, wanted, unwanted) in CASES {
            let selection = library.select(&Signals::task(role, task, &library));
            let names = selection.names();
            let found = real_time(&library, &names);
            for name in *wanted {
                assert!(names.contains(&name.to_string()), "{role:?} {task}: {name} is not in {names:?}");
            }
            for name in *unwanted {
                assert!(!names.contains(&name.to_string()), "{role:?} {task}: {name} is in {names:?}");
            }
            assert_eq!(wanted.is_empty(), found.is_empty(), "{role:?} {task}: {found:?}");
            let text = library.selected_text(&selection);
            assert_eq!(text.matches("## Real Time Scenes").count(), usize::from(!wanted.is_empty()), "{role:?} {task}");
            assert!(!text.contains("://"), "{role:?} {task}: a prompt holds no address");
        }
    }
}

// piton: InstructionLibrary.levels
/// Each concern has a part for each role, and no role gets that of another.
#[test]
fn each_concern_has_a_part_for_each_role() {
    let library = everything();
    let concerns: Vec<_> = library.entries.iter().filter(|e| e.includes.iter().any(|n| n == SHARED)).collect();
    assert!(concerns.len() >= 31, "{}", concerns.len());
    for entry in concerns.iter().copied().chain(library.get(SHARED)) {
        let (author, implementer) = (entry.text_for(Role::Author), entry.text_for(Role::Implementer));
        assert!(author != implementer && !author.is_empty() && !implementer.is_empty(), "{}", entry.name);
        assert!(!author.contains("### Practice") && !implementer.contains("### For The Author"), "{}", entry.name);
        assert!(!entry.text.contains("://"), "{} holds an address in its text", entry.name);
    }
}

// piton: InstructionLibrary.relationships
/// Each source has one secure address, and a query of the property gives it.
#[tokio::test]
async fn sources_come_only_on_request() {
    use crate::tools::Tool;
    let mut count = 0;
    for entry in catalogue().unwrap() {
        let unique: std::collections::BTreeSet<_> = entry.sources.iter().collect();
        assert_eq!(unique.len(), entry.sources.len(), "{}", entry.name);
        for source in &entry.sources {
            count += 1;
            assert!(source.matches("https://").count() == 1 && source.rsplit(' ').next().unwrap().starts_with("https://"), "{}: {source}", entry.name);
        }
    }
    assert!(count >= 150, "{count}");
    let root = empty_project("rt-sources");
    let (agent, _) = asking(&root, "deterministic", vec![]);
    agent.ctx.guidance.set(everything());
    let query = crate::tools::guidance::GuidanceQuery;
    let cancel = piton_source::process::Cancel::new();
    let whole = query.run(&agent.ctx, &json!({"name": "TemporalReconstruction"}), &cancel).await.content;
    assert!(whole.contains("TemporalReconstruction.sources") && !whole.contains("://"), "{whole}");
    let sources = query.run(&agent.ctx, &json!({"name": "TemporalReconstruction.sources"}), &cancel).await.content;
    assert!(sources.contains("https://alextardif.com/TAA.html"), "{sources}");
}

/// The real requests of a task, its handoff, another subject and unrelated
/// work. The mock gives the choice of the model.
#[tokio::test]
async fn requests_follow_the_role_and_the_subject() {
    let root = empty_project("rt-flow");
    let spec = "export anchor Street:\n    description: A real-time street scene in the rain at night.\n    reflection: The reflection of the sign changes without a jump during a turn, and a person who walks past leaves no trail.\n";
    let steps = vec![
        choose(&["ReflectionsAndTransparency", "TemporalReconstruction"]),
        Mock::tool("a1", "edit", write("spec/app.pi", spec)),
        Mock::tool("a2", "begin_implementation", json!({})),
        Mock::tool("i1", "edit", write("src/main.rs", "// piton: Street\nfn main() {}\n")),
        Mock::done("Done."),
        Mock::text("Reported."),
        choose(&["MultiplayerState"]),
        Mock::text("Noted."),
        choose(&[]),
        Mock::text("Noted."),
    ];
    let (mut agent, mock) = asking(&root, "auto", steps);
    let _ = run(&mut agent, "In the real-time street scene the wet asphalt loses the sign as I turn, and its reflection leaves a trail.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    dump_requests("rt-flow", &agent, &requests);
    for role in ["author", "implementer"] {
        let request = requests.iter().skip(1).find(|r| role_of(r) == role).unwrap_or_else(|| panic!("no {role}"));
        let d = delivered(request);
        for title in ["Real Time Scenes", "Reflections And Transparency", "Temporal Reconstruction"] {
            assert_eq!(d.entries.iter().filter(|e| *e == title).count(), 1, "{role} {title}: {:?}", d.entries);
        }
        assert!(!d.entries.iter().any(|e| e == "Game Rules And Feel" || e == "Foliage"), "{role}: {:?}", d.entries);
        let text = format!("{}{}", request.system, request_text(request));
        assert_eq!(text.contains("Start from the resolved declarations, the code and the smallest scene"), role == "implementer", "{role}");
        assert_eq!(text.contains("State the decisive scene or action of the player"), role == "author", "{role}");
        assert!(!text.contains("gpuopen.com"), "{role}: a prompt holds no address");
    }

    // Another subject brings its own concern. The conversation holds the
    // shared entry, so it does not come again.
    let _ = run(&mut agent, "Design a multiplayer mode: two players on separate machines drive through the street, the headless match server owns each hit, and a rollback never counts one twice.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert!(discoveries(&requests) >= 2, "another subject asks again");
    let last = last_user(requests.last().unwrap());
    assert!(last.contains("## Multiplayer State"), "{last}");
    assert!(!last.contains("## Temporal Reconstruction") && !last.contains("## Reflections And Transparency") && !last.contains("## Real Time Scenes"), "{last}");

    // Unrelated work in the same project gets nothing of it.
    let _ = run(&mut agent, "Write a separate declaration for the billing form of the account website, with the address, the tax number, the validation of each field, and the receipt that it sends.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    let last = last_user(requests.last().unwrap());
    for title in ["Multiplayer State", "Temporal Reconstruction", "Real Time Scenes", "Game Rules And Feel"] {
        assert!(!last.contains(&format!("## {title}")), "{title}: {last}");
    }
}

/// A resumed task keeps its choice and asks nothing.
#[tokio::test]
async fn a_resumed_task_keeps_its_concern() {
    let root = empty_project("rt-resume");
    let (mut agent, _) = asking(&root, "auto", vec![choose(&["DistanceFields"]), Mock::text("Noted.")]);
    let path = crate::continuation_tests::record(&mut agent, &root);
    let _ = run(&mut agent, "My SDF terrain in the real-time scene has holes at the brick boundaries when I move along them.", Answer::Once).await;
    let (mut resumed, mock) = asking(&root, "auto", vec![Mock::text("Noted.")]);
    resumed.resume(crate::session::load(&path).unwrap());
    let _ = run(&mut resumed, "Continue.", Answer::Once).await;
    let requests = mock.requests.lock().unwrap().clone();
    assert_eq!(discoveries(&requests), 0);
    let text = format!("{}{}", requests[0].system, request_text(&requests[0]));
    assert_eq!((text.matches("## Distance Fields").count(), text.matches("## Real Time Scenes").count()), (1, 1));
}
