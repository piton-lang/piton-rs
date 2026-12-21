//! The operation memory: the state that continues an operation without
//! its whole conversation.
//!
//! The memory holds only the notes of the agents: discoveries, failed
//! approaches and the next step. Each other part comes from the records of
//! the harness when the memory renders: the objective, the governing
//! declarations, the changed files, the checks, the failures, the findings
//! and the patterns of the progress monitor. Thus the memory never becomes a second record of what
//! the harness already knows.
//!
//! A note is the account of an agent. The render marks it so, and keeps it
//! apart from the facts of the harness. A note never makes work complete.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::tools::ToolOutput;

/// The name of the tool that records a note.
pub const TOOL: &str = "note";

// piton: ChatLimits.context
/// The most notes of each kind that the memory keeps for one role.
const DISCOVERIES: usize = crate::limits::CONTEXT_DISCOVERIES;
const FAILED: usize = crate::limits::CONTEXT_FAILED_APPROACHES;
/// The most characters of the text of a note.
const TEXT_LIMIT: usize = 400;
const SUBJECT_LIMIT: usize = 80;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Discovery,
    Failed,
    Next,
}

impl Kind {
    fn parse(text: &str) -> Option<Kind> {
        match text.trim().to_lowercase().as_str() {
            "discovery" | "fact" | "finding" => Some(Kind::Discovery),
            "failed" | "failure" | "failed approach" => Some(Kind::Failed),
            "next" | "next step" => Some(Kind::Next),
            _ => None,
        }
    }

    fn limit(self) -> usize {
        match self {
            Kind::Discovery => DISCOVERIES,
            Kind::Failed => FAILED,
            Kind::Next => 1,
        }
    }
}

/// One note of an agent.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Note {
    pub kind: Kind,
    /// A short name. A later note with the same kind and subject replaces
    /// this one.
    pub subject: String,
    pub text: String,
    /// The files and declarations that the note rests on, each with its
    /// revision or fingerprint when the agent wrote the note.
    #[serde(default)]
    pub basis: Vec<(String, String)>,
    /// The role of the agent that wrote it: author, implementer or reviewer.
    pub role: String,
    /// The order of the notes.
    pub seq: usize,
}

/// The notes of a session. The session file records each change.
// piton: ContextRenewal.memory
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Memory {
    pub notes: Vec<Note>,
    seq: usize,
    /// The requests of the user in this session, word for word, oldest
    /// first. A renewal of the author gives them back.
    #[serde(default)]
    pub requests: Vec<String>,
    /// The outcomes of the handoffs of this session, in words.
    #[serde(default)]
    pub outcomes: Vec<String>,
    /// The operational state of the implementation, for a resume.
    #[serde(default)]
    pub operations: Operations,
}

// piton: ContextRenewal.memory
/// The operational state of the implementation that an interruption, a
/// restart or a resume must not lose. Each part names its basis.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Operations {
    pub objective: String,
    /// The declarations that are still open.
    pub open: Vec<String>,
    pub last_action: Option<String>,
    /// The unresolved failures: summary, diagnostic, and the files with
    /// their revisions when the failure came.
    pub failures: Vec<(String, String, Vec<(String, String)>)>,
    /// The patterns of the monitor in words, and the declarations with
    /// their fingerprints that the work rested on.
    pub patterns: Vec<String>,
    pub declarations: Vec<(String, String)>,
    pub launch: Option<String>,
    pub capture: Option<String>,
    pub inputs: Vec<String>,
    pub last_capture: Option<(String, bool)>,
    /// The revision of the environment facts that the commands rest on.
    pub environment: String,
}

// piton: ChatLimits.context
/// The most failures, patterns and other commands that the state keeps.
const SAVED_FAILURES: usize = crate::limits::CONTEXT_SAVED_FAILURES;
const SAVED_PATTERNS: usize = crate::limits::CONTEXT_SAVED_PATTERNS;
const SAVED_INPUTS: usize = crate::limits::CONTEXT_SAVED_COMMANDS;
const SAVED_TEXT: usize = 300;

/// The words in a variable name that suggest a secret value.
const SECRET_WORDS: &[&str] = &["KEY", "TOKEN", "SECRET", "PASSWORD", "PASSWD", "AUTH", "CREDENTIAL", "COOKIE", "SESSION"];

