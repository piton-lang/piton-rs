//! The brief of a request: what it means, what its specification must
//! settle, and what the harness learned for it.
//!
//! piton: RequestBrief
//!
//! The harness makes each request and reads each answer as data. This file
//! holds the forms and their rules. `agent/understand.rs` runs the steps.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::guidance::Library;
use crate::provider::{Block, Message, Role};

/// The start of the block that the author gets.
pub const BRIEFED: &str = "[Harness: the brief for this message.]";
/// The most topics of one request, and the most pages for each one.
// piton: TopicResearch.research
pub const TOPICS: usize = 2;
pub const SOURCES: usize = 4;
/// The most searches for one topic, and the most requests to the model.
pub const SEARCHES: usize = 4;
pub const STEPS: usize = 10;
/// The requests for one valid answer.
pub const TRIES: usize = 2;
/// The messages and the characters of the recent conversation.
const RECENT: usize = 6;
const EACH: usize = 1_500;
/// The most alternatives of an approach.
const ALTERNATIVES: usize = 3;
/// The bounds of one brief.
const PARTS: usize = 6;
const LINES: usize = 8;
/// The most findings on one topic.
const FINDINGS: usize = 12;
/// The entries that can answer a topic, and the characters of each one.
pub const CANDIDATES: usize = 4;
const ENTRY: usize = 8_000;
/// The most characters of the specification that the last check sees.
const SPECIFICATION: usize = 160_000;
/// The directory of the learned knowledge below the specification.
pub const PLACE: &str = "guidance/research";

/// What the harness does with a request before the author works.
// piton: RequestBrief.choice
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Choice {
    /// The model decides for each request what it needs.
    #[default]
    Auto,
    /// The same, but a topic is only looked up in the knowledge.
    NoResearch,
    /// The author starts from the message.
    Off,
}

impl Choice {
    /// Each choice with its value, its name and what it does.
    pub const ALL: [(Choice, &'static str, &'static str, &'static str); 3] = [
        (Choice::Auto, "auto", "Automatic", "an open request gets a brief and research; a clear one does not"),
        (Choice::NoResearch, "no-research", "Without web research", "the same, but it uses only what it knows already"),
        (Choice::Off, "off", "Write at once", "starts from your words; faster and cheaper"),
    ];

    pub fn parse(text: &str) -> Option<Choice> {
        Choice::ALL.iter().find(|c| c.1 == text).map(|c| c.0)
    }

    pub fn as_str(self) -> &'static str {
        Choice::ALL.iter().find(|c| c.0 == self).map_or("auto", |c| c.1)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub name: String,
    pub work: Vec<String>,
    pub method: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Topic {
    pub name: String,
    pub why: String,
    pub questions: Vec<String>,
}

/// The way that the brief recommends, where good ways differ.
// piton: RequestBrief.content
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Approach {
    pub choice: String,
    pub why: String,
    /// Each other way with the reason against it.
    pub alternatives: Vec<(String, String)>,
}

/// The valid answer of the request for a brief.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Brief {
    pub meaning: String,
    /// The decisions of the user, in their words.
    #[serde(default)]
    pub said: Vec<String>,
    pub parts: Vec<Part>,
    /// `None` when the request has no fork that matters.
    #[serde(default)]
    pub approach: Option<Approach>,
    pub knowledge: Vec<String>,
    pub assumptions: Vec<String>,
    pub offers: Vec<String>,
    pub question: Option<String>,
    pub topics: Vec<Topic>,
}

/// What the first request says about a message.
#[derive(Debug, Clone, PartialEq)]
pub enum Reading {
    /// The message asks for no specification and no change.
    Other,
    /// The message is small and says all that the work needs.
    Clear,
    Open(Brief),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub finding: String,
    pub consequence: String,
    /// The page that supports it. Empty for known knowledge.
    pub source: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Known,
    Partial,
    Unknown,
}

/// The valid answer of the research of one topic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Learned {
    pub status: Status,
    /// The entry that answers the topic or a part of it.
    pub entry: Option<String>,
    pub name: String,
    pub summary: String,
    pub words: Vec<String>,
    pub findings: Vec<Finding>,
    pub avoid: Vec<String>,
    pub judgements: Vec<String>,
}

