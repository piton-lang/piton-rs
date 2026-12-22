//! The operation memory: the state that continues an operation without
//! its whole conversation.
//!
//! The memory holds the requests of the user and the notes of the agent:
//! discoveries, failed approaches and the next step. The changed files and
//! the last failures come from the records of the harness when the memory
//! renders. Thus the memory never becomes a second record of what the
//! harness already knows.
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
    /// The role of the agent that wrote it.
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
}

/// The most requests that the memory keeps.
const REQUESTS: usize = 24;
/// The most bytes of one request that the memory keeps.
const REQUEST_LIMIT: usize = 8000;

/// The facts of the harness that a render shows beside the notes.
#[derive(Debug, Clone, Default)]
pub struct Facts {
    /// The changed files with their current revisions.
    pub changed: Vec<(String, String)>,
    /// The last failures: the result id, the summary and the diagnostic.
    pub failures: Vec<(String, String, String)>,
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

    /// Records a note from the input of the note tool. `fingerprints` gives
    /// the current fingerprint of each declaration by its short name.
    pub fn record(&mut self, role: &str, input: &Value, root: &Path, fingerprints: &BTreeMap<String, String>) -> ToolOutput {
        let Some(kind) = input.get("kind").and_then(Value::as_str).and_then(Kind::parse) else {
            return ToolOutput::error(TOOL, "give kind: discovery, failed or next");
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

    /// The memory as the model reads it after a renewal: facts of the
    /// harness first, then the notes of the role as its own account.
    // piton: ContextRenewal.memory
    pub fn render(&self, role: &str, facts: &Facts, root: &Path, fingerprints: &BTreeMap<String, String>) -> String {
        let mut out = String::from("## Operation memory\n\n");
        let mut observed = Vec::new();
        if !facts.changed.is_empty() {
            let files: Vec<String> = facts.changed.iter().map(|(p, r)| format!("{p} @{}", &r[..r.len().min(10)])).collect();
            observed.push(format!("Files changed in this session: {}", files.join(", ")));
        }
        for (rid, summary, diagnostic) in &facts.failures {
            observed.push(format!("Failure {rid}: {summary}{}", if diagnostic.is_empty() { String::new() } else { format!(" — {diagnostic}") }));
        }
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
        description: "Record one engineering conclusion that the work needs later: a discovery, a failed approach with its cause, or the next step. The note survives a renewal of the context; the conversation may not. Use it rarely, for what is not obvious from the code.".into(),
        schema: json!({
            "type": "object",
            "properties": {
                "kind": {"type": "string", "enum": ["discovery", "failed", "next"]},
                "subject": {"type": "string", "description": "a few words; a later note with the same subject replaces this one"},
                "text": {"type": "string", "description": "the conclusion in one or two sentences"},
                "files": {"type": "array", "items": {"type": "string"}, "description": "files that the note rests on"},
                "declarations": {"type": "array", "items": {"type": "string"}, "description": "specification declarations that the note rests on"}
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
            memory.record("author", &json!({"kind": "discovery", "subject": format!("s{i}"), "text": "x"}), &root, &none);
        }
        assert_eq!(memory.of("author").count(), DISCOVERIES);
        memory.record("author", &json!({"kind": "discovery", "subject": "S19", "text": "replaced"}), &root, &none);
        assert_eq!(memory.of("author").count(), DISCOVERIES);
        assert!(memory.of("author").any(|n| n.text == "replaced"));
        memory.record("author", &json!({"kind": "next", "text": "a"}), &root, &none);
        memory.record("author", &json!({"kind": "next", "text": "b"}), &root, &none);
        assert_eq!(memory.of("author").filter(|n| n.kind == Kind::Next).count(), 1);
        assert!(memory.record("author", &json!({"kind": "maybe", "text": "a"}), &root, &none).is_error);
    }
}
