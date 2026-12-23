//! The prompt that gives the specification to another coding agent, and the
//! record of that build.
//!
//! piton: BuildHandoff

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use piton_dev::baseline::Health;
use piton_query::diff::{self, Status};
use piton_query::snapshot::{DeclSnapshot, SpecSnapshot};
use serde::{Deserialize, Serialize};

use crate::ledger::{short, Ledger, Outcome};

/// The agents that `piton agent` starts with a first message, with their
/// labels. Kimi and Amp take no such message.
// piton: BuildHandoff.destinations
pub const AGENTS: &[(&str, &str)] = &[
    ("claude", "Claude Code"),
    ("codex", "Codex"),
    ("opencode", "OpenCode"),
    ("muse", "Muse"),
    ("agy", "Antigravity"),
    ("copilot", "GitHub Copilot"),
    ("grok", "Grok Build"),
    ("pi", "Pi"),
    ("droid", "Factory Droid"),
    ("qwen", "Qwen Code"),
    ("kilo", "Kilo Code"),
    ("kiro", "Kiro"),
    ("goose", "Goose"),
    ("cline", "Cline"),
];

/// The agents that can judge tests, as the test plugin runs them.
pub const JUDGES: &[&str] = &["claude", "codex", "opencode", "muse", "copilot", "grok", "pi", "droid", "qwen", "kilo"];

/// The program of an agent.
fn program(agent: &str) -> &str {
    if agent == "kiro" { "kiro-cli" } else { agent }
}

/// The place of the prompt in a command of the user.
const PLACE: &str = "$PROMPT";

/// The largest prompt in bytes. Windows permits 32 KiB for a command line.
const LIMIT: usize = 20_000;

/// The declarations that a build got, in the form that it got.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Build {
    pub keys: Vec<String>,
    pub snapshot: SpecSnapshot,
    /// The agent or the command that got the prompt.
    #[serde(default)]
    pub to: String,
    /// The files that git did not see as clean when the prompt went out.
    /// The build commit holds what changed since.
    // piton: BuildHandoff.completion
    #[serde(default)]
    pub files: Option<crate::history::Tree>,
}

/// A prompt that is ready to give.
#[derive(Debug, Clone)]
pub struct Handover {
    pub prompt: String,
    /// What the prompt covers, for the dialog.
    pub about: String,
    /// What a finished build records. A correction of a test has none.
    pub build: Option<Build>,
    /// The other choice of the dialog: only the differences of a comparison,
    /// or the whole specification again.
    // piton: BuildHandoff.destinations
    pub other: Option<Box<Handover>>,
    /// True for the prompt with only the differences.
    pub only: bool,
}

impl Handover {
    /// The other choice, which keeps this one as its own other choice.
    pub fn switch(mut self) -> Handover {
        match self.other.take() {
            Some(mut other) => {
                other.other = Some(Box::new(self));
                *other
            }
            None => self,
        }
    }

    /// The prompt with the text of the user.
    pub fn with(&self, extra: &str) -> String {
        match extra.trim() {
            "" => self.prompt.clone(),
            extra => format!("{}\n\nAlso, from the user: {extra}", self.prompt),
        }
    }
}

/// True for a test of `@piton/test`.
pub fn is_test(declaration: &DeclSnapshot, all: &SpecSnapshot) -> bool {
    let mut open: Vec<&str> = declaration.bases.iter().map(String::as_str).collect();
    let mut seen = BTreeSet::new();
    while let Some(base) = open.pop() {
        if base.ends_with("#Test") && !all.declarations.contains_key(base) {
            return true;
        }
        if seen.insert(base) {
            open.extend(all.declarations.get(base).into_iter().flat_map(|d| d.bases.iter().map(String::as_str)));
        }
    }
    false
}

/// The exported tests of the project, by name.
pub fn tests(current: &SpecSnapshot) -> Vec<&DeclSnapshot> {
    current.declarations.values().filter(|d| d.exported && !d.is_abstract && is_test(d, current)).collect()
}

/// The first sentence of the description of a declaration.
fn about(declaration: &DeclSnapshot) -> String {
    let text = match declaration.resolved.get("description") {
        Some(serde_json::Value::String(text)) => text.split_whitespace().collect::<Vec<_>>().join(" "),
        _ => return String::new(),
    };
    let end = text.find(". ").map_or(text.len(), |i| i + 1);
    let sentence: String = text[..end].chars().take(200).collect();
    format!(": {sentence}")
}

