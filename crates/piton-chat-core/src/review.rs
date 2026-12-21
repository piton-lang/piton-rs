//! The independent review.
//!
//! piton: IndependentReview
//!
//! The reviewer is a third inference context. The harness gives it the
//! facts of the work: the brief, the resolved specification of the handoff,
//! the changed files with their differences, the landmarks and the checks
//! that ran. It never gets the conversation or the claims of the
//! implementer. It ends with `submit_review`, and actionable findings go
//! back to the implementer. This module holds the types, the decision to
//! review, the first message of the reviewer and the tool definition. The
//! agent loop runs the context (see [`crate::agent`]).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The tool that ends a review.
pub const TOOL: &str = "submit_review";

// piton: ChatLimits.review
/// The default number of review rounds of one handoff.
pub const ROUNDS: usize = crate::limits::REVIEW_ROUNDS;

/// Words in a path or a declaration that make a change risky.
const RISK_WORDS: &[&str] = &["auth", "security", "crypto", "password", "token", "permission", "payment", "migration", "unsafe", "secret", "credential"];

/// The review modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Off,
    Auto,
    Always,
    // piton: IndependentReview
    // A review runs only when the user asks, unless the user chose a mode.
    #[default]
    Explicit,
    Adversarial,
}

impl Mode {
    pub fn parse(text: &str) -> Option<Mode> {
        match text {
            "off" => Some(Mode::Off),
            "auto" => Some(Mode::Auto),
            "always" => Some(Mode::Always),
            "explicit" => Some(Mode::Explicit),
            "adversarial" => Some(Mode::Adversarial),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Off => "off",
            Mode::Auto => "auto",
            Mode::Always => "always",
            Mode::Explicit => "explicit",
            Mode::Adversarial => "adversarial",
        }
    }
}

/// The review settings of the user file or a profile.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ReviewConfig {
    pub mode: Option<Mode>,
    pub rounds: Option<usize>,
}

/// The facts that decide an automatic review.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    pub files: Vec<String>,
    pub lines: usize,
    pub declarations: Vec<String>,
}

/// Whether to review, and why. `requested` is true when the user asked for
/// a review of this operation.
pub fn decide(mode: Mode, requested: bool, scope: &Scope) -> (bool, String) {
    match mode {
        Mode::Off => (false, "review is off".into()),
        Mode::Always => (true, "review mode always".into()),
        Mode::Adversarial => (true, "adversarial review".into()),
        Mode::Explicit if requested => (true, "the user asked for a review".into()),
        Mode::Explicit => (false, "review mode explicit, and the user did not ask for one".into()),
        Mode::Auto => {
            if requested {
                return (true, "the user asked for a review".into());
            }
            if scope.files.is_empty() {
                return (false, "no implementation file changed".into());
            }
            let risky: Vec<&String> = scope
                .files
                .iter()
                .chain(&scope.declarations)
                .filter(|name| {
                    let lower = name.to_lowercase();
                    RISK_WORDS.iter().any(|w| lower.contains(w))
                })
                .collect();
            if !risky.is_empty() {
                return (true, format!("a risky area changed ({})", risky.iter().take(3).map(|s| s.as_str()).collect::<Vec<_>>().join(", ")));
            }
            // piton: ChatLimits.review
            use crate::limits::{REVIEW_AUTO_DECLARATIONS, REVIEW_AUTO_FILES, REVIEW_AUTO_LINES};
            if scope.files.len() >= REVIEW_AUTO_FILES {
                return (true, format!("{} files changed", scope.files.len()));
            }
            if scope.lines >= REVIEW_AUTO_LINES {
                return (true, format!("{} lines changed", scope.lines));
            }
            if scope.declarations.len() >= REVIEW_AUTO_DECLARATIONS {
                return (true, format!("{} declarations changed", scope.declarations.len()));
            }
            (false, format!("a small change ({} file{}, {} lines)", scope.files.len(), if scope.files.len() == 1 { "" } else { "s" }, scope.lines))
        }
    }
}

/// One finding of a review.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Finding {
    pub category: String,
    pub significance: String,
    #[serde(default)]
    pub declaration: String,
    #[serde(default)]
    pub location: String,
    /// The triggering condition: the input or state that shows the defect.
    #[serde(default)]
    pub condition: String,
    pub explanation: String,
    #[serde(default)]
    pub evidence: String,
    #[serde(default)]
    pub correction: String,
    /// The id that the harness gives, such as F2. A finding that comes back
    /// keeps its id.
    #[serde(default)]
    pub id: String,
}

