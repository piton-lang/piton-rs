//! The comparison of three strategies before the author works.
//!
//! piton: StrategyComparison
//!
//! One request questions the message and defines three strategies. Another
//! request judges them in a separate context. The harness validates each
//! answer as data. A failure leaves the work without a comparison.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::guidance::Library;
use crate::provider::{Block, Message, Role};

/// The count of strategies of each comparison.
pub const COUNT: usize = 3;
/// The requests for one valid answer.
pub const TRIES: usize = 2;
/// The messages and the characters of the recent conversation.
const RECENT: usize = 6;
const EACH: usize = 1_500;
/// The most doubts about a request, and the most adopted parts.
const NOTES: usize = 3;
/// The start of the block that the author gets.
pub const COMPARED: &str = "[Harness: three strategies were compared for this message.]";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Strategy {
    pub name: String,
    pub approach: String,
    pub gains: String,
    pub costs: String,
}

/// The valid answer of the first request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Definition {
    /// What the request takes for granted, or misses.
    pub doubts: Vec<String>,
    /// Empty when the message asks for no solution.
    pub strategies: Vec<Strategy>,
}

/// The valid answer of the second request.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Assessment {
    /// The index of the best strategy.
    pub best: usize,
    pub why: String,
    /// The reason against each other strategy, by index.
    pub against: Vec<String>,
    pub adopt: Vec<String>,
    pub question: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub definition: Definition,
    pub assessment: Assessment,
}

fn line(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or("").split_whitespace().collect::<Vec<_>>().join(" ")
}

fn lines(value: &Value, key: &str) -> Vec<String> {
    let list = value.get(key).and_then(Value::as_array).into_iter().flatten();
    list.filter_map(Value::as_str).map(|t| t.split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).take(NOTES).collect()
}

/// The JSON object in the text of an answer.
pub fn object(text: &str) -> Result<Value, String> {
    let start = text.find('{').ok_or("the answer has no JSON object")?;
    let end = text.rfind('}').filter(|e| *e > start).ok_or("the answer has no whole JSON object")?;
    serde_json::from_str(&text[start..=end]).map_err(|e| format!("the answer is not JSON: {e}"))
}

/// Reads the answer of the first request: no strategy, or exactly three
/// different ones.
pub fn definition(text: &str) -> Result<Definition, String> {
    let value = object(text)?;
    match line(&value, "kind").as_str() {
        "other" => return Ok(Definition::default()),
        "solution" => {}
        kind => return Err(format!("kind is `{kind}`, not solution or other")),
    }
    let list = value.get("strategies").and_then(Value::as_array).ok_or("strategies is not a list")?;
    let strategies: Vec<Strategy> = list.iter().map(|s| Strategy { name: line(s, "name"), approach: line(s, "approach"), gains: line(s, "gains"), costs: line(s, "costs") }).collect();
    if strategies.len() != COUNT {
        return Err(format!("there are {} strategies, not {COUNT}", strategies.len()));
    }
    if strategies.iter().any(|s| s.name.is_empty() || s.approach.is_empty() || s.gains.is_empty() || s.costs.is_empty()) {
        return Err("a strategy has no name, approach, gains or costs".into());
    }
    let different: std::collections::BTreeSet<String> = strategies.iter().flat_map(|s| [format!("name {}", s.name.to_lowercase()), format!("approach {}", s.approach.to_lowercase())]).collect();
    if different.len() != 2 * COUNT {
        return Err("two strategies are the same".into());
    }
    Ok(Definition { doubts: lines(&value, "doubts"), strategies })
}