impl Learned {
    /// The pages that support the findings, each one once.
    pub fn sources(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for source in self.findings.iter().map(|f| f.source.as_str()).filter(|s| !s.is_empty()) {
            if !out.contains(&source) {
                out.push(source);
            }
        }
        out
    }
}

/// One topic with its end: what was learned, or why nothing was.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Researched {
    pub topic: Topic,
    pub learned: Result<Learned, String>,
    /// The file that holds it, or why no file does.
    pub saved: Option<Result<String, String>>,
}

impl Researched {
    /// One line for the user.
    // piton: TopicResearch.interface
    pub fn line(&self) -> String {
        let name = &self.topic.name;
        let learned = match &self.learned {
            Err(why) => return format!("- {name}: not researched, so this is a judgement of the model ({why})"),
            Ok(learned) => learned,
        };
        let count = learned.sources().len();
        let sources = format!("{count} source{}", if count == 1 { "" } else { "s" });
        let entry = learned.entry.as_deref().unwrap_or("an entry");
        let what = match learned.status {
            Status::Known => return format!("- {name}: known from {entry}"),
            Status::Partial => format!("extends {entry} with {sources}"),
            Status::Unknown => format!("researched, {sources}"),
        };
        let place = match &self.saved {
            Some(Ok(file)) => format!(", kept in {file}"),
            Some(Err(why)) => format!(", not kept: {why}"),
            None => String::new(),
        };
        format!("- {name}: {what}{place}")
    }
}

/// The JSON object in the text of an answer.
pub fn object(text: &str) -> Result<Value, String> {
    let start = text.find('{').ok_or("the answer has no JSON object")?;
    let end = text.rfind('}').filter(|e| *e > start).ok_or("the answer has no whole JSON object")?;
    serde_json::from_str(&text[start..=end]).map_err(|e| format!("the answer is not JSON: {e}"))
}

/// The recent conversation, without the blocks of the harness.
pub fn recent(messages: &[Message]) -> String {
    let mut out: Vec<String> = Vec::new();
    for message in messages.iter().rev() {
        let own: Vec<&str> = message.content.iter().filter_map(|b| if let Block::Text { text } = b { Some(text.trim()) } else { None }).filter(|t| !t.is_empty() && !t.starts_with('[')).collect();
        if own.is_empty() {
            continue;
        }
        let text = own.join("\n");
        let short: String = text.chars().take(EACH).collect();
        let cut = if short.len() < text.len() { " (shortened)" } else { "" };
        out.push(format!("{}: {short}{cut}", if message.role == Role::User { "User" } else { "Agent" }));
        if out.len() == RECENT {
            break;
        }
    }
    out.reverse();
    if out.is_empty() { "none".into() } else { out.join("\n\n") }
}

fn clean(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn line(value: &Value, key: &str) -> String {
    clean(value.get(key).and_then(Value::as_str).unwrap_or(""))
}

fn lines(value: &Value, key: &str, most: usize) -> Vec<String> {
    let list = value.get(key).and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(clean).filter(|t| !t.is_empty()).take(most).collect()
}

fn items<'a>(value: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    value.get(key).and_then(Value::as_array).into_iter().flatten()
}

/// The words of a text in lower case, with one space around each.
fn plain(text: &str) -> String {
    let words: Vec<String> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
    format!(" {} ", words.join(" "))
}

/// True when a plain text holds these words in this order.
fn holds(spoken: &str, words: &str) -> bool {
    let words = plain(words);
    !words.trim().is_empty() && spoken.contains(&words)
}

