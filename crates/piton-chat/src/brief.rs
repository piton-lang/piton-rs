//! The execution brief.
//!
//! piton: ExecutionBrief
//!
//! The brief holds the instructions of the user for the current operation,
//! such as to skip the tests or not to commit. They are not requirements of
//! the software, so they never go into the specification. The author sets
//! the brief with `set_execution_brief`. The harness gives it to the
//! implementer and the reviewer at the end of their system prompt, and it
//! enforces each field that has a deterministic meaning.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// The tool that sets the brief, in the specification context.
pub const TOOL: &str = "set_execution_brief";

/// The message that asks for the report when the user gives no other one.
// piton: ExecutionBrief.interface
pub const REPORT: &str = "The work ends here. Change nothing. Give the outstanding work to begin_implementation for its final accounting, then tell me which declarations are recorded as implemented, which stay outstanding and why.";

/// The depth of verification that the user wants.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Verification {
    #[default]
    Normal,
    /// No tests or lints. A build is permitted.
    Skip,
    /// No full suite: a test command needs a filter.
    Narrow,
    Thorough,
}

/// Which commands may run at all.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Execution {
    #[default]
    Any,
    /// Only build commands.
    Build,
    /// No command.
    None,
}

impl Verification {
    pub fn as_str(self) -> &'static str {
        match self {
            Verification::Normal => "normal",
            Verification::Skip => "skip",
            Verification::Narrow => "narrow",
            Verification::Thorough => "thorough",
        }
    }
}

/// The brief of one operation.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Brief {
    pub verification: Verification,
    pub execution: Execution,
    /// The operation changes only the specification: no handoff.
    pub specification_only: bool,
    /// The user ended the work: only the final accounting remains.
    pub report_only: bool,
    pub no_commit: bool,
    pub no_install: bool,
    pub no_deploy: bool,
    pub no_paid_review: bool,
    /// Paths or globs that the implementation may change. Empty means all.
    pub scope: Vec<String>,
    /// A review mode for this operation.
    pub review: Option<String>,
    /// The area of a thorough or adversarial review.
    pub focus: Option<String>,
    /// What this operation puts first, in the words of the user. It leads
    /// the guidance of the operation and never becomes a requirement.
    pub priority: Option<String>,
    /// Other instructions, in the words of the user.
    pub notes: Vec<String>,
    /// The brief holds until the user changes it.
    pub persistent: bool,
}

impl Brief {
    pub fn is_empty(&self) -> bool {
        *self == Brief::default()
    }

    /// The brief from the input of `set_execution_brief`. An unknown value
    /// is an error, so the author learns that it did not apply.
    pub fn from_input(input: &Value) -> Result<Brief, String> {
        let mut brief = Brief::default();
        if let Some(value) = input.get("verification").and_then(Value::as_str) {
            brief.verification = match value {
                "normal" => Verification::Normal,
                "skip" => Verification::Skip,
                "narrow" => Verification::Narrow,
                "thorough" => Verification::Thorough,
                other => return Err(format!("verification `{other}` is not normal, skip, narrow or thorough")),
            };
        }
        if let Some(value) = input.get("execution").and_then(Value::as_str) {
            brief.execution = match value {
                "any" => Execution::Any,
                "build" => Execution::Build,
                "none" => Execution::None,
                other => return Err(format!("execution `{other}` is not any, build or none")),
            };
        }
        let flag = |key: &str| input.get(key).and_then(Value::as_bool).unwrap_or(false);
        brief.no_commit = flag("no_commit");
        brief.no_install = flag("no_install");
        brief.no_deploy = flag("no_deploy");
        brief.no_paid_review = flag("no_paid_review");
        brief.persistent = flag("persistent");
        brief.specification_only = flag("specification_only");
        brief.report_only = flag("report_only");
        let list = |key: &str| -> Vec<String> {
            match input.get(key) {
                Some(Value::Array(items)) => items.iter().filter_map(Value::as_str).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect(),
                Some(Value::String(one)) if !one.trim().is_empty() => vec![one.trim().to_string()],
                _ => Vec::new(),
            }
        };
        brief.scope = list("scope").into_iter().map(|p| p.trim_start_matches("./").to_string()).collect();
        brief.notes = list("notes");
        if let Some(mode) = input.get("review").and_then(Value::as_str).filter(|m| !m.is_empty()) {
            if crate::review::Mode::parse(mode).is_none() {
                return Err(format!("review `{mode}` is not off, auto, always, explicit or adversarial"));
            }
            brief.review = Some(mode.to_string());
        }
        brief.focus = input.get("focus").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        brief.priority = input.get("priority").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        for pattern in &brief.scope {
            globset::Glob::new(pattern).map_err(|e| format!("scope `{pattern}` is not a valid glob: {e}"))?;
        }
        Ok(brief)
    }