// piton: ContextRenewal.memory
/// A command without values that look secret: an assignment to a variable
/// whose name suggests a secret, the value after a flag or a word such as
/// `--token` or `Bearer`, and long opaque values become `<hidden>`.
pub fn sanitize(command: &str) -> String {
    let secret_name = |name: &str| {
        let upper = name.trim_start_matches('-').to_ascii_uppercase().replace('-', "_");
        SECRET_WORDS.iter().any(|w| upper.contains(w))
    };
    let opaque = |word: &str| {
        let word = word.trim_matches(|c| c == '"' || c == '\'');
        word.len() >= 32 && !word.contains('/') && word.chars().all(|c| c.is_ascii_alphanumeric() || "_-+=.".contains(c)) && word.chars().any(|c| c.is_ascii_digit()) && word.chars().any(|c| c.is_ascii_alphabetic())
    };
    let mut out: Vec<String> = Vec::new();
    let mut hide_next = false;
    for word in command.split(' ') {
        if hide_next && !word.is_empty() {
            out.push("<hidden>".into());
            hide_next = false;
            continue;
        }
        if let Some((name, value)) = word.split_once('=') {
            if !value.is_empty() && (secret_name(name) || opaque(value)) {
                out.push(format!("{name}=<hidden>"));
                continue;
            }
        }
        if (word.starts_with('-') && secret_name(word)) || word.eq_ignore_ascii_case("bearer") || word.eq_ignore_ascii_case("basic") {
            out.push(word.to_string());
            hide_next = true;
            continue;
        }
        if opaque(word) {
            out.push("<hidden>".into());
            continue;
        }
        out.push(word.to_string());
    }
    clip(&out.join(" "), SAVED_TEXT)
}

/// The revision of the environment facts that kept commands rest on: the
/// display facts and the dependency lock files. No other variable.
pub fn environment(root: &Path) -> String {
    let mut bytes = crate::card::display_facts().unwrap_or_default().into_bytes();
    for lock in ["Cargo.lock", "package-lock.json", "pnpm-lock.yaml", "yarn.lock", "poetry.lock", "uv.lock", "go.sum"] {
        if let Ok(content) = std::fs::read(root.join(lock)) {
            bytes.extend_from_slice(lock.as_bytes());
            bytes.extend(content);
        }
    }
    piton_source::revision(&bytes)
}

impl Operations {
    pub fn is_empty(&self) -> bool {
        *self == Operations::default() || (self.objective.is_empty() && self.failures.is_empty() && self.patterns.is_empty() && self.launch.is_none() && self.capture.is_none() && self.last_action.is_none())
    }

    /// Bounds the state and hides secret values of its commands.
    pub fn bound(&mut self) {
        self.failures.truncate(SAVED_FAILURES);
        for (summary, diagnostic, _) in &mut self.failures {
            *summary = clip(summary, SAVED_TEXT);
            *diagnostic = clip(diagnostic, SAVED_TEXT);
        }
        if self.patterns.len() > SAVED_PATTERNS {
            self.patterns.drain(..self.patterns.len() - SAVED_PATTERNS);
        }
        for pattern in &mut self.patterns {
            *pattern = sanitize(pattern);
        }
        if self.inputs.len() > SAVED_INPUTS {
            self.inputs.drain(..self.inputs.len() - SAVED_INPUTS);
        }
        self.launch = self.launch.as_deref().map(sanitize);
        self.capture = self.capture.as_deref().map(sanitize);
        self.inputs = self.inputs.iter().map(|c| sanitize(c)).collect();
        self.last_action = self.last_action.as_deref().map(sanitize);
        self.objective = clip(&self.objective, SAVED_TEXT);
        self.open.truncate(24);
    }

    /// Refreshes the state against the project now: patterns of earlier
    /// work leave when a declaration changed, and commands leave when the
    /// environment changed. Failures stay; the render marks them.
    pub fn refresh(&mut self, root: &Path, fingerprints: &BTreeMap<String, String>) {
        let changed = self.declarations.iter().any(|(name, then)| fingerprints.get(name).is_some_and(|now| now != then));
        if changed {
            self.patterns.clear();
            self.declarations.clear();
        }
        if !self.environment.is_empty() && self.environment != environment(root) {
            self.launch = None;
            self.capture = None;
            self.inputs.clear();
            self.last_capture = None;
            self.environment.clear();
        }
    }