/// The sentences and the plain values in a value.
fn statements(value: &serde_json::Value, out: &mut Vec<String>) {
    match value {
        serde_json::Value::String(text) => {
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            out.extend(text.split_inclusive(". ").map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
        }
        serde_json::Value::Array(items) => items.iter().for_each(|v| statements(v, out)),
        serde_json::Value::Object(map) => map.values().for_each(|v| statements(v, out)),
        serde_json::Value::Number(n) => out.push(n.as_f64().map_or_else(|| n.to_string(), |n| n.to_string())),
        serde_json::Value::Bool(b) => out.push(b.to_string()),
        serde_json::Value::Null => {}
    }
}

/// What changed in a declaration: for each property, what is new and what is
/// gone. A long text has an end mark.
fn difference(change: &diff::Change) -> String {
    let parts = |value: &Option<serde_json::Value>| {
        let mut out = Vec::new();
        value.iter().for_each(|v| statements(v, &mut out));
        out
    };
    let mut out = String::new();
    let mut seen = BTreeSet::new();
    for property in &change.resolved {
        let (before, after) = (parts(&property.before), parts(&property.after));
        let only = |of: &[String], other: &[String]| {
            let text = of.iter().filter(|s| !other.contains(s)).cloned().collect::<Vec<_>>().join(" / ");
            if text.chars().count() > 300 { format!("{}…", text.chars().take(300).collect::<String>()) } else { text }
        };
        let (new, gone) = (only(&after, &before), only(&before, &after));
        let name = &property.name;
        let line = match (new.is_empty(), gone.is_empty()) {
            (true, true) => format!("\n  - {name}"),
            (false, true) => format!("\n  - {name}, new: {new}"),
            (true, false) => format!("\n  - {name}, gone: {gone}"),
            (false, false) => format!("\n  - {name}, new: {new}\n  - {name}, gone: {gone}"),
        };
        if seen.insert(line.clone()) {
            out.push_str(&line);
        }
    }
    out
}

fn file(key: &str) -> &str {
    key.rsplit_once('#').map_or(key, |(file, _)| file)
}

/// One line for each declaration, or one for each file when the lines are
/// too long.
fn list(items: &[(String, String)], room: usize) -> String {
    let full: String = items.iter().map(|(key, text)| format!("- `{}` in {}{text}\n", short(key), file(key))).collect();
    if full.len() <= room {
        return full;
    }
    let mut files: BTreeMap<&str, usize> = BTreeMap::new();
    for (key, _) in items {
        *files.entry(file(key)).or_default() += 1;
    }
    let mut out = String::new();
    for (index, (file, count)) in files.iter().enumerate() {
        let line = format!("- {file}: {}\n", plural(*count));
        if out.len() + line.len() > room {
            out.push_str(&format!("- and {} more files\n", files.len() - index));
            break;
        }
        out.push_str(&line);
    }
    out
}

fn plural(count: usize) -> String {
    format!("{count} declaration{}", if count == 1 { "" } else { "s" })
}

/// Makes the prompt. It reads the project and the state. Only a project
/// without a state gets a new one.
// piton: BuildHandoff.prompt
pub fn prepare(root: &Path) -> Result<Handover, String> {
    if crate::workflow::new_specbase(root).is_some() {
        return Err("There is no specification to build yet. Describe what you want first.".into());
    }
    let held = Ledger::load(root)?;
    let (current, health) = piton_dev::tools::Tools::new(root).health();
    if let Some(why) = &health.missing_entry {
        return Err(why.clone());
    }
    if !health.errors.is_empty() {
        let one = health.errors.len() == 1;
        return Err(format!("The specification has {} error{}, so it cannot be built. Ask the author to correct {}.\n{}", health.errors.len(), if one { "" } else { "s" }, if one { "it" } else { "them" }, health.errors[0]));
    }
    let ledger = match held {
        Some(ledger) => ledger,
        None => Ledger::open(root, &current, crate::workflow::files(root).keys().any(|f| crate::ledger::is_code(f)))?,
    };
    let project = piton_compile::config::load(root, None).0;
    let entry = project.entry.strip_prefix(root).unwrap_or(&project.entry).display().to_string();
    let differences = crate::import::compare::pending(root, &ledger, &current);
    let mut handover = from(&ledger, &current, &entry, &differences)?;
    // piton: BuildHandoff.completion
    // The build commit holds what changed after the prompt was made.
    let files = crate::history::Tree::now(root);
    if let Some(build) = &mut handover.build {
        build.files = files.clone();
    }
    if let Some(build) = handover.other.as_mut().and_then(|other| other.build.as_mut()) {
        build.files = files;
    }
    Ok(handover)
}

/// The prompt from a state that is loaded.
/// `differences` are the places where a comparison found that the code does
/// not do what the specification says.
fn from(ledger: &Ledger, current: &SpecSnapshot, entry: &str, differences: &[(Vec<String>, String)]) -> Result<Handover, String> {
    let buildable = |d: &DeclSnapshot| d.keyword != "variable" && d.keyword != "piton-config" && !is_test(d, current);
    let count = current.declarations.values().filter(|d| buildable(d)).count();
    if count == 0 {
        return Err("The specification has no declaration to build yet.".into());
    }
    let open = ledger.obligations(current);
    // The new, the changed and the removed declarations. What only refers to
    // a change is in the specification that the agent reads.
    let mut groups: [Vec<(String, String)>; 3] = Default::default();
    for o in &open {
        match (current.declarations.get(&o.key), ledger.origin(&o.key, current)) {
            (Some(d), _) if !buildable(d) => {}
            (None, Some(then)) if is_test(&then, current) => {}
            (None, _) => groups[2].push((o.key.clone(), String::new())),
            (Some(d), None) => groups[0].push((o.key.clone(), about(d))),
            (Some(d), Some(then)) => {
                if let Some(change) = diff::compare(&then, d).filter(|c| c.status != Status::Affected) {
                    groups[1].push((o.key.clone(), difference(&change)));
                }
            }
        }
    }
    let changed: usize = groups.iter().map(Vec::len).sum();
    // When everything is new, the whole specification is the difference.
    let first = groups[0].len() == count;
    let mut prompt = match changed {
        _ if first => format!("This project has a Piton specification. Implement it: read all of it, from {entry}, and build the software that it describes."),
        0 => format!("This project has a Piton specification. Read all of it, from {entry}, and make the software do everything that it says."),
        _ => format!("The Piton specification of this project changed. Implement it: read all of it, from {entry}, and make the software agree with the specification as it is now."),
    };
    prompt.push('\n');
    let room = LIMIT / 4;
    if changed > 0 && !first {
        prompt.push_str("\nMake sure that these differences are accounted for. They show where to look first. They are not the limit of the work: other parts can depend on them.\n");
        for (title, items) in ["New:", "Changed:", "Removed:"].iter().zip(&groups) {
            if !items.is_empty() {
                prompt.push_str(&format!("\n{title}\n\n{}", list(items, room)));
            }
        }
    }
    // piton: CodeComparison.handoff
    if !differences.is_empty() {
        prompt.push_str("\nA comparison of the code with the specification found that the code does not do what these declarations say. Change the code, not the specification:\n\n");
        let items = difference_items(differences);
        prompt.push_str(&list(&items, room));
    }
    let tests: Vec<(String, String)> = tests(current).into_iter().map(|d| (d.key.clone(), statement(d))).collect();
    if !tests.is_empty() {
        prompt.push_str(&format!("\nThe specification has tests. Each of these statements must be true at the end:\n\n{}", list(&tests, room)));
    }
    prompt.push_str(
        "\nDo not change the .pi files. If the specification is wrong or unclear, say so at the end and go on with the rest. \
         Build nothing that it does not ask for. Run the checks of the project, compare the result with the specification once more, and say what is missing.",
    );
    let mut about = match changed {
        _ if first => format!("The whole specification: {}", plural(count)),
        0 => format!("The whole specification: {}, unchanged since the last build", plural(count)),
        _ => format!("The whole specification, with {changed} difference{} to make sure of", if changed == 1 { "" } else { "s" }),
    };
    if !differences.is_empty() {
        about = format!("The whole specification and {} difference{} from the code", differences.len(), if differences.len() == 1 { "" } else { "s" });
    }
    let keys: BTreeSet<String> = current.declarations.keys().cloned().chain(open.into_iter().map(|o| o.key)).collect();
    let other = (!differences.is_empty()).then(|| Box::new(only(current, entry, differences)));
    Ok(Handover { prompt, about, build: Some(Build { keys: keys.into_iter().collect(), snapshot: current.clone(), to: String::new(), files: None }), other, only: false })
}

/// The differences of a comparison as list items: the first declaration,
/// the others, and the text.
fn difference_items(differences: &[(Vec<String>, String)]) -> Vec<(String, String)> {
    differences
        .iter()
        .filter(|(keys, _)| !keys.is_empty())
        .map(|(keys, text)| {
            let also = if keys.len() > 1 { format!(" (also {})", keys[1..].iter().map(|k| short(k)).collect::<Vec<_>>().join(", ")) } else { String::new() };
            (keys[0].clone(), format!("{also}: {text}"))
        })
        .collect()
}

/// The prompt with only the differences of a comparison. Its record takes
/// only their declarations.
// piton: CodeComparison.handoff
fn only(current: &SpecSnapshot, entry: &str, differences: &[(Vec<String>, String)]) -> Handover {
    let items = difference_items(differences);
    let mut prompt = format!("This project has a Piton specification, from {entry}. A comparison of the code with it found that the code does not do what these declarations say. Read each declaration and what it depends on, then change the code so that it does what the declaration says. Change the code for these differences alone, not the specification:\n\n");
    prompt.push_str(&list(&items, LIMIT / 2));
    prompt.push_str("\nDo not change the .pi files. If a declaration is wrong or unclear, say so at the end. Run the checks of the project, compare the result with these declarations once more, and say what is missing.");
    let keys: BTreeSet<String> = differences.iter().flat_map(|(keys, _)| keys.iter().cloned()).collect();
    let count = differences.len();
    Handover { prompt, about: format!("Only the {count} difference{} from the code", if count == 1 { "" } else { "s" }), build: Some(Build { keys: keys.into_iter().collect(), snapshot: current.clone(), to: String::new(), files: None }), other: None, only: true }
}

/// What a test expects, on one line.
fn statement(test: &DeclSnapshot) -> String {
    fn texts(value: &serde_json::Value, out: &mut Vec<String>) {
        match value {
            serde_json::Value::String(text) => out.push(text.split_whitespace().collect::<Vec<_>>().join(" ")),
            serde_json::Value::Array(items) => items.iter().for_each(|i| texts(i, out)),
            serde_json::Value::Object(map) => map.values().for_each(|i| texts(i, out)),
            _ => {}
        }
    }
    let mut out = Vec::new();
    if let Some(value) = test.resolved.get("expects") {
        texts(value, &mut out);
    }
    if out.is_empty() { String::new() } else { format!(": {}", out.join("; ")) }
}

/// Where a prompt can go.
#[derive(Debug, Clone, PartialEq)]
pub struct Destination {
    pub key: String,
    pub label: String,
    pub detail: &'static str,
    pub installed: bool,
}

/// True when a program is on PATH.
pub fn on_path(program: &str) -> bool {
    let names: &[&str] = if cfg!(windows) { &[".exe", ".cmd", ".bat", ""] } else { &[""] };
    std::env::var_os("PATH").is_some_and(|path| std::env::split_paths(&path).any(|dir| names.iter().any(|end| dir.join(format!("{program}{end}")).is_file())))
}

/// The agents that are on the computer.
pub fn installed() -> Vec<(&'static str, &'static str)> {
    AGENTS.iter().copied().filter(|(name, _)| on_path(program(name))).collect()
}

/// The agents on the computer that can judge tests.
pub fn judges() -> Vec<(&'static str, &'static str)> {
    installed().into_iter().filter(|(name, _)| JUDGES.contains(name)).collect()
}

// piton: BuildHandoff.destinations
/// Each place that a prompt can go to: the agents that can start come first.
pub fn destinations(commands: &BTreeMap<String, AgentCommand>) -> Vec<Destination> {
    let place = |key: String, label: &str, detail, installed| Destination { key, label: label.into(), detail, installed };
    let mut out: Vec<Destination> = commands
        .iter()
        .map(|(name, agent)| place(format!("user:{name}"), name, "your command", agent.command.first().is_some_and(|p| p.contains(['/', '\\']) || on_path(p))))
        .collect();
    out.extend(AGENTS.iter().map(|(name, label)| place(name.to_string(), label, "starts here, and you come back when it ends", on_path(program(name)))));
    out.sort_by_key(|d| !d.installed);
    let missing = out.iter().position(|d| !d.installed).unwrap_or(out.len());
    out.insert(missing, place("copy".into(), "Clipboard", "paste it into any agent", true));
    out.insert(missing + 1, place("file".into(), "File", FILE, true));
    out
}

/// The file that a prompt goes to, from the root of the project.
pub const FILE: &str = ".piton/chat/build.md";

/// An agent of the user, from `[agents.<name>]` in the user file.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct AgentCommand {
    /// The program and its arguments. `$PROMPT` is the place of the prompt.
    pub command: Vec<String>,
}

