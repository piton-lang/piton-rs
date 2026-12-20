//! The comparison of the requests of the user with the specification.
//!
//! piton: RequestCoverage
//!
//! The harness divides the requests into sentences. The decision model says
//! for each one how the specification treats it. The answer is advice for the
//! author, and it never stops the work.

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};

use crate::import::judge::Judge;

/// The most sentences of one comparison, and of one request to the model.
const MOST: usize = 200;
const BATCH: usize = 40;
/// The most bytes of the specification that each request holds.
const SIZE: usize = 120_000;
/// The most bytes of the later messages.
const LATER: usize = 3_000;
/// A sentence with less than this probability is surely no requirement.
const REQUIREMENT: f64 = 0.1;
/// The time for a whole comparison. The author waits for it.
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(15);

/// One sentence or list item of a request.
#[derive(Debug, Clone, PartialEq)]
pub struct Sentence {
    /// The heading above it.
    pub heading: String,
    pub text: String,
    /// The index of its message.
    message: usize,
}

/// How the specification treats a requirement that it does not state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Treatment {
    Partly,
    Contradicts,
    Missing,
}

impl Treatment {
    fn label(self) -> &'static str {
        match self {
            Treatment::Partly => "stated only in part",
            Treatment::Contradicts => "stated differently",
            Treatment::Missing => "missing",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Gap {
    pub heading: String,
    pub text: String,
    pub treatment: Treatment,
}

/// The result of a comparison.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Compared {
    pub gaps: Vec<Gap>,
    /// The sentences that the model saw, and those past the bound.
    pub asked: usize,
    pub left: usize,
    /// True when the specification did not fit in full.
    pub partial: bool,
    pub cost: Option<f64>,
}

impl Compared {
    /// The list, for the author and the user.
    pub fn list(&self) -> String {
        let mut out = String::new();
        for gap in &self.gaps {
            let under = if gap.heading.is_empty() { String::new() } else { format!(" (under \"{}\")", gap.heading) };
            out.push_str(&format!("- {}: \"{}\"{under}\n", gap.treatment.label(), gap.text));
        }
        if self.left > 0 {
            out.push_str(&format!("The comparison did not reach the last {} sentences.\n", self.left));
        }
        if self.partial {
            out.push_str("The model saw only a part of the specification.\n");
        }
        out
    }
}

/// The mark of a list item, with its length.
fn bullet(line: &str) -> Option<usize> {
    if ["- ", "* ", "• "].iter().any(|b| line.starts_with(b)) {
        return line.find(' ').map(|at| at + 1);
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = &line[digits..];
    (digits > 0 && digits < 4 && (rest.starts_with(". ") || rest.starts_with(") "))).then_some(digits + 2)
}

/// Divides the messages into sentences and list items with their headings.
// piton: RequestCoverage.questions
pub fn sentences(messages: &[String]) -> Vec<Sentence> {
    let mut out: Vec<Sentence> = Vec::new();
    for (message, text) in messages.iter().enumerate() {
        // A block is one list item, or the lines of one paragraph.
        let mut blocks: Vec<(String, String)> = Vec::new();
        let (mut heading, mut open, mut code) = (String::new(), false, false);
        for line in text.lines() {
            let line = line.trim();
            if line.starts_with("```") || line.starts_with("~~~") {
                code = !code;
                open = false;
            } else if code {
            } else if line.is_empty() {
                open = false;
            } else if line.starts_with('#') || line.ends_with(':') && bullet(line).is_none() && line.split_whitespace().count() <= 6 {
                heading = line.trim_matches(['#', ':', ' ']).to_string();
                open = false;
            } else if let Some(at) = bullet(line) {
                blocks.push((heading.clone(), line[at..].trim().to_string()));
                open = true;
            } else if open && blocks.last().is_some_and(|(_, last)| !last.ends_with(['.', '!', '?', ':']) && last.len() >= 50) {
                // The editor of the user broke a long line here.
                let last = &mut blocks.last_mut().unwrap().1;
                last.push(' ');
                last.push_str(line);
            } else {
                // A short line without an end can be a heading of the next
                // lines, and it can be a requirement too.
                if line.split_whitespace().count() <= 3 && !line.ends_with(['.', '!', '?']) {
                    heading = line.to_string();
                    blocks.push((String::new(), line.to_string()));
                } else {
                    blocks.push((heading.clone(), line.to_string()));
                }
                open = true;
            }
        }
        for (heading, block) in blocks {
            let mut start = 0;
            let bytes: Vec<(usize, char)> = block.char_indices().collect();
            let mut cuts = Vec::new();
            for pair in bytes.windows(3) {
                if matches!(pair[0].1, '.' | '!' | '?') && pair[1].1.is_whitespace() && (pair[2].1.is_uppercase() || pair[2].1.is_ascii_digit()) {
                    cuts.push(pair[2].0);
                }
            }
            cuts.push(block.len());
            for cut in cuts {
                let text = block[start..cut].trim().to_string();
                start = cut;
                let known = out.iter().any(|s| s.message == message && s.text == text && s.heading == heading);
                if text.chars().any(char::is_alphabetic) && !known {
                    out.push(Sentence { heading: heading.clone(), text, message });
                }
            }
        }
    }
    out
}

/// The specification as the model reads it, with the changed declarations
/// first, and whether all of it fits.
fn specification(declarations: &[(String, String)]) -> (String, bool) {
    let mut out = String::new();
    let mut partial = false;
    for (name, text) in declarations {
        let text = text.replace("\\n", " ").replace("\\\"", "\"");
        let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
        if out.len() + name.len() + text.len() > SIZE {
            partial = true;
            continue;
        }
        out.push_str(&format!("{name}: {text}\n"));
    }
    (out, partial)
}

/// The two questions about a sentence. The first needs the specification,
/// and the second needs the request. `later` is true when messages follow.
fn question(sentence: &Sentence, later: bool) -> (Value, Value) {
    let about = |question: &str| json!({"question": question, "requirement": sentence.text, "heading": sentence.heading});
    let treats = json!({
        "type": "choice",
        "instructions": about(if later {
            "How does `specification` treat this requirement of the user? When `later_messages` has a text that changes or withdraws the requirement, answer for what the user wants after it."
        } else {
            "How does `specification` treat this requirement of the user?"
        }),
        "criteria": {
            "states": "The specification requires everything that the requirement asks for, in any words.",
            "partly": "The specification requires some of it, and says nothing about another part of it.",
            "contradicts": "The specification requires something else in its place, such as another value, place or behaviour.",
            "missing": "The specification does not require it, or only names its subject."
        }
    });
    let kind = json!({
        "type": "choice",
        "instructions": about("What is this sentence of a request to an agent that specifies and builds software?"),
        "criteria": {
            "software": "It says something about the finished software: its purpose, behaviour, content, look, quality, technology, code structure or tests.",
            "work": "It only tells the agent how to work or report now, such as the order of the steps, when to ask, or what to do with git.",
            "talk": "It is a question, a greeting, a remark or a heading, and asks for nothing about the software."
        }
    });
    (treats, kind)
}

/// Compares the messages with the specification. `declarations` has the
/// names and the resolved texts, the changed ones first.
// piton: RequestCoverage.questions
pub async fn compare(judge: &Judge, messages: &[String], declarations: &[(String, String)]) -> Result<Compared, String> {
    let messages: Vec<String> = messages.iter().filter(|m| m.split_whitespace().count() > 2).cloned().collect();
    let all = sentences(&messages);
    let mut out = Compared { asked: all.len().min(MOST), left: all.len().saturating_sub(MOST), ..Compared::default() };
    if all.is_empty() || declarations.is_empty() {
        return Ok(Compared { asked: 0, ..out });
    }
    let (text, partial) = specification(declarations);
    out.partial = partial;
    let client = Judge::client()?;
    let mut asked = Vec::new();
    for message in 0..messages.len() {
        let of: Vec<&Sentence> = all.iter().take(MOST).filter(|s| s.message == message).collect();
        let later: String = messages[message + 1..].join("\n\n").chars().take(LATER).collect();
        for batch in of.chunks(BATCH) {
            let (mut treats, mut kinds) = (Map::new(), Map::new());
            for (n, sentence) in batch.iter().enumerate() {
                let (treat, kind) = question(sentence, !later.is_empty());
                treats.insert(format!("{n}"), treat);
                kinds.insert(format!("{n}"), kind);
            }
            let mut state = json!({"specification": text});
            if !later.is_empty() {
                state["later_messages"] = json!(later);
            }
            // The kind of a sentence shows in its request. With the
            // specification as the state, the model is much less sure.
            let request = json!({"request": of.iter().map(|s| s.text.as_str()).collect::<Vec<_>>()});
            let (judge, client, batch) = (&judge, &client, batch.to_vec());
            asked.push(async move {
                let (treats, kinds) = futures::try_join!(judge.post(client, state, Value::Object(treats)), judge.post(client, request, Value::Object(kinds)))?;
                Ok::<_, String>((batch, treats, kinds))
            });
        }
    }
    let answers = tokio::time::timeout(PATIENCE, futures::future::try_join_all(asked)).await.map_err(|_| "it took too long".to_string())??;
    for (batch, treats, kinds) in answers {
        for answer in [&treats, &kinds] {
            out.cost = answer["usage"]["cost"].as_f64().map(|c| c + out.cost.unwrap_or(0.0)).or(out.cost);
        }
        for (n, sentence) in batch.iter().enumerate() {
            let of = |answer: &Value, name: &str| answer["answers"][n.to_string()]["probabilities"][name].as_f64().filter(|p| (0.0..=1.0).contains(p));
            let stated = of(&treats, "states").ok_or("the answer has no probability")?;
            let software = of(&kinds, "software").ok_or("the answer has no probability")?;
            if stated >= 0.5 || software < REQUIREMENT {
                continue;
            }
            let options = [("partly", Treatment::Partly), ("contradicts", Treatment::Contradicts), ("missing", Treatment::Missing)];
            let best = options.into_iter().max_by(|a, b| of(&treats, a.0).unwrap_or(0.0).total_cmp(&of(&treats, b.0).unwrap_or(0.0))).unwrap().1;
            out.gaps.push(Gap { heading: sentence.heading.clone(), text: sentence.text.clone(), treatment: best });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    // piton: RequestCoverage.questions
    #[test]
    fn a_request_becomes_sentences_with_headings() {
        let text = "Build a board in Rust. It must work offline.\n\n## Cards\n- A card has a title. Version 2.5 comes later.\n- Cards can be moved between the columns of the board\n  with the keyboard\n1. Save to a file\n\nTransport\nPlay and stop with the space key.\n```\nlet x = 1;\n```\nKeep it:\n- Small\n- Small";
        let got: Vec<(String, String)> = sentences(&[text.into()]).into_iter().map(|s| (s.heading, s.text)).collect();
        let want = [
            ("", "Build a board in Rust."),
            ("", "It must work offline."),
            ("Cards", "A card has a title."),
            ("Cards", "Version 2.5 comes later."),
            ("Cards", "Cards can be moved between the columns of the board with the keyboard"),
            ("Cards", "Save to a file"),
            ("", "Transport"),
            ("Transport", "Play and stop with the space key."),
            ("Keep it", "Small"),
        ];
        assert_eq!(got, want.map(|(h, t)| (h.to_string(), t.to_string())));
        assert_eq!(sentences(&["add dark mode".into()])[0].text, "add dark mode", "one short line is a requirement");
    }

    // piton: RequestCoverage.questions
    #[test]
    fn a_large_specification_keeps_the_first_declarations() {
        let (text, partial) = specification(&[("Changed".into(), "a\\nb".into()), ("Large".into(), "x".repeat(SIZE)), ("Small".into(), "c".into())]);
        assert_eq!((text.as_str(), partial), ("Changed: a b\nSmall: c\n", true));
    }
}
