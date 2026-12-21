//! The comparison of requests with the specification in whole turns.
//!
//! piton: RequestCoverage
//!
//! A local server stands for the decision model. It says that the
//! specification states a requirement when it has the last word of it.

use std::path::Path;
use std::sync::{Arc, Mutex};

use serde_json::{json, Map, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::agent::{Agent, AgentEvent, TurnEnd};
use crate::expertise_tests::asking;
use crate::import::judge::JudgeConfig;
use crate::knowledge_tests::{empty_project, role_of};
use crate::permissions::Answer;
use crate::provider::mock::{Mock, Step};
use crate::renewal_tests::write;
use crate::tests::{results, run};

const SPEC: &str = "export anchor Export:\n    description: The export of a drawing as svg.\n";
const FULL: &str = "export anchor Export:\n    description: The export of a drawing as svg, also offline.\n";
const REQUEST: &str = "Export the drawing as svg. It must work offline.";

/// The server and the bodies that it got.
async fn server(status: &'static str) -> (String, Arc<Mutex<Vec<Value>>>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let bodies = Arc::new(Mutex::new(Vec::new()));
    let held = bodies.clone();
    tokio::spawn(async move {
        while let Ok((mut stream, _)) = listener.accept().await {
            let mut got = Vec::new();
            let body: Value = loop {
                let mut part = [0; 4096];
                let count = stream.read(&mut part).await.unwrap_or(0);
                got.extend_from_slice(&part[..count]);
                let text = String::from_utf8_lossy(&got).into_owned();
                if let Some(body) = text.split_once("\r\n\r\n").and_then(|(_, b)| serde_json::from_str(b).ok()) {
                    break body;
                }
                if count == 0 {
                    break Value::Null;
                }
            };
            let specification = body["state"]["specification"].as_str().unwrap_or("").to_lowercase();
            let mut answers = Map::new();
            let treats = !body["state"]["specification"].is_null();
            for (id, question) in body["questions"].as_object().into_iter().flatten() {
                let text = question["instructions"]["requirement"].as_str().unwrap_or("").to_lowercase();
                let word = text.trim_end_matches('.').rsplit(' ').next().unwrap_or("").to_string();
                let stated = f64::from(u8::from(specification.contains(&word)));
                let probabilities = if treats { json!({"states": stated, "partly": 0.0, "contradicts": 0.0, "missing": 1.0 - stated}) } else { json!({"software": if text.contains("commit") { 0.02 } else { 0.9 }}) };
                answers.insert(id.clone(), json!({"type": "choice", "probabilities": probabilities}));
            }
            held.lock().unwrap().push(body);
            let out = json!({"answers": answers, "usage": {"cost": 0.001}}).to_string();
            let _ = stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}", out.len()).as_bytes()).await;
        }
    });
    (url, bodies)
}

fn agent(root: &Path, url: &str, steps: Vec<Step>) -> (Agent, Arc<Mock>) {
    std::fs::write(root.join("spec/index.pi"), "from ./app export *\n").unwrap();
    std::fs::write(root.join("spec/app.pi"), "// empty\n").unwrap();
    let (agent, mock) = asking(root, "deterministic", steps);
    *agent.ctx.import.judge.lock().unwrap() = JudgeConfig { url: Some(url.into()), ..Default::default() }.judge(None);
    (agent, mock)
}

fn read(id: &str) -> Step {
    Mock::tool(id, "read", json!({"path": "spec/app.pi"}))
}

fn notices(events: &[AgentEvent]) -> String {
    events.iter().filter_map(|e| if let AgentEvent::Notice(t) = e { Some(t.clone()) } else { None }).collect::<Vec<_>>().join("\n")
}