    /// The brief as text for a system prompt. Each line is one instruction.
    pub fn text(&self) -> String {
        let mut lines = vec!["These are instructions of the user for this operation only. They are not requirements of the software.".to_string()];
        match self.verification {
            Verification::Skip => lines.push("- Tests: skipped by request. Do not run tests or lints; a build is permitted. Say that tests were skipped.".into()),
            Verification::Narrow => lines.push("- Tests: no full suite. Run only tests that a filter selects.".into()),
            Verification::Thorough => lines.push("- Verification: thorough. The user wants verification beyond the usual depth.".into()),
            Verification::Normal => {}
        }
        match self.execution {
            Execution::Build => lines.push("- Commands: only builds may run.".into()),
            Execution::None => lines.push("- Commands: none may run. Say what stays unverified.".into()),
            Execution::Any => {}
        }
        if self.specification_only {
            lines.push("- This operation changes only the specification.".into());
        }
        if self.report_only {
            lines.push("- The user ended the work. Change nothing and run nothing. Read what you need, then report the state that exists.".into());
        }
        if self.no_commit {
            lines.push("- Do not commit, tag or push.".into());
        }
        if self.no_install {
            lines.push("- Do not install the application or packages outside the project.".into());
        }
        if self.no_deploy {
            lines.push("- Do not deploy or publish.".into());
        }
        if self.no_paid_review {
            lines.push("- No paid review.".into());
        }
        if !self.scope.is_empty() {
            lines.push(format!("- Change only these paths: {}.", self.scope.join(", ")));
        }
        if let Some(mode) = &self.review {
            lines.push(format!("- Review: {mode}."));
        }
        if let Some(priority) = &self.priority {
            lines.push(format!("- Priority of this operation: {priority}."));
        }
        if let Some(focus) = &self.focus {
            lines.push(format!("- Focus: {focus}."));
        }
        for note in &self.notes {
            lines.push(format!("- {note}"));
        }
        lines.join("\n")
    }

