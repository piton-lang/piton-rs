//! The comparison of strategies with a mock model: what each request holds,
//! what the author gets, and when there is no comparison.
//!
//! piton: StrategyComparison

use serde_json::json;

use super::*;
use crate::expertise_tests::asking;
use crate::knowledge_tests::empty_project;
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::tests::{request_text, run};

const ASK: &str = "Add a search field that finds recipes by their name and their ingredients.";

fn defined() -> String {
    let one = |n: &str| json!({"name": format!("Way {n}"), "approach": format!("APPROACH-{n} puts the search there."), "gains": format!("gain {n}"), "costs": format!("cost {n}")});
    json!({"kind": "solution", "doubts": ["DOUBT: ingredients have no names yet"], "strategies": [one("A"), one("B"), one("C")]}).to_string()
}

fn judged() -> String {
    json!({"best": 2, "why": "WHY-B fits.", "against": [{"strategy": 1, "why": "AGAINST-A"}, {"strategy": 3, "why": "AGAINST-C"}], "adopt": ["the label of C"], "question": ""}).to_string()
}

/// Runs one message and gives the requests and the notices.
async fn turn(name: &str, mode: &str, text: &str, steps: Vec<Step>) -> (Vec<crate::provider::Request>, Vec<String>, crate::agent::Agent) {
    let (mut agent, mock) = asking(&empty_project(name), mode, steps);
    agent.config.harness.strategies = true;
    let (_, events) = run(&mut agent, text, Answer::Once).await;
    let notices = events.into_iter().filter_map(|e| if let crate::agent::AgentEvent::Notice(text) = e { Some(text) } else { None }).collect();
    let requests = mock.requests.lock().unwrap().clone();
    (requests, notices, agent)
}

#[tokio::test]
async fn one_call_defines_three_and_another_one_judges() {
    let (requests, notices, agent) = turn("strat-flow", "deterministic", ASK, vec![Mock::text(&defined()), Mock::text(&judged()), Mock::text("I follow way B.")]).await;
    assert_eq!(requests.len(), 3);
    let (first, second, author) = (&requests[0], &requests[1], &requests[2]);
    assert!(first.system.contains("Define exactly three") && first.tools.is_empty() && request_text(first).contains("finds recipes by their name"));
    // The judge is a separate context with all three.
    assert!(second.system.contains("You judge three strategies") && second.tools.is_empty() && second.messages.len() == 1);
    for text in ["APPROACH-A", "APPROACH-B", "APPROACH-C", "DOUBT"] {
        assert!(request_text(second).contains(text), "{text}");
    }
    let text = request_text(author);
    for part in ["Chosen: Way B", "WHY-B", "the label of C", "AGAINST-A", "AGAINST-C", "DOUBT"] {
        assert!(text.contains(part), "{part}: {text}");
    }
    assert!(notices.iter().any(|n| n.starts_with("Strategy: Way B.") && n.contains("Not chosen: Way A")), "{notices:?}");
    let roles: Vec<String> = agent.ledger.by_role().into_iter().map(|(r, _)| r.to_string()).collect();
    assert!(["strategies", "strategy assessment"].iter().all(|r| roles.iter().any(|x| x == r)), "{roles:?}");
}

#[tokio::test]
async fn a_message_without_a_choice_gets_none() {
    // The first call says it when no discovery did.
    let other = r#"{"kind": "other", "strategies": []}"#;
    let (requests, notices, _) = turn("strat-other", "deterministic", "What does the recipe page show now?", vec![Mock::text(other), Mock::text("This.")]).await;
    assert_eq!((requests.len(), notices.len()), (2, 0), "{notices:?}");
    assert!(!request_text(&requests[1]).contains(COMPARED));
    // The discovery says it, so no further call is necessary.
    let found = r#"{"kind": "other", "primary": [], "supporting": []}"#;
    let (requests, _, _) = turn("strat-known", "auto", "What does the recipe page show now?", vec![Mock::text(found), Mock::text("This.")]).await;
    assert!(requests.iter().all(|r| !r.system.contains("Define exactly three")), "{}", requests.len());
    // The switch of the profile turns it off.
    let (mut agent, mock) = asking(&empty_project("strat-off"), "deterministic", vec![Mock::text("Done.")]);
    let _ = run(&mut agent, ASK, Answer::Once).await;
    assert_eq!(mock.requests.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn a_wrong_answer_is_asked_again_and_never_stops_the_work() {
    let two = json!({"kind": "solution", "strategies": [{"name": "A", "approach": "a", "gains": "g", "costs": "c"}, {"name": "B", "approach": "b", "gains": "g", "costs": "c"}]}).to_string();
    let (requests, notices, _) = turn("strat-again", "deterministic", ASK, vec![Mock::text(&two), Mock::text(&defined()), Mock::text(&judged()), Mock::text("Done.")]).await;
    assert_eq!(requests.len(), 4);
    assert!(request_text(&requests[1]).contains("there are 2 strategies, not 3"));
    assert!(notices[0].starts_with("Strategy: Way B."), "{notices:?}");
    let (requests, notices, _) = turn("strat-fail", "deterministic", ASK, vec![Mock::text("no"), Mock::text("no"), Mock::text("Done.")]).await;
    assert_eq!(requests.len(), 3);
    assert!(!request_text(&requests[2]).contains(COMPARED));
    assert!(notices[0].starts_with("No strategies were compared"), "{notices:?}");
}

#[test]
fn an_answer_is_data_with_bounds() {
    let same = defined().replace("APPROACH-C", "APPROACH-A").replace("Way C", "Way A");
    assert!(definition(&same).unwrap_err().contains("the same"));
    assert!(definition(r#"{"strategies": []}"#).is_err());
    assert!(assessment(&judged().replace("\"best\":2", "\"best\":4")).is_err());
    assert!(assessment(&judged().replace("AGAINST-A", "")).unwrap_err().contains("no reason"));
    let found = assessment(&judged()).unwrap();
    assert_eq!((found.best, found.question), (1, None));
}