    /// The state as facts for the next handoff, with the parts out of date
    /// marked. Empty when nothing holds.
    pub fn render(&self, root: &Path) -> String {
        let mut lines = Vec::new();
        if !self.objective.is_empty() {
            lines.push(format!("Objective of the interrupted work: {}", self.objective));
        }
        if !self.open.is_empty() {
            lines.push(format!("Declarations still open: {}", self.open.join(", ")));
        }
        if let Some(action) = &self.last_action {
            lines.push(format!("Last useful action: {action}"));
        }
        for (summary, diagnostic, basis) in &self.failures {
            let changed: Vec<&str> = basis.iter().filter(|(p, r)| revision_of(root, p) != *r).map(|(p, _)| p.as_str()).collect();
            let mark = if changed.is_empty() { String::new() } else { format!(" [may be out of date: {} changed since; run the check again]", changed.join(", ")) };
            let diagnostic = if diagnostic.is_empty() { String::new() } else { format!(" — {diagnostic}") };
            lines.push(format!("Unresolved failure: {summary}{diagnostic}{mark}"));
        }
        for pattern in &self.patterns {
            lines.push(format!("Repeated without progress before the interruption: {pattern}"));
        }
        if let Some(command) = &self.launch {
            lines.push(format!("Launch that worked: `{command}`"));
        }
        if let Some(command) = &self.capture {
            lines.push(format!("Capture that worked: `{command}`"));
        }
        if !self.inputs.is_empty() {
            lines.push(format!("Other commands that worked while the program ran: {}", self.inputs.iter().map(|c| format!("`{c}`")).collect::<Vec<_>>().join(", ")));
        }
        if let Some((path, fresh)) = &self.last_capture {
            lines.push(format!("Last capture: {path}, {}", if *fresh { "after the last change" } else { "older than the last change" }));
        }
        if lines.is_empty() {
            return String::new();
        }
        let mut out = String::from("State that the harness saved before the interruption (facts; the harness runs none of these commands):\n");
        for line in lines {
            out.push_str(&format!("- {line}\n"));
        }
        out
    }
}

/// The most requests and outcomes that the memory keeps.
const REQUESTS: usize = 24;
const OUTCOMES: usize = 12;
/// The most bytes of one request that the memory keeps.
const REQUEST_LIMIT: usize = 8000;

/// The facts of the harness that a render shows beside the notes.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    pub objective: String,
    /// Each governing declaration, its fingerprint, and true when it
    /// changed since the work started.
    pub governing: Vec<(String, String, bool)>,
    /// The changed files with their current revisions.
    pub changed: Vec<(String, String)>,
    /// The latest run of each check after the last change, and whether it
    /// passed.
    pub checks: Vec<(String, bool)>,
    /// Recent failures: the result id, the summary and the diagnostic.
    pub failures: Vec<(String, String, String)>,
    /// Unresolved review findings, in words.
    pub findings: Vec<String>,
    /// The patterns that the progress monitor found since the last
    /// progress. They are approaches that did not work.
    pub patterns: Vec<String>,
    /// Facts that the harness observed, such as a skipped activity.
    pub notes: Vec<String>,
}

/// The current revision of a file below `root`, or "deleted".
pub fn revision_of(root: &Path, path: &str) -> String {
    std::fs::read(root.join(path)).map(|b| piton_source::revision(&b)).unwrap_or_else(|_| "deleted".into())
}

fn clip(text: &str, limit: usize) -> String {
    let text = text.trim();
    if text.chars().count() <= limit {
        return text.to_string();
    }
    let mut out: String = text.chars().take(limit).collect();
    out.push('…');
    out
}

impl Memory {
    /// Adds a request of the user.
    pub fn add_request(&mut self, text: &str) {
        let text = text.trim();
        if text.is_empty() {
            return;
        }
        self.requests.push(clip(text, REQUEST_LIMIT));
        if self.requests.len() > REQUESTS {
            self.requests.remove(0);
        }
    }

    /// Adds the outcome of a handoff.
    pub fn add_outcome(&mut self, text: &str) {
        self.outcomes.push(clip(text, 600));
        if self.outcomes.len() > OUTCOMES {
            self.outcomes.remove(0);
        }
    }