/// The questions of a part that the words of the user call for. Each other
/// question goes to the offers.
// piton: RequestBrief.control
fn work(part: &Value, spoken: &str, offers: &mut Vec<String>) -> Vec<String> {
    let mut out = Vec::new();
    for item in items(part, "work") {
        let (question, adds) = (line(item, "question"), line(item, "adds"));
        if question.is_empty() {
            continue;
        }
        if adds.is_empty() && holds(spoken, &line(item, "words")) {
            out.push(question);
            continue;
        }
        let offer = if adds.is_empty() { question } else { adds };
        if !offers.iter().any(|o| plain(o) == plain(&offer)) {
            offers.push(offer);
        }
    }
    out.truncate(LINES);
    out
}

/// The approach of an answer. One without a reason or without an
/// alternative is no choice, so it is left out.
fn approach(value: &Value) -> Option<Approach> {
    let value = value.get("approach")?;
    let alternatives: Vec<(String, String)> = items(value, "alternatives").map(|a| (line(a, "name"), line(a, "why"))).filter(|(name, why)| !name.is_empty() && !why.is_empty()).take(ALTERNATIVES).collect();
    let (choice, why) = (line(value, "choice"), line(value, "why"));
    (!choice.is_empty() && !why.is_empty() && !alternatives.is_empty()).then_some(Approach { choice, why, alternatives })
}

/// Reads the answer of a request for a brief. `known` says whether a name
/// is in the knowledge, and `message` holds the words of the user.
// piton: RequestBrief.control
pub fn reading(text: &str, message: &str, known: impl Fn(&str) -> bool) -> Result<Reading, String> {
    let value = object(text)?;
    match line(&value, "kind").as_str() {
        "other" => return Ok(Reading::Other),
        "clear" => return Ok(Reading::Clear),
        "open" => {}
        kind => return Err(format!("kind is `{kind}`, not open, clear or other")),
    }
    let meaning = line(&value, "meaning");
    if meaning.is_empty() {
        return Err("the brief has no meaning".into());
    }
    let spoken = plain(message);
    let mut offers = lines(&value, "offers", LINES);
    let parts: Vec<Part> = items(&value, "parts").map(|p| Part { name: line(p, "name"), work: work(p, &spoken, &mut offers), method: lines(p, "method", LINES) }).filter(|p| !p.work.is_empty()).take(PARTS).collect();
    if parts.is_empty() {
        return Err("no part has a question in work that the words of the user call for. Copy the words exactly from a message of the user".into());
    }
    if parts.iter().all(|p| p.method.is_empty()) {
        return Err("no part has a method".into());
    }
    let mut topics: Vec<Topic> = Vec::new();
    for topic in items(&value, "topics").map(|t| Topic { name: line(t, "name"), why: line(t, "why"), questions: lines(t, "questions", 4) }) {
        if !topic.name.is_empty() && !topic.questions.is_empty() && topics.len() < TOPICS && !topics.iter().any(|t| t.name.eq_ignore_ascii_case(&topic.name)) {
            topics.push(topic);
        }
    }
    Ok(Reading::Open(Brief {
        meaning,
        said: lines(&value, "said", LINES).into_iter().filter(|s| holds(&spoken, s)).collect(),
        parts,
        approach: approach(&value),
        knowledge: lines(&value, "knowledge", LINES).into_iter().filter(|n| known(n)).collect(),
        assumptions: lines(&value, "assumptions", LINES),
        offers,
        question: Some(line(&value, "question")).filter(|q| !q.is_empty()),
        topics,
    }))
}

/// A name for a declaration: letters and digits, with a capital first.
fn declaration(name: &str) -> String {
    let words = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty());
    let joined: String = words.map(|w| format!("{}{}", w[..1].to_ascii_uppercase(), &w[1..])).collect();
    joined.trim_start_matches(|c: char| c.is_ascii_digit()).chars().take(60).collect()
}