/// What the harness accepts a finding as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standing {
    /// High or medium, with its triggering condition and its evidence.
    Confirmed,
    /// High or medium, without a triggering condition or evidence.
    Unsupported,
    /// Verification that the reviewer could not run.
    Blocked,
    /// Low, or an optional improvement.
    Advisory,
}

impl Finding {
    // piton: IndependentReview.findings
    /// The standing of the finding. A defect needs the condition that
    /// triggers it and the evidence that supports it; without them it is an
    /// unsupported claim, which never goes to the implementer.
    pub fn standing(&self) -> Standing {
        if self.category == "blocked" {
            Standing::Blocked
        } else if !matches!(self.significance.as_str(), "high" | "medium") || self.category == "improvement" {
            Standing::Advisory
        } else if self.condition.trim().is_empty() || self.evidence.trim().is_empty() {
            Standing::Unsupported
        } else {
            Standing::Confirmed
        }
    }

    /// A finding that the implementer must act on: a confirmed finding.
    pub fn actionable(&self) -> bool {
        self.standing() == Standing::Confirmed
    }

    // piton: IndependentReview.findings
    /// The identity of a finding across rounds: its declaration, its file
    /// and its triggering condition. Two defects in one function stay two.
    pub fn key(&self) -> String {
        let file = self.location.split(':').next().unwrap_or("").trim();
        let what = if self.condition.trim().is_empty() { &self.explanation } else { &self.condition };
        let what: String = what.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        format!("{}|{}|{}", self.declaration, file, what)
    }

    pub fn text(&self) -> String {
        let id = if self.id.is_empty() { String::new() } else { format!("{} · ", self.id) };
        let mut text = format!("[{id}{} · {}]", self.significance, self.category);
        if !self.declaration.is_empty() {
            text.push_str(&format!(" {}", self.declaration));
        }
        if !self.location.is_empty() {
            text.push_str(&format!(" at {}", self.location));
        }
        text.push_str(&format!(": {}", self.explanation));
        if !self.condition.is_empty() {
            text.push_str(&format!("\n  When: {}", self.condition));
        }
        if !self.evidence.is_empty() {
            text.push_str(&format!("\n  Evidence: {}", self.evidence));
        }
        if !self.correction.is_empty() {
            text.push_str(&format!("\n  Expected: {}", self.correction));
        }
        text
    }
}

/// How a review ended.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verdict {
    /// No actionable finding.
    Clean,
    /// Actionable findings.
    Findings,
    /// The reviewer gave no result, or a command changed a source file.
    Incomplete(String),
}

/// The result of one review round.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Round {
    pub number: usize,
    pub reason: String,
    pub summary: String,
    pub findings: Vec<Finding>,
    pub verdict: Verdict,
    /// Actionable findings that came back unchanged after a correction.
    pub repeated: Vec<Finding>,
}

impl Round {
    pub fn actionable(&self) -> Vec<&Finding> {
        self.findings.iter().filter(|f| f.actionable()).collect()
    }
}

/// The parsed input of `submit_review`.
pub fn parse(input: &Value) -> Result<(String, Vec<Finding>), String> {
    let summary = input.get("summary").and_then(Value::as_str).unwrap_or("").trim().to_string();
    let findings: Vec<Finding> = match input.get("findings") {
        None | Some(Value::Null) => Vec::new(),
        Some(value) => serde_json::from_value(value.clone()).map_err(|e| format!("the findings do not have the form of the schema: {e}"))?,
    };
    for finding in &findings {
        if !["high", "medium", "low"].contains(&finding.significance.as_str()) {
            return Err(format!("significance `{}` is not high, medium or low", finding.significance));
        }
        if finding.explanation.trim().is_empty() {
            return Err("each finding needs an explanation".into());
        }
    }
    if summary.is_empty() {
        return Err("give a short summary of the review".into());
    }
    Ok((summary, findings))
}