    /// Records a note from the input of the note tool. `fingerprints` gives
    /// the current fingerprint of each declaration by its short name.
    pub fn record(&mut self, role: &str, input: &Value, root: &Path, fingerprints: &BTreeMap<String, String>) -> ToolOutput {
        let Some(kind) = input.get("kind").and_then(Value::as_str).and_then(Kind::parse) else {
            return ToolOutput::error(TOOL, "give kind: discovery, failed, next or focus");
        };
        let text = input.get("text").and_then(Value::as_str).unwrap_or("").trim();
        if text.is_empty() {
            return ToolOutput::error(TOOL, "give the text of the note: one conclusion, in one or two sentences");
        }
        let subject = input.get("subject").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).unwrap_or(match kind {
            Kind::Next => "next step",
            _ => text,
        });
        let strings = |key: &str| -> Vec<String> {
            input.get(key).and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect()
        };
        let mut basis: Vec<(String, String)> = strings("files").into_iter().map(|path| {
            let revision = revision_of(root, &path);
            (path, revision)
        }).collect();
        for name in strings("declarations") {
            let short = name.rsplit('#').next().unwrap_or(&name).to_string();
            if let Some(fingerprint) = fingerprints.get(&short) {
                basis.push((format!("#{short}"), fingerprint.clone()));
            }
        }
        let subject = clip(subject, SUBJECT_LIMIT);
        let note = Note { kind, subject: subject.clone(), text: clip(text, TEXT_LIMIT), basis, role: role.to_string(), seq: self.seq };
        self.seq += 1;
        let replaced = self.notes.iter().position(|n| n.role == role && n.kind == kind && n.subject.eq_ignore_ascii_case(&subject));
        let replaced = replaced.map(|i| self.notes.remove(i)).is_some();
        self.notes.push(note);
        // The oldest note of the kind leaves first.
        let limit = kind.limit();
        while self.notes.iter().filter(|n| n.role == role && n.kind == kind).count() > limit {
            let oldest = self.notes.iter().position(|n| n.role == role && n.kind == kind).unwrap();
            self.notes.remove(oldest);
        }
        let what = match kind {
            Kind::Discovery => "discovery",
            Kind::Failed => "failed approach",
            Kind::Next => "next step",
        };
        let summary = format!("noted {what}: {subject}");
        let content = format!("Noted the {what}{}. It survives a renewal of the context.", if replaced { ", in place of the earlier note on the same subject" } else { "" });
        ToolOutput::ok(summary, content)
    }

    /// The notes of a role.
    pub fn of<'a>(&'a self, role: &'a str) -> impl Iterator<Item = &'a Note> + 'a {
        self.notes.iter().filter(move |n| n.role == role)
    }

    /// Why a note is out of date, when a file or declaration of its basis
    /// changed.
    pub fn stale(note: &Note, root: &Path, fingerprints: &BTreeMap<String, String>) -> Option<String> {
        let changed: Vec<&str> = note
            .basis
            .iter()
            .filter(|(subject, revision)| match subject.strip_prefix('#') {
                Some(name) => fingerprints.get(name).is_some_and(|now| now != revision),
                None => revision_of(root, subject) != *revision,
            })
            .map(|(subject, _)| subject.trim_start_matches('#'))
            .collect();
        (!changed.is_empty()).then(|| format!("{} changed since", changed.join(", ")))
    }

    /// Removes the notes of a role that are out of date. A renewal calls it
    /// after the render, so a stale note shows once, marked.
    pub fn drop_stale(&mut self, role: &str, root: &Path, fingerprints: &BTreeMap<String, String>) -> usize {
        let before = self.notes.len();
        self.notes.retain(|n| n.role != role || Memory::stale(n, root, fingerprints).is_none());
        before - self.notes.len()
    }

    /// Ends the next step of a role, such as when the work that it named
    /// is done.
    pub fn clear_next(&mut self, role: &str) {
        self.notes.retain(|n| !(n.role == role && n.kind == Kind::Next));
    }

    /// The memory as the model reads it after a renewal: facts of the
    /// harness first, then the notes of the role as its own account.
    // piton: ContextRenewal.memory
    pub fn render(&self, role: &str, facts: &Facts, root: &Path, fingerprints: &BTreeMap<String, String>) -> String {
        let mut out = String::from("## Operation memory\n\n");
        let mut observed = Vec::new();
        if !facts.objective.is_empty() {
            observed.push(format!("Current objective: {}", facts.objective));
        }
        let changed: Vec<String> = facts.governing.iter().filter(|g| g.2).map(|g| g.0.clone()).collect();
        if !facts.governing.is_empty() {
            let names: Vec<String> = facts.governing.iter().map(|(n, f, _)| format!("{n} @{}", &f[..f.len().min(10)])).collect();
            observed.push(format!("Governing declarations: {}", names.join(", ")));
        }
        if !changed.is_empty() {
            observed.push(format!(
                "Changed in the specification since the work started: {}. Their current text is in this message; assumptions from before no longer hold",
                changed.join(", ")
            ));
        }
        if !facts.changed.is_empty() {
            let files: Vec<String> = facts.changed.iter().map(|(p, r)| format!("{p} @{}", &r[..r.len().min(10)])).collect();
            observed.push(format!("Files changed in this operation: {}", files.join(", ")));
        }
        if !facts.checks.is_empty() {
            let checks: Vec<String> = facts.checks.iter().map(|(c, ok)| format!("`{c}` {}", if *ok { "passed" } else { "failed" })).collect();
            observed.push(format!("Latest checks after the last change: {}", checks.join("; ")));
        }
        for (rid, summary, diagnostic) in &facts.failures {
            observed.push(format!("Failure {rid}: {summary}{}", if diagnostic.is_empty() { String::new() } else { format!(" — {diagnostic}") }));
        }
        for finding in &facts.findings {
            observed.push(format!("Unresolved finding: {finding}"));
        }
        for pattern in &facts.patterns {
            observed.push(format!("Repeated without progress, do not do it again: {pattern}"));
        }
        observed.extend(facts.notes.iter().cloned());
        if !observed.is_empty() {
            out.push_str("Observed by the harness:\n");
            for line in &observed {
                out.push_str(&format!("- {line}\n"));
            }
            out.push('\n');
        }
        let mut notes: Vec<&Note> = self.of(role).collect();
        notes.sort_by_key(|n| (n.kind as u8, n.seq));
        if !notes.is_empty() {
            out.push_str("Your own notes (your account, not verified by the harness):\n");
            for note in notes {
                let label = match note.kind {
                    Kind::Discovery => "discovery",
                    Kind::Failed => "failed approach",
                    Kind::Next => "next step",
                };
                let stale = Memory::stale(note, root, fingerprints).map(|why| format!(" [out of date: {why}]")).unwrap_or_default();
                out.push_str(&format!("- {label}, {}: {}{stale}\n", note.subject, note.text));
            }
            out.push('\n');
        }
        out
    }
}