/// Reads the answer of the second request.
pub fn assessment(text: &str) -> Result<Assessment, String> {
    let value = object(text)?;
    let best = value.get("best").and_then(Value::as_u64).filter(|n| (1..=COUNT as u64).contains(n)).ok_or(format!("best is not a number from 1 to {COUNT}"))? as usize - 1;
    let why = line(&value, "why");
    if why.is_empty() {
        return Err("the answer has no why".into());
    }
    let mut against = vec![String::new(); COUNT];
    for item in value.get("against").and_then(Value::as_array).into_iter().flatten() {
        if let Some(n) = item.get("strategy").and_then(Value::as_u64).filter(|n| (1..=COUNT as u64).contains(n)) {
            against[n as usize - 1] = line(item, "why");
        }
    }
    if (0..COUNT).any(|i| i != best && against[i].is_empty()) {
        return Err("a strategy that lost has no reason in against".into());
    }
    against[best].clear();
    Ok(Assessment { best, why, against, adopt: lines(&value, "adopt"), question: Some(line(&value, "question")).filter(|q| !q.is_empty()) })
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

/// The system prompt and the text of the first request.
pub fn define(library: &Library, facts: &str) -> Option<(String, String)> {
    let form = json!({"kind": "solution or other", "doubts": ["<short>"], "strategies": [{"name": "<2 to 5 words>", "approach": "<text>", "gains": "<text>", "costs": "<text>"}]});
    Some((library.get("StrategyWriter")?.text.clone(), format!("Form of the answer:\n{form}\n\n{facts}")))
}

/// The system prompt and the text of the second request.
pub fn judge(library: &Library, facts: &str, definition: &Definition) -> Option<(String, String)> {
    let form = json!({"best": 1, "why": "<one or two sentences>", "against": [{"strategy": 2, "why": "<one sentence>"}], "adopt": ["<short>"], "question": "<empty, or one question for the user>"});
    let mut text = format!("Form of the answer:\n{form}\n\n{facts}\n\n");
    if !definition.doubts.is_empty() {
        text.push_str(&format!("Doubts about the message:\n- {}\n\n", definition.doubts.join("\n- ")));
    }
    text.push_str("The strategies:\n");
    for (i, s) in definition.strategies.iter().enumerate() {
        text.push_str(&format!("\n{}. {}\nApproach: {}\nGains: {}\nCosts: {}\n", i + 1, s.name, s.approach, s.gains, s.costs));
    }
    Some((library.get("StrategyJudge")?.text.clone(), text))
}

impl Comparison {
    fn best(&self) -> &Strategy {
        &self.definition.strategies[self.assessment.best]
    }

    fn others(&self) -> impl Iterator<Item = (&Strategy, &String)> {
        self.definition.strategies.iter().zip(&self.assessment.against).enumerate().filter(|(i, _)| *i != self.assessment.best).map(|(_, pair)| pair)
    }

    /// The block that the author gets with the message.
    // piton: StrategyComparison.result
    pub fn block(&self, library: &Library) -> String {
        let (best, a) = (self.best(), &self.assessment);
        let frame = library.get("ChosenStrategy").map(|e| e.text.clone()).unwrap_or_default();
        let mut out = format!("{COMPARED}\n\n{frame}\n\n## Chosen: {}\n\n{}\n\nGains: {}\nCosts: {}\nWhy: {}\n", best.name, best.approach, best.gains, best.costs, a.why);
        if !a.adopt.is_empty() {
            out.push_str(&format!("\nAdopt from the others:\n- {}\n", a.adopt.join("\n- ")));
        }
        out.push_str("\n## Not chosen\n\n");
        for (s, why) in self.others() {
            out.push_str(&format!("- {}: {} Against it: {why}\n", s.name, s.approach));
        }
        if !self.definition.doubts.is_empty() {
            out.push_str(&format!("\n## Doubts about the request\n\n- {}\n", self.definition.doubts.join("\n- ")));
        }
        if let Some(question) = &a.question {
            out.push_str(&format!("\n## Question for the user\n\n{question}\n"));
        }
        out.trim_end().to_string()
    }

    /// The lines that the user sees.
    pub fn notice(&self) -> String {
        let others: Vec<String> = self.others().map(|(s, why)| format!("- Not chosen: {}. {why}", s.name)).collect();
        format!("Strategy: {}. {}\n{}", self.best().name, self.assessment.why, others.join("\n"))
    }
}

#[cfg(test)]
#[path = "strategy_tests.rs"]
mod tests;