/// The tool definition of `submit_review`.
pub fn tool_spec() -> crate::provider::ToolSpec {
    crate::provider::ToolSpec {
        name: TOOL.into(),
        description: "End the review with its result. Give each finding that is concrete, relevant to this change and supported by code, the specification or observed behaviour. An empty list of findings is a valid result. Call it once, at the end.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "summary": {"type": "string", "description": "two or three sentences: what you examined and your judgment"},
                "findings": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "category": {"type": "string", "enum": ["defect", "missing", "weakened", "unrequested", "regression", "architecture", "maintainability", "performance", "verification", "data", "improvement", "blocked"], "description": "blocked: a check that you needed and could not run; it is not a defect"},
                            "significance": {"type": "string", "enum": ["high", "medium", "low"]},
                            "declaration": {"type": "string", "description": "the governing declaration, such as Task.rules, when one applies"},
                            "location": {"type": "string", "description": "file:line of the code"},
                            "condition": {"type": "string", "description": "The triggering condition: the input or state that shows the defect. A high or medium finding without it, or without evidence, is an unsupported claim and does not reach the implementer."},
                            "explanation": {"type": "string"},
                            "evidence": {"type": "string", "description": "the code, the requirement or the observed behaviour that supports it"},
                            "correction": {"type": "string", "description": "what the code must do instead"}
                        },
                        "required": ["category", "significance", "explanation"]
                    }
                }
            },
            "required": ["summary", "findings"],
            "additionalProperties": false
        }),
    }
}

/// The first message of the reviewer. Each part comes from facts of the
/// harness; nothing comes from the implementer.
pub struct Packet<'a> {
    pub round: usize,
    pub mode: Mode,
    pub brief: Option<&'a crate::brief::Brief>,
    /// The resolved specification of the handoff.
    pub specification: &'a str,
    /// The changed files with their differences.
    pub changes: &'a str,
    pub checks: &'a [(String, bool)],
    /// Facts of the checks that the list does not show, such as a runner
    /// that selected zero tests.
    pub facts: &'a str,
    /// The actionable findings of the last round, for a later round.
    pub earlier: &'a [Finding],
}

impl Packet<'_> {
    pub fn text(&self) -> String {
        let mut text = String::from("# Review task\n\n");
        if self.round > 1 {
            text.push_str(&format!(
                "Round {} of the review. The implementer worked on the findings of the last round. Check each of them, and the changes since; do not repeat the whole review.\n\n## Findings of the last round\n\n",
                self.round
            ));
            for finding in self.earlier {
                text.push_str(&format!("- {}\n", finding.text().replace('\n', "\n  ")));
            }
            text.push('\n');
        } else {
            text.push_str("Review the implementation of the specification below. The harness gathered this from the specification, the files and the recorded checks.\n\n");
        }
        if self.mode == Mode::Adversarial {
            text.push_str("This is an adversarial review: search hard for significant defects and missing behaviour in the focus area, and read the AdversarialReview guidance.\n\n");
        }
        text.push_str("## Checks that the harness recorded\n\n");
        if self.brief.is_some_and(|b| b.verification == crate::brief::Verification::Skip) {
            text.push_str("Verification was skipped by request of the user. Report verification gaps as skipped by request.\n");
        }
        if self.checks.is_empty() {
            text.push_str("No check ran.\n\n");
        } else {
            for (command, passed) in self.checks {
                text.push_str(&format!("- `{command}`: {}\n", if *passed { "passed" } else { "failed" }));
            }
            text.push('\n');
        }
        // piton: IndependentReview.context
        text.push_str(self.facts);
        text.push_str("An outcome that no check above observed is unknown. Report it as unverified, not as met or as a defect.\n\n");
        text.push_str("## Changes\n\n");
        text.push_str(self.changes);
        text.push_str("\n\n");
        text.push_str(self.specification);
        text
    }
}

/// The most bytes of differences that the reviewer gets in its first
/// message. It reads the rest with its tools.
pub const CHANGES_LIMIT: usize = 48_000;

/// The differences of the changed files. The earlier text of a file comes
/// from the copy that the harness kept before the first edit, else from
/// git, else it is unknown. Returns the text and the count of changed
/// lines.
pub fn changes(root: &std::path::Path, files: &[String], originals: &std::collections::BTreeMap<String, Option<String>>, limit: usize) -> (String, usize) {
    let mut text = String::new();
    let mut lines = 0;
    let mut omitted = Vec::new();
    for file in files {
        let after = std::fs::read(root.join(file)).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
        let before: Option<Option<String>> = match originals.get(file) {
            Some(original) => Some(original.clone()),
            None => git_text(root, file),
        };
        let section = match (&before, &after) {
            (Some(before), after) => {
                let old = before.as_deref().unwrap_or("");
                let new = after.as_deref().unwrap_or("");
                let diff = similar::TextDiff::from_lines(old, new);
                lines += diff.iter_all_changes().filter(|c| c.tag() != similar::ChangeTag::Equal).count();
                let state = match (before.is_some(), after.is_some()) {
                    (false, _) => " (new file)",
                    (_, false) => " (deleted)",
                    _ => "",
                };
                format!("### {file}{state}\n\n```diff\n{}```\n\n", diff.unified_diff().context_radius(3).header(&format!("a/{file}"), &format!("b/{file}")))
            }
            (None, Some(after)) => {
                lines += after.lines().count();
                format!("### {file} (the harness has no earlier text; the whole file follows)\n\n```\n{after}\n```\n\n")
            }
            (None, None) => format!("### {file} (deleted; the harness has no earlier text)\n\n"),
        };
        if text.len() + section.len() > limit {
            omitted.push(file.clone());
        } else {
            text.push_str(&section);
        }
    }
    if !omitted.is_empty() {
        text.push_str(&format!("Not shown here because of size (read them with the tools): {}.\n", omitted.join(", ")));
    }
    if files.is_empty() {
        text.push_str("No implementation file changed.\n");
    }
    (text, lines)
}