/// The tool definition of `note`.
// piton: ContextRenewal.memory
pub fn tool_spec() -> crate::provider::ToolSpec {
    crate::provider::ToolSpec {
        name: TOOL.into(),
        description: "Record one engineering conclusion that the work needs later: a discovery, a failed approach with its cause, the next step, or the focus: the declarations that you work on now. The note survives a renewal of the context; the conversation may not. Use it rarely, for what is not obvious from the code.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": ["discovery", "failed", "next", "focus"]},
                "subject": {"type": "string", "description": "a few words; a later note with the same subject replaces this one"},
                "text": {"type": "string", "description": "the conclusion in one or two sentences"},
                "files": {"type": "array", "items": {"type": "string"}, "description": "files that the note rests on"},
                "declarations": {"type": "array", "items": {"type": "string"}, "description": "specification declarations that the note rests on; for focus, the declarations that you work on now"}
            },
            "required": ["kind", "text"],
            "additionalProperties": false
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_replace_by_subject_and_stay_bounded() {
        let root = std::env::temp_dir();
        let mut memory = Memory::default();
        let none = BTreeMap::new();
        for i in 0..20 {
            memory.record("implementer", &json!({"kind": "discovery", "subject": format!("s{i}"), "text": "x"}), &root, &none);
        }
        assert_eq!(memory.of("implementer").count(), DISCOVERIES);
        memory.record("implementer", &json!({"kind": "discovery", "subject": "S19", "text": "replaced"}), &root, &none);
        assert_eq!(memory.of("implementer").count(), DISCOVERIES);
        assert!(memory.of("implementer").any(|n| n.text == "replaced"));
        memory.record("implementer", &json!({"kind": "next", "text": "a"}), &root, &none);
        memory.record("implementer", &json!({"kind": "next", "text": "b"}), &root, &none);
        assert_eq!(memory.of("implementer").filter(|n| n.kind == Kind::Next).count(), 1);
        assert!(memory.record("implementer", &json!({"kind": "maybe", "text": "a"}), &root, &none).is_error);
    }
}