    /// A short line for the status and the transcript.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.verification != Verification::Normal {
            parts.push(format!("verification {}", self.verification.as_str()));
        }
        match self.execution {
            Execution::Build => parts.push("build only".into()),
            Execution::None => parts.push("no commands".into()),
            Execution::Any => {}
        }
        if self.specification_only {
            parts.push("specification only".into());
        }
        if self.report_only {
            parts.push("report only".into());
        }
        for (flag, name) in [(self.no_commit, "no commit"), (self.no_install, "no install"), (self.no_deploy, "no deploy"), (self.no_paid_review, "no paid review")] {
            if flag {
                parts.push(name.to_string());
            }
        }
        if !self.scope.is_empty() {
            parts.push(format!("scope {}", self.scope.join(", ")));
        }
        if let Some(mode) = &self.review {
            parts.push(format!("review {mode}"));
        }
        if !self.notes.is_empty() {
            parts.push(format!("{} note{}", self.notes.len(), if self.notes.len() == 1 { "" } else { "s" }));
        }
        if self.persistent {
            parts.push("persistent".into());
        }
        if parts.is_empty() {
            "empty".into()
        } else {
            parts.join(" · ")
        }
    }

    /// The refusal of a command that the brief forbids, or `None`. The
    /// check reads the words of the command; it cannot see what a script
    /// does.
    pub fn refuse_command(&self, command: &str, project: &[crate::checks::ProjectCheck]) -> Option<String> {
        // piton: ExecutionBrief.enforcement
        // Each command of a compound line counts, also inside sh -c.
        if self.execution == Execution::None {
            return Some("the user asked that no command runs in this operation".into());
        }
        for segment in segments(command) {
            let checks: Vec<_> = crate::checks::parts_with(&segment, project).into_iter().map(|p| p.purpose).filter(|p| p.is_check()).collect();
            let building = !checks.is_empty() && checks.iter().all(|p| *p == crate::checks::Purpose::Build);
            let testing = !checks.is_empty() && !building;
            if self.execution == Execution::Build && !building {
                return Some(format!("the user permitted only builds in this operation, and `{segment}` is not a build"));
            }
            if self.verification == Verification::Skip && testing {
                return Some("the user asked to skip tests for this operation; a build is permitted".into());
            }
            if self.verification == Verification::Narrow && testing && full_suite(&segment) {
                return Some("the user asked for no full test suite in this operation; give a filter that selects the relevant tests".into());
            }
        }
        segments(command).iter().chain(std::iter::once(&command.to_string())).find_map(|segment| self.refuse_words(segment))
    }

    /// The refusal of the words of one command: commit, install or deploy.
    fn refuse_words(&self, command: &str) -> Option<String> {
        let lower = command.to_lowercase();
        let words: Vec<&str> = lower.split(|c: char| c.is_whitespace() || c == ';' || c == '&' || c == '|' || c == '(' || c == ')').filter(|w| !w.is_empty()).collect();
        let has = |sequence: &[&str]| words.windows(sequence.len()).any(|w| w == sequence);
        if self.no_commit && ["commit", "push", "tag", "merge", "rebase", "cherry-pick", "am"].iter().any(|verb| has(&["git", verb])) {
            return Some("the user asked not to commit in this operation".into());
        }
        if self.no_install {
            let install = has(&["cargo", "install"])
                || has(&["xtask", "install"])
                || has(&["make", "install"])
                || has(&["pip", "install"])
                || has(&["pip3", "install"])
                || has(&["brew", "install"])
                || words.contains(&"apt") && words.contains(&"install")
                || (has(&["npm", "install"]) || has(&["npm", "i"]) || has(&["pnpm", "add"]) || has(&["yarn", "global"])) && (words.contains(&"-g") || words.contains(&"--global") || words.contains(&"global"));
            if install {
                return Some("the user asked not to install in this operation".into());
            }
        }
        if self.no_deploy {
            let deploy = has(&["cargo", "publish"])
                || has(&["npm", "publish"])
                || has(&["pnpm", "publish"])
                || has(&["yarn", "publish"])
                || has(&["twine", "upload"])
                || has(&["docker", "push"])
                || has(&["kubectl", "apply"])
                || has(&["terraform", "apply"])
                || has(&["fly", "deploy"])
                || has(&["flyctl", "deploy"])
                || words.first().is_some_and(|w| *w == "vercel" || *w == "netlify")
                || words.contains(&"deploy");
            if deploy {
                return Some("the user asked not to deploy or publish in this operation".into());
            }
        }
        None
    }

    /// The refusal of an edit outside the scope, or `None`.
    pub fn refuse_path(&self, path: &str) -> Option<String> {
        if self.scope.is_empty() {
            return None;
        }
        let path = path.trim_start_matches("./");
        let inside = self.scope.iter().any(|pattern| {
            let prefix = pattern.trim_end_matches('/');
            path == prefix
                || path.starts_with(&format!("{prefix}/"))
                || globset::Glob::new(pattern).ok().is_some_and(|g| g.compile_matcher().is_match(path))
        });
        (!inside).then(|| format!("the user restricted this operation to {}, and {path} is outside", self.scope.join(", ")))
    }

    /// The tool definition of `set_execution_brief`.
    pub fn tool_spec() -> crate::provider::ToolSpec {
        crate::provider::ToolSpec {
            name: TOOL.into(),
            description: "Record instructions of the user about this operation, not about the software: skip tests, do not commit, do not install, do not deploy, change only some paths, review mode or focus. The harness gives the brief to the implementer and the reviewer and enforces what it can. Call it before begin_implementation, only for what the user said, at the strength they said it. Each call replaces the brief. Never put product requirements here; they belong in the specification.".into(),
            schema: json!({
                "type": "object",
                "properties": {
                    "verification": {"type": "string", "enum": ["normal", "skip", "narrow", "thorough"], "description": "skip: no tests or lints, builds permitted; narrow: no full test suite; thorough: especially careful verification"},
                    "execution": {"type": "string", "enum": ["any", "build", "none"], "description": "build: only builds may run; none: no command may run"},
                    "specification_only": {"type": "boolean", "description": "true when the user asked for a change of the specification and no implementation"},
                    "report_only": {"type": "boolean", "description": "true when the user ended the work and asks only for a report of it; then no edit, command or repair runs in this turn, and begin_implementation takes the outstanding work to its final accounting"},
                    "no_commit": {"type": "boolean"},
                    "no_install": {"type": "boolean"},
                    "no_deploy": {"type": "boolean"},
                    "no_paid_review": {"type": "boolean"},
                    "scope": {"type": "array", "items": {"type": "string"}, "description": "paths or globs that the implementation may change, when the user restricted it"},
                    "review": {"type": "string", "enum": ["off", "auto", "always", "explicit", "adversarial"], "description": "a review mode the user asked for in this operation"},
                    "focus": {"type": "string", "description": "the area of a thorough or adversarial review"},
                    "priority": {"type": "string", "description": "what the user puts first in this operation only, in their words, such as to work only on the animation now; a lasting priority of the product goes into the specification"},
                    "notes": {"type": "array", "items": {"type": "string"}, "description": "other narrow instructions about this operation, in the user's words"},
                    "persistent": {"type": "boolean", "description": "true only when the user said these hold until they change them"}
                },
                "additionalProperties": false
            }),
        }
    }
}