/// Reads the answer of the research of a topic. `candidates` are the names
/// that it could choose from, and `read` the pages that it read.
// piton: RequestBrief.control
pub fn learned(text: &str, candidates: &[String], read: &std::collections::BTreeSet<String>) -> Result<Learned, String> {
    let value = object(text)?;
    let status = match line(&value, "status").as_str() {
        "known" => Status::Known,
        "partial" => Status::Partial,
        "unknown" => Status::Unknown,
        status => return Err(format!("status is `{status}`, not known, partial or unknown")),
    };
    let entry = Some(line(&value, "entry")).filter(|e| candidates.contains(e));
    if status != Status::Unknown && entry.is_none() {
        return Err("entry names no entry of the list that the team knows".into());
    }
    let mut findings: Vec<Finding> = items(&value, "findings").map(|f| Finding { finding: line(f, "finding"), consequence: line(f, "consequence"), source: line(f, "source") }).filter(|f| !f.finding.is_empty() && !f.consequence.is_empty()).take(FINDINGS).collect();
    if status == Status::Known {
        for finding in &mut findings {
            finding.source.clear();
        }
    } else {
        // A page that nobody read supports nothing.
        findings.retain(|f| crate::web::normalize(&f.source).is_ok_and(|u| read.contains(&u)));
    }
    if findings.is_empty() {
        return Err(if status == Status::Known { "there is no finding with a consequence" } else { "no finding has the address of a page that you read as its source" }.into());
    }
    let (name, summary, words) = (declaration(&line(&value, "name")), line(&value, "summary"), lines(&value, "words", 12));
    if status != Status::Known && (name.is_empty() || summary.is_empty() || words.is_empty()) {
        return Err("the entry has no name, summary or words".into());
    }
    Ok(Learned { status, entry, name, summary, words, findings, avoid: lines(&value, "avoid", LINES), judgements: lines(&value, "judgements", LINES) })
}

/// Reads the answer of the last check: the index of each missing item with
/// the reason.
pub fn missing(text: &str, count: usize) -> Result<Vec<(usize, String)>, String> {
    let value = object(text)?;
    value.get("missing").and_then(Value::as_array).ok_or("missing is not a list")?;
    let mut out: Vec<(usize, String)> = Vec::new();
    for item in items(&value, "missing") {
        let number = item.get("item").and_then(Value::as_u64).filter(|n| (1..=count as u64).contains(n)).ok_or(format!("an item is not a number from 1 to {count}"))? as usize - 1;
        if !out.iter().any(|(n, _)| *n == number) {
            out.push((number, line(item, "why")));
        }
    }
    Ok(out)
}

/// The system prompt and the text of the request for a brief.
pub fn ask(library: &Library, facts: &str, knowledge: &str) -> Option<(String, String)> {
    let form = json!({
        "kind": "open, clear or other", "meaning": "<text>", "said": ["<words of the message>"],
        "parts": [{"name": "<2 to 5 words>", "work": [{"question": "<question>", "words": "<words of the user>", "adds": "<empty, or a feature>"}], "method": ["<one line>"]}],
        "approach": {"choice": "<empty, or one or two sentences>", "why": "<one sentence>", "alternatives": [{"name": "<short>", "why": "<the reason against it>"}]},
        "knowledge": ["<name>"], "assumptions": ["<short>"], "offers": ["<short>"], "question": "<empty, or one question>",
        "topics": [{"name": "<1 to 5 words>", "why": "<one sentence>", "questions": ["<question>"]}],
    });
    let text = format!("Form of the answer:\n{form}\n\nKnowledge that the author can use:\n{}\n\n{facts}", if knowledge.trim().is_empty() { "none" } else { knowledge.trim_end() });
    Some((library.get("RequestBriefWriter")?.text.clone(), text))
}

