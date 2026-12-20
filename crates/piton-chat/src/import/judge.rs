//! The small decision model, and the texts that it sorts for an import.
//!
//! piton: DecisionModel
//! piton: ImportJudge
//!
//! The harness finds the texts, and the model answers two questions about
//! each one. It uses the API of TypeSafe, which a local Kev server also has.

use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use futures::StreamExt;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::provider::BoxFuture;

/// How sure the model must be before a text leaves the list.
const SURE: f64 = 0.9;
/// The most requests at one time.
const PARALLEL: usize = 8;
/// The most texts that one adoption sends.
const MOST: usize = 300;
/// The time for all texts of one adoption.
const PATIENCE: Duration = Duration::from_secs(60);
/// The passages that each text is compared with, and their size in words.
const NEAR: usize = 5;
const LENGTH: usize = 80;

pub const HOSTED: &str = "https://api.typesafe.ai";
pub const OPENROUTER: &str = "https://openrouter.ai/api";
/// The name of its key in the credential store.
pub const CREDENTIAL: &str = "import-judge";

// piton: DecisionModel.configuration
/// The `[judge]` table of the user file. A project file cannot have it.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct JudgeConfig {
    /// The address of the server. Without it there is no judge.
    pub url: Option<String>,
    pub model: Option<String>,
    /// The environment variable with the key.
    pub api_key_env: Option<String>,
}

impl JudgeConfig {
    /// The address without the slash at its end, or `None` when it is off.
    pub fn address(&self) -> Option<String> {
        self.url.as_deref().map(|u| u.trim().trim_end_matches('/').to_string()).filter(|u| !u.is_empty())
    }

    /// True for a service that needs a key.
    pub fn hosted(&self) -> bool {
        matches!(self.address().as_deref(), Some(HOSTED | OPENROUTER))
    }

    /// The variable with the key. A hosted service has a usual one.
    pub fn key_env(&self) -> Option<String> {
        self.api_key_env.clone().or_else(|| match self.address().as_deref() {
            Some(HOSTED) => Some("TYPESAFE_API_KEY".into()),
            Some(OPENROUTER) => Some("OPENROUTER_API_KEY".into()),
            _ => None,
        })
    }

    /// The entry for the credential store. It binds the key to the address.
    pub fn credential(&self) -> crate::config::ProviderConfig {
        crate::config::ProviderConfig { protocol: "judge".into(), base_url: self.address().unwrap_or_default(), api_key_env: self.key_env().unwrap_or_default(), headers: Default::default(), kind: None }
    }

    /// The key and its source. `store` is the store that the user chose.
    pub fn key(&self, store: Option<crate::credentials::Store>) -> Option<crate::credentials::Resolved> {
        self.address()?;
        crate::credentials::resolve(CREDENTIAL, &self.credential(), store)
    }

    pub fn judge(&self, store: Option<crate::credentials::Store>) -> Option<Judge> {
        let url = self.address()?;
        let usual = if url == OPENROUTER { "~typesafe/jev-latest" } else { "jev-latest" };
        Some(Judge { model: self.model.clone().unwrap_or_else(|| usual.into()), key: self.key(store).map(|k| k.key), url })
    }
}

#[derive(Debug, Clone)]
pub struct Judge {
    pub url: String,
    pub model: String,
    key: Option<String>,
}

/// A text that no declaration has, with its place and its line of code.
#[derive(Debug, Clone, PartialEq)]
pub struct Candidate {
    /// The place and the text, as the author reads them.
    pub shown: String,
    pub text: String,
    pub code: String,
    /// A value is no text, so the model gets no question about it.
    pub number: bool,
}

/// What the model did with the list.
#[derive(Debug, Default)]
pub struct Sorted {
    pub missing: Vec<String>,
    /// The texts that left the list, each with the reason.
    pub removed: Vec<String>,
    /// Why nothing, or not all, was sorted.
    pub failure: Option<String>,
}

/// The probability that a person reads the text, and that the specification
/// has it.
pub struct Answers {
    pub read: f64,
    pub said: f64,
}

/// One part of a declaration, with its words.
struct Passage {
    shown: String,
    low: String,
    words: BTreeSet<String>,
}

/// The specification in short passages, to find the nearest ones to a text.
pub struct Passages {
    all: Vec<Passage>,
    /// The number of passages that have each word.
    common: HashMap<String, usize>,
}