/// The commands of a command line: split at ;, &&, || and |, and the text
/// of each `sh -c` or `bash -c` as more commands.
pub fn segments(command: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in command.split(['\n', ';', '|', '&']) {
        let part = part.trim().trim_matches(['(', ')']).trim();
        if part.is_empty() {
            continue;
        }
        let inner = ["sh -c ", "bash -c ", "zsh -c "].iter().find_map(|p| part.strip_prefix(p));
        match inner {
            Some(rest) => out.extend(segments(rest.trim().trim_matches(['"', '\''])).into_iter()),
            None => out.push(part.to_string()),
        }
    }
    out
}

/// True for a test command without a filter: it runs the full suite.
fn full_suite(segment: &str) -> bool {
    let words: Vec<&str> = segment.split_whitespace().collect();
    let Some(at) = words.iter().position(|w| ["test", "pytest", "jest", "vitest", "nextest"].contains(w)) else { return false };
    let rest = &words[at + 1..];
    let mut filtered = false;
    let mut skip_value = false;
    for word in rest {
        if *word == "--" {
            break;
        }
        if skip_value {
            skip_value = false;
            continue;
        }
        if ["-p", "--package", "--test", "-k", "--lib", "--bin", "-t"].contains(word) {
            filtered = filtered || matches!(*word, "--test" | "-k" | "-t");
            skip_value = !matches!(*word, "--lib");
            continue;
        }
        if !word.starts_with('-') && *word != "run" {
            filtered = true;
        }
    }
    !filtered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforcement() {
        let brief = Brief::from_input(&json!({"verification": "skip", "no_commit": true, "no_install": true, "no_deploy": true, "scope": ["src/render/"]})).unwrap();
        assert!(brief.refuse_command("cargo test", &[]).is_some());
        assert!(brief.refuse_command("cargo build", &[]).is_none());
        assert!(brief.refuse_command("cargo build && cargo test", &[]).is_some(), "each command of a compound line counts");
        assert!(brief.refuse_command("sh -c 'cargo test -q'", &[]).is_some(), "and the text of sh -c");
        assert!(brief.refuse_command("sh -c 'git commit -am x'", &[]).is_some(), "a nested commit");
        assert!(brief.refuse_command("git add . && git commit -m x", &[]).is_some());
        assert!(brief.refuse_command("git status", &[]).is_none());
        assert!(brief.refuse_command("cargo install --path .", &[]).is_some());
        assert!(brief.refuse_command("npm install", &[]).is_none(), "a local install of dependencies is not an install of the application");
        assert!(brief.refuse_command("npm i -g x", &[]).is_some());
        assert!(brief.refuse_command("cargo publish", &[]).is_some());
        assert!(brief.refuse_path("src/render/glass.rs").is_none());
        assert!(brief.refuse_path("src/main.rs").is_some());
        assert!(Brief::from_input(&json!({"verification": "never"})).is_err());
        assert!(Brief::from_input(&json!({"review": "sometimes"})).is_err());
        assert!(brief.text().contains("skipped by request"));
        let narrow = Brief::from_input(&json!({"verification": "narrow"})).unwrap();
        assert!(narrow.refuse_command("cargo test", &[]).is_some());
        assert!(narrow.refuse_command("cargo test -p todo ripple", &[]).is_none());
        assert!(narrow.refuse_command("cargo build", &[]).is_none());
        let build = Brief::from_input(&json!({"execution": "build"})).unwrap();
        assert!(build.refuse_command("cargo build --release", &[]).is_none());
        assert!(build.refuse_command("./scripts/check.sh", &[]).is_some(), "a script is not known to be a build");
        let none = Brief::from_input(&json!({"execution": "none"})).unwrap();
        assert!(none.refuse_command("ls", &[]).is_some());
    }
}