/// A program that gets the terminal.
#[derive(Debug, Clone, PartialEq)]
pub struct Launch {
    pub program: PathBuf,
    pub args: Vec<String>,
    pub label: String,
}

/// How to start a destination with a prompt.
pub fn launch(destination: &str, commands: &BTreeMap<String, AgentCommand>, prompt: &str) -> Result<Launch, String> {
    if let Some(name) = destination.strip_prefix("user:") {
        let words = commands.get(name).map(|a| a.command.as_slice()).unwrap_or_default();
        let Some((program, args)) = words.split_first() else {
            return Err(format!("agents.{name} has no command"));
        };
        let mut args: Vec<String> = args.iter().map(|a| a.replace(PLACE, prompt)).collect();
        if !words.iter().any(|a| a.contains(PLACE)) {
            args.push(prompt.into());
        }
        return Ok(Launch { program: program.into(), args, label: name.into() });
    }
    let label = AGENTS.iter().find(|(name, _)| *name == destination).map(|(_, label)| *label).ok_or_else(|| format!("no agent `{destination}`"))?;
    let program = std::env::current_exe().map_err(|e| format!("cannot find piton: {e}"))?;
    Ok(Launch { program, args: vec!["agent".into(), destination.into(), "--message".into(), prompt.into()], label: label.into() })
}