fn words(text: &str) -> BTreeSet<String> {
    text.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.chars().count() > 2).map(str::to_string).collect()
}

impl Passages {
    /// Takes the name and the resolved text of each declaration.
    pub fn new(declarations: &[(String, String)]) -> Passages {
        let mut out = Passages { all: Vec::new(), common: HashMap::new() };
        for (name, text) in declarations {
            let text = text.replace("\\n", " ").replace("\\\"", "\"");
            let parts: Vec<&str> = text.split_whitespace().collect();
            let mut start = 0;
            while start < parts.len() {
                let part = parts[start..(start + LENGTH).min(parts.len())].join(" ");
                let passage = Passage { low: part.to_lowercase(), words: words(&part), shown: format!("{name}: {part}") };
                for word in &passage.words {
                    *out.common.entry(word.clone()).or_default() += 1;
                }
                out.all.push(passage);
                if start + LENGTH >= parts.len() {
                    break;
                }
                // Two passages overlap, so no sentence is cut in both.
                start += LENGTH / 2;
            }
        }
        out
    }

    // piton: ImportJudge.questions
    fn near(&self, candidate: &Candidate) -> Vec<String> {
        let rare = |word: &String| self.common.get(word).map_or(0.0, |n| (1.0 + self.all.len() as f64 / *n as f64).ln());
        let phrase = candidate.text.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
        let (text, code) = (words(&candidate.text), words(&candidate.code));
        let mut ranked: Vec<(u8, f64, &Passage)> = self.all.iter().map(|p| {
            // A literal in the specification stands between backticks.
            let exact = if p.low.contains(&format!("`{phrase}`")) { 2 } else { u8::from(holds(&p.low, &phrase)) };
            // The code gives the context. The text itself counts more.
            let shared = |from: &BTreeSet<String>| from.intersection(&p.words).map(rare).sum::<f64>();
            (exact, shared(&text) + shared(&code) / 4.0, p)
        }).filter(|(exact, score, _)| *exact > 0 || *score > 0.0).collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.total_cmp(&a.1)));
        ranked.into_iter().take(NEAR).map(|(.., p)| p.shown.clone()).collect()
    }
}

/// Removes what looks like a secret from each text of a value.
fn clean(value: &mut Value) {
    match value {
        Value::String(text) => *text = crate::secrets::redact(text, &[]),
        Value::Array(items) => items.iter_mut().for_each(clean),
        Value::Object(map) => map.values_mut().for_each(clean),
        _ => {}
    }
}

/// Whether the phrase stands in the text as whole words.
fn holds(text: &str, phrase: &str) -> bool {
    let edge = |c: Option<char>| !c.is_some_and(char::is_alphanumeric);
    !phrase.is_empty() && text.match_indices(phrase).any(|(at, _)| edge(text[..at].chars().next_back()) && edge(text[at + phrase.len()..].chars().next()))
}

impl Judge {
    /// Sends questions about a state, and gives the whole answer. What looks
    /// like a secret does not leave this computer.
    // piton: DecisionModel.configuration
    pub(crate) async fn post(&self, client: &reqwest::Client, mut state: Value, questions: Value) -> Result<Value, String> {
        clean(&mut state);
        let mut questions = questions;
        clean(&mut questions);
        let mut request = client.post(format!("{}/v1/systemone", self.url)).json(&json!({"model": self.model, "state": state, "questions": questions}));
        if let Some(key) = &self.key {
            request = request.bearer_auth(key);
        }
        let response = request.send().await.map_err(|e| e.without_url().to_string())?;
        let status = response.status();
        if !status.is_success() {
            return Err(format!("the server answered {status}"));
        }
        response.json().await.map_err(|e| e.without_url().to_string())
    }