// piton: RequestCoverage.moment
/// In spec-only mode the turn goes on once with the list, and the user sees
/// the list too. The next turn does not compare the same message again.
#[tokio::test]
async fn a_turn_goes_on_once_for_a_missing_requirement() {
    let (url, bodies) = server("200 OK").await;
    let root = empty_project("coverage-turn");
    let steps = vec![Mock::text("What do you need?"), read("r"), Mock::tool("e", "edit", write("spec/app.pi", SPEC)), Mock::text("Written."), Mock::text("I leave offline out, because it is free."), read("r2"), Mock::tool("e2", "edit", write("spec/app.pi", FULL)), Mock::text("Written.")];
    let (mut agent, mock) = agent(&root, &url, steps);
    agent.set_spec_only(true).unwrap();
    run(&mut agent, &format!("{REQUEST} Do not commit. My token is sk-ant-api03-abcdefghijklmnopqrstuv"), Answer::Once).await;
    assert!(bodies.lock().unwrap().is_empty(), "the specification did not change");
    let (end, events) = run(&mut agent, "Begin now", Answer::Once).await;
    assert_eq!(end, TurnEnd::Done);
    let last = mock.requests.lock().unwrap().last().unwrap().messages.last().unwrap().text();
    assert!(last.contains("- missing: \"It must work offline.\"") && last.contains("The model can be wrong"), "{last}");
    assert!(!last.contains("commit") && !last.contains("drawing as svg"), "{last}");
    assert!(notices(&events).contains("It must work offline."), "{}", notices(&events));
    let sent = json!(*bodies.lock().unwrap()).to_string();
    assert!(sent.contains("My token is"), "{sent}");
    assert!(!sent.contains("abcdefghijklmnop") && !sent.contains("Begin now"), "{sent}");
    let (_, events) = run(&mut agent, "also offline please, as I said", Answer::Once).await;
    assert!(!notices(&events).contains("It must work"), "{}", notices(&events));
}

// piton: RequestCoverage.result
/// A handoff with a gap comes back once. The next call goes on, also when
/// the author changed nothing.
#[tokio::test]
async fn a_handoff_comes_back_only_once() {
    let (url, bodies) = server("200 OK").await;
    let root = empty_project("coverage-handoff");
    let begin = |id: &str| Mock::tool(id, "begin_implementation", json!({"constraints": []}));
    let steps = vec![read("r"), Mock::tool("e", "edit", write("spec/app.pi", SPEC)), begin("h1"), begin("h2"), Mock::tool("c", "edit", write("src/a.rs", "// piton: Export\n")), Mock::done("Built."), Mock::text("Reported.")];
    let (mut agent, mock) = agent(&root, &url, steps);
    run(&mut agent, REQUEST, Answer::Once).await;
    let refused: Vec<String> = results(&agent).into_iter().map(|(t, _)| t).filter(|t| t.contains("Handoff refused")).collect();
    assert!(refused.len() == 1 && refused[0].contains("only once") && refused[0].contains("It must work offline."), "{refused:?}");
    assert!(mock.requests.lock().unwrap().iter().any(|r| role_of(r) == "implementer"));
    assert_eq!(bodies.lock().unwrap().len(), 2, "one comparison has two requests");
}

// piton: DecisionModel.authority
/// A failure and an absent model leave the turn as it is.
#[tokio::test]
async fn a_failure_stops_nothing() {
    for (name, on) in [("fails", true), ("off", false)] {
        let (url, bodies) = server("500 Internal Server Error").await;
        let root = empty_project(&format!("coverage-{name}"));
        let (mut agent, mock) = agent(&root, &url, vec![read("r"), Mock::tool("e", "edit", write("spec/app.pi", SPEC)), Mock::text("Written.")]);
        agent.set_spec_only(true).unwrap();
        if !on {
            *agent.ctx.import.judge.lock().unwrap() = None;
        }
        let (end, events) = run(&mut agent, REQUEST, Answer::Once).await;
        assert_eq!((end, mock.requests.lock().unwrap().len(), !bodies.lock().unwrap().is_empty()), (TurnEnd::Done, 3, on));
        assert_eq!(notices(&events).contains("The decision model did not compare your request"), on, "{}", notices(&events));
    }
}