fn state(root: &Path, name: &str) -> PathBuf {
    crate::session::project_dir(root).join(name)
}

/// Keeps what a build got, until the user says that it is complete.
pub fn remember(root: &Path, build: &Build) -> Result<(), String> {
    let mut build = build.clone();
    if build.files.is_none() {
        build.files = crate::history::Tree::now(root);
    }
    let build = &build;
    let path = state(root, "build.json");
    let write = || -> std::io::Result<()> {
        std::fs::create_dir_all(path.parent().unwrap_or(root))?;
        std::fs::write(&path, serde_json::to_vec(build)?)
    };
    write().map_err(|e| format!("{}: {e}", path.display()))
}

/// The build that waits for its end.
pub fn pending(root: &Path) -> Option<Build> {
    serde_json::from_slice(&std::fs::read(state(root, "build.json")).ok()?).ok()
}

/// The destination of the last build in this project.
pub fn last_destination(root: &Path) -> Option<String> {
    std::fs::read_to_string(state(root, "build-to")).ok().map(|t| t.trim().to_string())
}

pub fn remember_destination(root: &Path, key: &str) {
    let path = state(root, "build-to");
    let _ = std::fs::create_dir_all(path.parent().unwrap_or(root)).and_then(|_| std::fs::write(&path, key));
}