    /// Asks both questions about one text.
    pub async fn ask(&self, client: &reqwest::Client, candidate: &Candidate, passages: &Passages) -> Result<Answers, String> {
        let near = passages.near(candidate);
        let mut questions = json!({"read": {"type": "noul", "instructions": "`text` is a string in the source code `code` of an application. Does a person who uses the running application see `text` on the screen or hear it from a screen reader? Labels, messages, headings, hints and error messages for the user count. Style class names, identifiers, keys, paths, formats, log output and texts for developers do not count."}});
        if !near.is_empty() {
            questions["said"] = json!({"type": "noul", "instructions": "Does `specification` state the same message or the same behaviour that `text` in `code` gives, also in other words? A specification that only names the same subject does not state it."});
        }
        let value = self.post(client, json!({"text": candidate.text, "code": candidate.code, "specification": near}), questions).await?;
        let answer = |name: &str| value["answers"][name]["noul"].as_f64().filter(|p| (0.0..=1.0).contains(p));
        Ok(Answers { read: answer("read").ok_or("the answer has no probability")?, said: if near.is_empty() { 0.0 } else { answer("said").ok_or("the answer has no probability")? } })
    }

    /// Asks about a text that is of no project. Gives a line for the user.
    pub async fn test(&self) -> Result<String, String> {
        let candidate = Candidate { shown: String::new(), text: "Save changes".into(), code: "<button>Save changes</button>".into(), number: false };
        let start = std::time::Instant::now();
        let answers = self.ask(&Judge::client()?, &candidate, &Passages::new(&[])).await?;
        Ok(format!("{} at {} answers in {} ms, and its test answer is {}.", self.model, self.url, start.elapsed().as_millis(), if answers.read > 0.5 { "right" } else { "wrong, so check the model" }))
    }

    pub fn client() -> Result<reqwest::Client, String> {
        reqwest::Client::builder().connect_timeout(Duration::from_secs(5)).timeout(Duration::from_secs(20)).redirect(reqwest::redirect::Policy::none()).user_agent(concat!("piton-chat/", env!("CARGO_PKG_VERSION"))).build().map_err(|e| e.to_string())
    }

    /// Sorts the texts. A text without a sure answer stays in the list.
    // piton: ImportJudge.use
    pub async fn sort(&self, candidates: Vec<Candidate>, declarations: &[(String, String)]) -> Sorted {
        let mut out = Sorted::default();
        let client = match Judge::client() {
            Ok(client) => client,
            Err(why) => return Sorted { missing: candidates.into_iter().map(|c| c.shown).collect(), failure: Some(why), ..out },
        };
        let passages = Passages::new(declarations);
        let mut answers: Vec<Option<Answers>> = candidates.iter().map(|_| None).collect();
        let mut requests: Vec<BoxFuture<'_, (usize, Result<Answers, String>)>> = Vec::new();
        for (at, candidate) in candidates.iter().enumerate().filter(|(_, c)| !c.number).take(MOST) {
            let (client, passages) = (&client, &passages);
            requests.push(Box::pin(async move { (at, self.ask(client, candidate, passages).await) }));
        }
        let mut asked = futures::stream::iter(requests).buffer_unordered(PARALLEL);
        let end = tokio::time::Instant::now() + PATIENCE;
        loop {
            match tokio::time::timeout_at(end, asked.next()).await {
                Ok(Some((at, Ok(answer)))) => answers[at] = Some(answer),
                Ok(Some((_, Err(why)))) => {
                    out.failure = Some(why);
                    break;
                }
                Ok(None) => break,
                Err(_) => {
                    out.failure = Some("it took too long".into());
                    break;
                }
            }
        }
        drop(asked);
        for (candidate, answer) in candidates.into_iter().zip(answers) {
            match answer {
                Some(a) if a.read <= 1.0 - SURE => out.removed.push(format!("{} (no person reads it)", candidate.shown)),
                Some(a) if a.said >= SURE => out.removed.push(format!("{} (the specification says it in other words)", candidate.shown)),
                _ => out.missing.push(candidate.shown),
            }
        }
        out
    }
}

