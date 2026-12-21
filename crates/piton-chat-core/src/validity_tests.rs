//! The work on a specification ends only when the specification builds. The
//! scripted provider plays the author. No test uses the network or a model.
// piton: Chat.specificationFirst.validity

use std::path::PathBuf;

use serde_json::json;

use crate::agent::{AgentEvent, TurnEnd};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::tests::{request_text, run, spec_agent, spec_project};

pub(crate) const CONFIG: &str = "use @piton/config\nuse @piton/belay\n\nfrom @piton/belay import ClaudeCodeAdapter\n\nexport piton-config Config:\n    root: ./spec\n\n    plugins:\n        - {Belay}\n\nbelay-config Belay:\n    codeRoot: ./src\n\n    adapters:\n        - {ClaudeCodeAdapter}\n";

/// A project with the Belay plugin. View refers to Theme, and Theme can
/// become abstract. Only the plugin reports that reference.
fn themed(name: &str, theme: &str) -> PathBuf {
    let root = spec_project(name);
    std::fs::write(root.join("piton.config.pi"), CONFIG).unwrap();
    std::fs::write(root.join("spec/index.pi"), "from ./Theme export Theme\nfrom ./View export View\n").unwrap();
    std::fs::write(root.join("spec/Theme.pi"), format!("export {theme} Theme:\n    description: The look of the window.\n")).unwrap();
    std::fs::write(root.join("spec/View.pi"), "from ./Theme import Theme\n\nexport anchor View:\n    description: The window, in the colours of @{Theme}.\n").unwrap();
    root
}

fn edit(id: &str, path: &str, old: &str, new: &str) -> Step {
    Mock::tool(id, "edit", json!({"changes": [{"op": "replace", "path": path, "old": old, "new": new}]}))
}

fn read(id: &str, path: &str) -> Step {
    Mock::tool(id, "read", json!({"path": path}))
}

fn make_abstract() -> Vec<Step> {
    vec![read("a", "spec/Theme.pi"), edit("b", "spec/Theme.pi", "export anchor Theme", "export abstract anchor Theme")]
}

fn correct() -> Vec<Step> {
    vec![read("c", "spec/View.pi"), edit("d", "spec/View.pi", "in the colours of @{Theme}", "in the colours of the theme")]
}

fn statuses(events: &[AgentEvent]) -> String {
    events.iter().filter_map(|e| if let AgentEvent::Status(t) | AgentEvent::Notice(t) = e { Some(t.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

fn broken(root: &PathBuf) -> Vec<String> {
    piton_dev::tools::Tools::new(root).all_errors()
}

#[test]
fn the_errors_include_those_of_the_plugins() {
    let root = themed("validity-plugins", "abstract anchor");
    let errors = broken(&root);
    assert!(errors.iter().any(|e| e.starts_with("spec/View.pi:4:") && e.contains("unrepresentable-reference")), "{errors:?}");
    let text = piton_dev::tools::Tools::new(&root).call("piton_check", &json!({})).unwrap();
    assert!(text.contains("does not build") && text.contains("unrepresentable-reference"), "{text}");
    let sound = themed("validity-sound", "anchor");
    assert!(broken(&sound).is_empty(), "{:?}", broken(&sound));
}

/// The edit breaks another file, and the author stops. The turn goes on
/// until the specification builds, in both modes.
#[tokio::test]
async fn a_turn_does_not_end_while_the_specification_has_errors() {
    for only in [true, false] {
        let root = themed(&format!("validity-turn-{only}"), "anchor");
        let mut steps = make_abstract();
        steps.push(Mock::text("Done: the theme is abstract."));
        steps.extend(correct());
        steps.push(Mock::text("Done, and it builds."));
        steps.push(Mock::text("Only the specification changed."));
        let (mut agent, mock) = spec_agent(&root, steps);
        agent.set_spec_only(only).unwrap();
        let (end, events) = run(&mut agent, "Make the theme abstract.", Answer::Once).await;
        assert_eq!(end, TurnEnd::Done);
        assert!(broken(&root).is_empty(), "{:?}", broken(&root));
        let requests = mock.requests.lock().unwrap().clone();
        let after_edit = request_text(&requests[2]);
        assert!(after_edit.contains("Specification check: the specification has 1 error") && after_edit.contains("spec/View.pi:4:"), "the edit names the other file: {after_edit}");
        assert!(request_text(&requests[3]).contains("not finished until it has no errors"));
        assert!(statuses(&events).contains("does not build yet: 1 error left"), "{}", statuses(&events));
    }
}

/// An author that cannot correct the errors stops, and the user sees it.
#[tokio::test]
async fn a_turn_without_progress_stops_and_says_so() {
    let root = themed("validity-stuck", "anchor");
    let mut steps = make_abstract();
    steps.extend((0..8).map(|_| Mock::text("Done.")));
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.set_spec_only(true).unwrap();
    let (end, events) = run(&mut agent, "Make the theme abstract.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert_eq!(mock.requests.lock().unwrap().len(), 6, "two edits, the first end and three rounds");
    assert!(statuses(&events).contains("the specification does not build: it has 1 error, first spec/View.pi:4:"), "{}", statuses(&events));
}

/// The user only says that it does not build. The author has the errors
/// from the first request, and a question alone does not start the work.
#[tokio::test]
async fn the_author_knows_the_errors_without_a_paste() {
    let root = themed("validity-user", "abstract anchor");
    let mut steps = vec![Mock::text("It does not build."), Mock::tool("k", "piton_check", json!({}))];
    steps.extend(correct());
    steps.push(Mock::text("It builds now."));
    let (mut agent, mock) = spec_agent(&root, steps);
    agent.set_spec_only(true).unwrap();
    run(&mut agent, "What is the view?", Answer::Once).await;
    assert_eq!(mock.requests.lock().unwrap().len(), 1);
    assert!(request_text(&mock.requests.lock().unwrap()[0]).contains("The specification does not build. It has 1 error"));
    let (end, _) = run(&mut agent, "The spec doesn't build.", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    assert!(broken(&root).is_empty());
}