/// The end of a record of a build.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorded {
    /// The declarations that still wait.
    pub left: usize,
    /// What happened to the build commit, for the user.
    pub commit: Option<String>,
}

/// Records the pending build as complete, and commits the record with the
/// code that changed since the prompt.
// piton: BuildHandoff.completion
pub fn complete(root: &Path, timeout: std::time::Duration) -> Result<Recorded, String> {
    let build = pending(root).ok_or("No build waits for a record. /build starts one.")?;
    // piton: ImplementationLifecycle.state
    // The record of the first build starts the state from the specification
    // of its prompt.
    let has_code = crate::workflow::files(root).keys().any(|f| crate::ledger::is_code(f));
    let mut ledger = Ledger::open(root, &build.snapshot, has_code)?;
    let (current, health) = piton_dev::tools::Tools::new(root).health();
    record(&mut ledger, &build, &current, &health)?;
    ledger.save()?;
    let _ = std::fs::remove_file(state(root, "build.json"));
    let commit = commit_build(root, &build, timeout);
    Ok(Recorded { left: ledger.obligations(&current).len(), commit })
}

/// The build commit: the record, and the code that changed since the
/// prompt. A change of the specification since then is not a part of the
/// build, so it stays uncommitted.
// piton: ImplementationLifecycle.history
fn commit_build(root: &Path, build: &Build, timeout: std::time::Duration) -> Option<String> {
    let before = build.files.clone().unwrap_or_default();
    let after = crate::history::Tree::now(root)?;
    let (paths, shared) = crate::history::round(&before, &after);
    let state = Path::new(piton_dev::baseline::FILE);
    let top = crate::history::top(root)?;
    let record = root.join(state).strip_prefix(&top).ok().map(|p| p.to_string_lossy().replace('\\', "/"));
    let paths: Vec<String> = paths.into_iter().filter(|p| !crate::history::is_specification(p) || Some(p) == record.as_ref()).collect();
    let shared: Vec<String> = shared.into_iter().filter(|p| paths.contains(p)).collect();
    if paths.is_empty() {
        return None;
    }
    let subject = crate::history::subject(&format!("Build the specification with {}", if build.to.is_empty() { "another agent" } else { &build.to }));
    let message = crate::history::message(&subject, &shared, &[crate::history::BUILD]);
    Some(match crate::history::commit(root, &paths, &message, timeout) {
        Ok(id) => format!("Committed {id} ({}): {} files.", crate::history::BUILD, paths.len()),
        Err(why) => format!("The build stays uncommitted ({} files): {why}.", paths.len()),
    })
}