impl Sorted {
    /// What the author reads about the work of the model.
    pub fn account(&self) -> String {
        let mut out = String::new();
        if !self.removed.is_empty() {
            out.push_str(&format!("\nThe decision model took these from the list. Add one when it is wrong:\n- {}\n", self.removed.join("\n- ")));
        }
        if let Some(why) = &self.failure {
            out.push_str(&format!("\nThe decision model did not sort the whole list: {why}.\n"));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    /// A server that judges by words in the text. It answers `status`.
    async fn server(status: &'static str) -> Judge {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                tokio::spawn(async move {
                    let mut held = Vec::new();
                    let body = loop {
                        let mut part = [0; 4096];
                        let count = stream.read(&mut part).await.unwrap_or(0);
                        held.extend_from_slice(&part[..count]);
                        let text = String::from_utf8_lossy(&held).into_owned();
                        if let Some((_, body)) = text.split_once("\r\n\r\n") {
                            if let Ok(body) = serde_json::from_str::<Value>(body) {
                                break body;
                            }
                        }
                        if count == 0 {
                            return;
                        }
                    };
                    let text = body["state"]["text"].as_str().unwrap_or("").to_string();
                    let mut answers = json!({"read": {"type": "noul", "noul": if text.contains("flex") { 0.02 } else { 0.97 }}});
                    if !body["questions"]["said"].is_null() {
                        answers["said"] = json!({"type": "noul", "noul": if text.contains("late") { 0.95 } else { 0.6 }});
                    }
                    let out = json!({"answers": answers}).to_string();
                    let _ = stream.write_all(format!("HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{out}", out.len()).as_bytes()).await;
                });
            }
        });
        JudgeConfig { url: Some(url), ..Default::default() }.judge(None).unwrap()
    }

    fn candidate(text: &str) -> Candidate {
        Candidate { shown: format!("a.ts:1 {text}"), text: text.into(), code: format!("show('{text}')"), number: text.parse::<u32>().is_ok() }
    }

    // piton: ImportJudge.use
    #[tokio::test]
    async fn only_a_sure_answer_takes_a_text_away_and_it_stays_visible() {
        let judge = server("200 OK").await;
        let declarations = vec![("Cancellation".to_string(), "An order that waits too long cannot be cancelled.".to_string())];
        let texts = ["flex items-center", "Order is too late", "Order is gone", "90"];
        let sorted = judge.sort(texts.iter().map(|t| candidate(t)).collect(), &declarations).await;
        assert_eq!(sorted.missing, ["a.ts:1 Order is gone", "a.ts:1 90"]);
        assert_eq!(sorted.removed, ["a.ts:1 flex items-center (no person reads it)", "a.ts:1 Order is too late (the specification says it in other words)"]);
        assert!(sorted.failure.is_none() && sorted.account().contains("flex items-center"));
    }

    // piton: ImportJudge.questions
    #[test]
    fn the_nearest_passages_have_the_text_in_a_long_specification() {
        let filler = "The note of a person shows an error when the update could not be saved. ".repeat(40);
        let mut declarations: Vec<(String, String)> = (0..20).map(|n| (format!("Other{n}"), filler.clone())).collect();
        declarations.push(("Sidebar".into(), format!("{filler} The control `Sort` orders the directories, and a full shelf shows a warning. {filler}")));
        let passages = Passages::new(&declarations);
        assert!(passages.near(&candidate("Sort"))[0].contains("`Sort`"));
        assert!(passages.near(&candidate("The shelf is full"))[0].contains("full shelf"), "a rare word counts more than many common words");
        assert!(passages.near(&candidate("Zebra")).iter().all(|p| !p.contains("Sidebar")));
    }

    // piton: ImportJudge.absence
    #[tokio::test]
    async fn a_failure_leaves_the_whole_list() {
        let judge = server("500 Internal Server Error").await;
        let sorted = judge.sort(vec![candidate("flex items-center"), candidate("Order is gone")], &[]).await;
        assert_eq!((sorted.missing.len(), sorted.removed.len()), (2, 0));
        assert!(sorted.account().contains("did not sort the whole list: the server answered 500"), "{}", sorted.account());
    }

    // piton: DecisionModel.configuration
    #[test]
    fn the_judge_is_off_without_an_address_and_a_project_cannot_set_it() {
        assert!(JudgeConfig::default().judge(None).is_none());
        assert_eq!(JudgeConfig { url: Some(format!("{HOSTED}/")), ..Default::default() }.key_env().as_deref(), Some("TYPESAFE_API_KEY"));
        let routed = JudgeConfig { url: Some(OPENROUTER.into()), ..Default::default() };
        assert_eq!((routed.key_env().as_deref(), routed.judge(None).unwrap().model.as_str()), (Some("OPENROUTER_API_KEY"), "~typesafe/jev-latest"));
        assert_eq!(JudgeConfig { url: Some("http://localhost:8000".into()), ..Default::default() }.key_env(), None, "a key never goes to another address by itself");
        assert!(toml::from_str::<crate::config::ProjectFile>("[judge]\nurl = 'http://example.com'").is_err());
    }
}