/// The system prompt and the text of the research of a topic. The text
/// holds nothing of the message or the project.
// piton: TopicResearch.research
pub fn research(library: &Library, topic: &Topic, known: &[(String, String)], today: &str, web: bool) -> Option<(String, String)> {
    let form = json!({
        "status": "known, partial or unknown", "entry": "<name of the entry, or empty>", "name": "<PascalCase>", "summary": "<one sentence>", "words": ["<word>"],
        "findings": [{"finding": "<text>", "consequence": "<text>", "source": "<address>"}], "avoid": ["<short>"], "judgements": ["<short>"],
    });
    let mut text = format!("Form of the answer:\n{form}\n\nToday is {today}.\n\nTopic: {}\nWhy it matters: {}\nQuestions:\n- {}\n\n", topic.name, topic.why, topic.questions.join("\n- "));
    if known.is_empty() {
        text.push_str("The team knows nothing about it.");
    } else {
        text.push_str("Entries of the team that can concern it:");
        for (name, entry) in known {
            text.push_str(&format!("\n\n### {name}\n\n{}", entry.chars().take(ENTRY).collect::<String>()));
        }
    }
    text.push_str(&if web { format!("\n\nYou can search {SEARCHES} times and read {SOURCES} pages.") } else { "\n\nThe web is not available. Answer with known when an entry answers the questions, else with unknown and no findings.".to_string() });
    Some((library.get("TopicResearcher")?.text.clone(), text))
}

/// The findings of each topic as text.
fn findings(researched: &[Researched]) -> String {
    let mut out = String::new();
    for one in researched {
        out.push_str(&format!("### {}\n\n", one.topic.name));
        let learned = match &one.learned {
            Ok(learned) => learned,
            Err(why) => {
                out.push_str(&format!("Nothing was learned: {why}. What the brief says about it is a judgement.\n\n"));
                continue;
            }
        };
        for f in &learned.findings {
            let source = if f.source.is_empty() { String::new() } else { format!(" (source: {})", f.source) };
            out.push_str(&format!("- {}{source}\n  So: {}\n", f.finding, f.consequence));
        }
        for avoid in &learned.avoid {
            out.push_str(&format!("- Avoid: {avoid}\n"));
        }
        for judgement in &learned.judgements {
            out.push_str(&format!("- No source settles this: {judgement}\n"));
        }
        let entry = match (&one.saved, learned.status) {
            (_, Status::Known) => learned.entry.clone(),
            (Some(Ok(_)), _) => Some(learned.name.clone()),
            _ => None,
        };
        if let Some(entry) = entry {
            out.push_str(&format!("The knowledge holds it as {entry}.\n"));
        }
        out.push('\n');
    }
    out.trim_end().to_string()
}

impl Brief {
    /// What the specification must settle: what the user said, and each
    /// question of the work. A finding is in it only through the brief.
    // piton: RequestBrief.control
    pub fn obligations(&self) -> Vec<String> {
        self.said.iter().map(|s| format!("The user said: \"{s}\"")).chain(self.parts.iter().flat_map(|p| p.work.iter().cloned())).collect()
    }

    /// The block that the author gets with the message.
    // piton: RequestBrief.result
    pub fn block(&self, library: &Library, researched: &[Researched]) -> String {
        let frame = library.get("RequestBriefFrame").map(|e| e.text.clone()).unwrap_or_default();
        let mut out = format!("{BRIEFED}\n\n{frame}\n\n## What the user wants\n\n{}\n", self.meaning);
        if !self.said.is_empty() {
            out.push_str(&format!("\nThe user decided this, and it stands:\n- {}\n", self.said.join("\n- ")));
        }
        for part in &self.parts {
            let name = if part.name.is_empty() { "The work" } else { &part.name };
            out.push_str(&format!("\n## {name}\n\nThe specification answers:\n- {}\n", part.work.join("\n- ")));
            if !part.method.is_empty() {
                out.push_str(&format!("\nHow to do it well:\n- {}\n", part.method.join("\n- ")));
            }
        }
        if let Some(approach) = &self.approach {
            let others: String = approach.alternatives.iter().map(|(name, why)| format!("- Not {name}: {why}\n")).collect();
            out.push_str(&format!("\n## Recommended approach\n\n{} {}\n\n{others}", approach.choice, approach.why));
        }
        if !researched.is_empty() {
            out.push_str(&format!("\n## What was learned\n\n{}\n", findings(researched)));
        }
        for (title, list) in [("Knowledge to read with guidance_query", &self.knowledge), ("Assumptions", &self.assumptions), ("Only offer", &self.offers)] {
            if !list.is_empty() {
                out.push_str(&format!("\n## {title}\n\n- {}\n", list.join("\n- ")));
            }
        }
        if let Some(question) = &self.question {
            out.push_str(&format!("\n## Question for the user\n\n{question}\n"));
        }
        out.trim_end().to_string()
    }