fn record(ledger: &mut Ledger, build: &Build, current: &SpecSnapshot, health: &Health) -> Result<(), String> {
    let done = ledger.acknowledge(&build.keys, &build.snapshot, current, health)?;
    ledger.attempt(&done, Outcome::Implemented, &format!("the user recorded the build by {}", if build.to.is_empty() { "another agent" } else { &build.to }));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(name: &str, spec: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("piton-handover-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("piton.config.pi"), "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n").unwrap();
        std::fs::write(root.join("spec/index.pi"), spec).unwrap();
        crate::history::tests::repository_at(&root);
        piton_compile::paths::canonicalize(&root).unwrap()
    }

    fn complete(root: &Path) -> Result<usize, String> {
        super::complete(root, std::time::Duration::from_secs(30)).map(|r| r.left)
    }

    const SPEC: &str = "use @piton/test\n\nexport anchor Counter:\n    description: A counter that starts at zero. It has two buttons.\n    minimum: 0\n\nexport anchor History:\n    description: The last ten values.\n\nexport test NeverNegative:\n    expects: The counter never shows a negative number\n";

    #[test]
    fn a_build_sends_the_whole_specification_with_the_differences_to_check() {
        let root = project("changes", SPEC);
        let first = prepare(&root).unwrap();
        assert!(first.prompt.contains("Implement it: read all of it, from spec/index.pi") && !first.prompt.contains("differences"), "{}", first.prompt);
        assert!(first.prompt.contains("- `NeverNegative` in spec/index.pi: The counter never shows a negative number"), "{}", first.prompt);
        assert_eq!(first.about, "The whole specification: 2 declarations");
        remember(&root, first.build.as_ref().unwrap()).unwrap();
        // The user changes the specification while the agent works.
        std::fs::write(root.join("spec/index.pi"), SPEC.replace("minimum: 0", "minimum: 5")).unwrap();
        assert_eq!(complete(&root).unwrap(), 1);
        let next = prepare(&root).unwrap();
        assert!(next.prompt.contains("Changed:\n\n- `Counter` in spec/index.pi\n  - minimum, new: 5\n  - minimum, gone: 0\n"), "{}", next.prompt);
        assert!(next.prompt.contains("read all of it") && !next.prompt.contains("`History`"), "{}", next.prompt);
        remember(&root, next.build.as_ref().unwrap()).unwrap();
        assert_eq!(complete(&root).unwrap(), 0);
        // Of a text, only the sentences that differ go.
        std::fs::write(root.join("spec/index.pi"), SPEC.replace("minimum: 0", "minimum: 5").replace("two buttons", "three buttons")).unwrap();
        let text = prepare(&root).unwrap().prompt;
        assert!(text.contains("- description, new: It has three buttons.\n  - description, gone: It has two buttons.\n"), "{text}");
        std::fs::write(root.join("spec/index.pi"), SPEC.replace("minimum: 0", "minimum: 5")).unwrap();
        // Without a difference, the whole specification still goes.
        let same = prepare(&root).unwrap();
        assert!(same.about.ends_with("unchanged since the last build") && same.prompt.contains("everything that it says"), "{}", same.prompt);
        assert!(complete(&root).is_err(), "a record needs a build");
        std::fs::write(root.join("spec/index.pi"), SPEC.replace("\nexport anchor History:\n    description: The last ten values.\n", "").replace("minimum: 0", "minimum: 5")).unwrap();
        assert!(prepare(&root).unwrap().prompt.contains("Removed:\n\n- `History`"));
        std::fs::write(root.join("spec/index.pi"), "export anchor Broken:\n    x: {Nothing}\n").unwrap();
        assert!(prepare(&root).unwrap_err().contains("1 error"));
        std::fs::remove_dir_all(&root).unwrap();
    }

    fn git(root: &Path, args: &[&str]) -> String {
        let out = std::process::Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    // piton: BuildHandoff.completion
    #[test]
    fn a_record_and_its_code_are_one_build_commit() {
        let root = project("commit", SPEC);
        git(&root, &["add", "-A"]);
        git(&root, &["commit", "-q", "-m", "start"]);
        let build = |to: &str| {
            let mut build = prepare(&root).unwrap().build.unwrap();
            build.to = to.into();
            remember(&root, &build).unwrap();
        };
        build("Codex");
        // The agent writes code, and the user changes the specification.
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/counter.rs"), "pub struct Counter;\n").unwrap();
        std::fs::write(root.join("spec/index.pi"), SPEC.replace("minimum: 0", "minimum: 5")).unwrap();
        let recorded = super::complete(&root, std::time::Duration::from_secs(30)).unwrap();
        assert!(recorded.commit.as_deref().is_some_and(|c| c.starts_with("Committed")), "{recorded:?}");
        let message = git(&root, &["log", "-1", "--format=%B"]);
        assert!(message.starts_with("Build the specification with Codex") && message.trim_end().ends_with("Piton: build"), "{message}");
        assert_eq!(git(&root, &["show", "--name-only", "--format=", "HEAD"]).lines().collect::<Vec<_>>(), [".piton/baseline.json", "src/counter.rs"]);
        assert_eq!(git(&root, &["status", "--porcelain"]).trim(), "M spec/index.pi", "the change of the specification waits for the user");
        // A build without a record commits nothing.
        build("Codex");
        std::fs::write(root.join("src/counter.rs"), "pub struct Counter(u32);\n").unwrap();
        assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]).trim(), "2");
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_prompt_has_a_limit_and_a_command_gets_it() {
        let root = project("limit", SPEC);
        let first = prepare(&root).unwrap();
        remember(&root, first.build.as_ref().unwrap()).unwrap();
        complete(&root).unwrap();
        let many: String = (0..900).map(|i| format!("export anchor Part{i}:\n    description: The part of the application with the number {i} and its own long text.\n\n")).collect();
        std::fs::write(root.join("spec/index.pi"), format!("{SPEC}\n{many}")).unwrap();
        let all = prepare(&root).unwrap();
        assert!(all.prompt.len() < LIMIT && all.prompt.contains("- spec/index.pi: 900 declarations"), "{}", all.prompt.len());
        std::fs::remove_dir_all(&root).unwrap();
        let commands = BTreeMap::from([
            ("a".to_string(), AgentCommand { command: ["aider", "--message", "$PROMPT", "--yes"].map(String::from).into() }),
            ("b".to_string(), AgentCommand { command: vec!["b".into()] }),
        ]);
        assert_eq!(launch("user:a", &commands, "do it").unwrap().args, ["--message", "do it", "--yes"]);
        assert_eq!(launch("user:b", &commands, "do it").unwrap().args, ["do it"]);
        assert_eq!(launch("codex", &commands, "do it").unwrap().args, ["agent", "codex", "--message", "do it"]);
        assert!(launch("user:c", &commands, "x").is_err());
    }
}