/// The text of a file at HEAD, when git tracks it. `Some(None)` means that
/// git has no such file at HEAD, so the file is new.
fn git_text(root: &std::path::Path, file: &str) -> Option<Option<String>> {
    if !root.join(".git").exists() {
        return None;
    }
    let output = std::process::Command::new("git").arg("-C").arg(root).arg("show").arg(format!("HEAD:{file}")).env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default()).output().ok()?;
    if output.status.success() {
        Some(Some(String::from_utf8_lossy(&output.stdout).into_owned()))
    } else {
        let tracked = std::process::Command::new("git").arg("-C").arg(root).args(["rev-parse", "--verify", "HEAD"]).env_clear().env("PATH", std::env::var_os("PATH").unwrap_or_default()).output().ok()?;
        tracked.status.success().then_some(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_review_decision() {
        let small = Scope { files: vec!["src/a.rs".into()], lines: 20, declarations: vec!["Task".into()] };
        assert!(!decide(Mode::Auto, false, &small).0);
        assert!(decide(Mode::Auto, true, &small).0);
        assert!(decide(Mode::Always, false, &small).0);
        assert!(!decide(Mode::Explicit, false, &small).0);
        let risky = Scope { files: vec!["src/auth/session.rs".into()], lines: 5, declarations: Vec::new() };
        let (review, why) = decide(Mode::Auto, false, &risky);
        assert!(review && why.contains("auth"), "{why}");
        let large = Scope { files: vec!["a".into()], lines: 250, declarations: Vec::new() };
        assert!(decide(Mode::Auto, false, &large).0);
    }

    #[test]
    fn findings() {
        let (summary, findings) = parse(&json!({"summary": "ok", "findings": [{"category": "missing", "significance": "high", "location": "src/a.rs:4", "condition": "x", "evidence": "a.rs:4 returns early", "explanation": "x"}]})).unwrap();
        assert_eq!(summary, "ok");
        assert!(findings[0].actionable());
        assert_eq!(findings[0].key(), "|src/a.rs|x");
        // piton: IndependentReview.findings
        // A claim without its condition or its evidence, verification that
        // could not run, and a preference stay apart from a defect.
        let standing = |value: Value| parse(&json!({"summary": "ok", "findings": [value]})).unwrap().1[0].standing();
        assert_eq!(standing(json!({"category": "defect", "significance": "high", "explanation": "it looks wrong"})), Standing::Unsupported);
        assert_eq!(standing(json!({"category": "defect", "significance": "high", "condition": "an empty list", "explanation": "it panics"})), Standing::Unsupported);
        assert_eq!(standing(json!({"category": "blocked", "significance": "high", "explanation": "no display to render a frame"})), Standing::Blocked);
        assert_eq!(standing(json!({"category": "improvement", "significance": "medium", "condition": "always", "evidence": "style", "explanation": "a different blur radius"})), Standing::Advisory);
        // Two defects of one function, with different conditions, stay two.
        let two = |condition: &str| Finding { category: "defect".into(), significance: "high".into(), declaration: "Todo.RippleIsARing".into(), location: "src/ripple.rs:3".into(), condition: condition.into(), explanation: "wrong".into(), evidence: String::new(), correction: String::new(), id: String::new() };
        assert_ne!(two("a ticked row").key(), two("a radius larger than the row").key());
        assert_eq!(two("A ticked row.").key(), two("a ticked row").key());
        assert!(parse(&json!({"summary": "ok", "findings": [{"category": "x", "significance": "huge", "explanation": "x"}]})).is_err());
        assert!(parse(&json!({"summary": "", "findings": []})).is_err());
    }
}