    /// The lines that the user sees.
    pub fn notice(&self, researched: &[Researched]) -> String {
        let mut out = format!("Understood as: {}", self.meaning);
        if let Some(approach) = &self.approach {
            let others: Vec<&str> = approach.alternatives.iter().map(|(name, _)| name.as_str()).collect();
            out.push_str(&format!("\nApproach: {} {} (not: {})", approach.choice, approach.why, others.join("; ")));
        }
        if !self.assumptions.is_empty() {
            out.push_str(&format!("\nAssumed: {}", self.assumptions.join("; ")));
        }
        for one in researched {
            out.push_str(&format!("\n{}", one.line()));
        }
        out
    }
}

/// The system prompt and the text of the last check.
pub fn check(library: &Library, obligations: &[String], declarations: &[(String, String)]) -> Option<(String, String)> {
    let form = json!({"missing": [{"item": 1, "why": "<one sentence>"}]});
    let mut text = format!("Form of the answer:\n{form}\n\nThe list:\n");
    for (i, item) in obligations.iter().enumerate() {
        text.push_str(&format!("{}. {item}\n", i + 1));
    }
    text.push_str("\nThe specification, with the declarations that changed first:\n");
    let mut left = SPECIFICATION;
    for (name, value) in declarations {
        let size = name.len() + value.len();
        if size > left {
            text.push_str("\nSome declarations did not fit. An item that only they can settle is not missing.\n");
            break;
        }
        left -= size;
        text.push_str(&format!("\n{name}: {value}\n"));
    }
    Some((library.get("BriefChecker")?.text.clone(), text))
}

/// A text as a Piton string. The text comes from the web through a model,
/// so it must not start an interpolation or a reference.
fn quoted(text: &str) -> String {
    let safe: String = clean(text).chars().map(|c| match c { '{' => '(', '}' => ')', '"' => '\'', '\\' => '/', c => c }).collect();
    format!("\"{safe}\"")
}

fn list(key: &str, items: impl Iterator<Item = String>) -> String {
    let body: String = items.map(|i| format!("        - {}\n", quoted(&i))).collect();
    if body.is_empty() { String::new() } else { format!("    {key}:\n{body}") }
}

fn told(finding: &Finding) -> String {
    format!("{} So: {} (source: {})", finding.finding, finding.consequence, finding.source)
}

/// The source of a new entry.
// piton: TopicResearch.knowledge
pub fn entry(learned: &Learned, today: &str) -> String {
    let mut out = format!("use @piton/guidance\n\n// Piton Chat researched this topic. You can change it.\nexport practice {}:\n    summary: {}\n", learned.name, quoted(&learned.summary));
    out.push_str(&format!("    words: [{}]\n    researched: \"{today}\"\n", learned.words.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(", ")));
    out.push_str(&list("findings", learned.findings.iter().map(told)));
    out.push_str(&list("avoid", learned.avoid.iter().cloned()));
    out.push_str(&list("judgements", learned.judgements.iter().cloned()));
    out.push_str(&list("sources", learned.sources().into_iter().map(str::to_string)));
    out
}

/// The source of an entry with the new findings. Each other line stays,
/// because the user can have changed it.
// piton: TopicResearch.knowledge
pub fn extended(text: &str, learned: &Learned, today: &str) -> String {
    let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
    while lines.last().is_some_and(|l| l.trim().is_empty()) {
        lines.pop();
    }
    if let Some(date) = lines.iter_mut().find(|l| l.starts_with("    researched:")) {
        *date = format!("    researched: \"{today}\"");
    }
    // The formatter breaks long lines.
    let held = clean(text);
    let new = |items: Vec<String>| items.into_iter().filter(|i| !held.contains(&quoted(i))).collect::<Vec<_>>();
    for (key, items) in [
        ("findings", new(learned.findings.iter().map(told).collect())),
        ("avoid", new(learned.avoid.clone())),
        ("judgements", new(learned.judgements.clone())),
        ("sources", new(learned.sources().into_iter().map(str::to_string).collect())),
    ] {
        let block = list(key, items.into_iter());
        let mut block: Vec<String> = block.lines().map(str::to_string).collect();
        if block.is_empty() {
            continue;
        }
        let at = match lines.iter().position(|l| l.trim_end() == format!("    {key}:")) {
            Some(at) => {
                block.remove(0);
                // The new items follow the ones of the block.
                let end = lines[at + 1..].iter().position(|l| !l.trim().is_empty() && !l.starts_with("        "));
                end.map_or(lines.len(), |n| at + 1 + n)
            }
            None => lines.len(),
        };
        lines.splice(at..at, block);
    }
    lines.join("\n") + "\n"
}

/// Writes what was learned into the knowledge of the project and gives the
/// file. `taken` says whether another source has a name already.
// piton: TopicResearch.knowledge
pub fn keep(root: &std::path::Path, learned: &mut Learned, taken: impl Fn(&str) -> bool, today: &str) -> Result<String, String> {
    use piton_source::edit;
    let (project, _) = piton_compile::config::load(root, piton_compile::config::find_config(root).as_deref());
    let place = project.source_root.join(PLACE);
    // An entry of this directory grows. Each other one stays as it is.
    let own = |name: &str| Some(place.join(format!("{name}.pi"))).filter(|p| p.is_file());
    let old = learned.entry.as_deref().and_then(own).or_else(|| own(&learned.name));
    let (path, before) = match old {
        Some(path) => {
            learned.name = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
            (path, Some(text))
        }
        None => {
            if taken(&learned.name) {
                learned.name.push_str("Research");
            }
            if taken(&learned.name) {
                return Err(format!("the name {} is taken", learned.name));
            }
            (place.join(format!("{}.pi", learned.name)), None)
        }
    };
    let content = match &before {
        Some(text) => extended(text, learned, today),
        None => entry(learned, today),
    };
    let content = piton_syntax::format::format(&content, &path);
    let config = "use @piton/config\n\nexport piton-config Research:\n    root: .\n    entry: ./index.pi\n";
    let files = [("piton.config.pi".to_string(), config.to_string()), ("index.pi".to_string(), content.clone())];
    let compiled = crate::guidance::compile_data(&format!("research-{}", piton_source::revision(content.as_bytes())), &files)?;
    if !compiled.contains_key(&learned.name) {
        return Err(format!("{} does not declare {}", path.display(), learned.name));
    }
    // The plan refuses when the file changed after the read above.
    let expected = [(path.clone(), before.as_ref().map(|t| piton_source::revision(t.as_bytes())))].into();
    let set = edit::ChangeSet { ops: vec![edit::Op::Write { path: path.clone(), content }], expected, require_observation: true };
    edit::plan(root, &set).and_then(|plan| edit::apply(&plan)).map_err(|e| format!("{e:?}"))?;
    let root = piton_compile::paths::canonicalize(&root).unwrap_or_else(|_| root.to_path_buf());
    Ok(path.strip_prefix(&root).unwrap_or(&path).display().to_string())
}

/// The date of today in UTC.
pub fn today() -> String {
    let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    crate::web::search::civil_date(seconds / 86_400)
}

#[cfg(test)]
#[path = "understand_tests.rs"]
mod tests;
