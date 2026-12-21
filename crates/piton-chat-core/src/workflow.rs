//! Specification-driven development.
//!
//! piton: Chat.specificationFirst
//!
//! The agent loop has three inference contexts: the specification, the
//! implementation and the independent review (see [`crate::review`]). The specification context
//! holds the conversation with the user and changes only `.pi` sources.
//! The implementation context is a new conversation for each handoff. Its
//! only task is the resolved specification, so the specification carries
//! the intent. The harness finds the work of a handoff, checks the tools of
//! each context, and gives the status of each handoff. No model decides a
//! transition or a status.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use piton_query::snapshot::SpecSnapshot;

/// Whether Piton Chat implements a specification. While it is false, each
/// session only writes the specification.
// piton: SpecificationOnlyMode.availability
pub const IMPLEMENTATION: bool = false;

/// The answer to each request for an implementation while it is not available.
pub const UNAVAILABLE: &str = "Piton Chat only writes the specification at present; the implementation is disabled.";

/// The tool that gives the work to the implementation context.
pub const TRANSITION: &str = "begin_implementation";
/// The tool of a repair against an unchanged specification.
pub const REPAIR: &str = "repair_implementation";
/// The tool that gives the work back to the specification context.
pub const RETURN: &str = "request_specification_change";

/// The start of each refusal of a context.
pub const REFUSAL: &str = "Not in this context:";

/// The tools of the specification context. It has no command tool.
pub const SPECIFICATION_TOOLS: &[&str] = &[
    "list", "search", "read", "outline", "find_symbol", "edit", "recall", "load_skill", "docs", "web_search", "web_fetch", "web_find", "piton_search",
    "piton_list", "piton_query", "piton_relations", "piton_context", "piton_diff", "piton_check", "piton_associations", "piton_outstanding", "guidance_search",
    "guidance_query", crate::brief::TOOL, TRANSITION, REPAIR, crate::memory::TOOL, crate::import::EVIDENCE, crate::import::UPDATE, crate::import::ADOPT,
];

/// The tools of the implementation context. The Piton tools only read.
pub const IMPLEMENTATION_TOOLS: &[&str] = &[
    "list", "search", "read", "outline", "find_symbol", "edit", "run", "process", "recall", "load_skill", "docs", "web_search", "web_fetch", "web_find",
    "piton_search", "piton_list",
    "piton_query", "piton_relations", "piton_context", "piton_diff", "piton_check", "piton_associations", "piton_outstanding", "guidance_search", "guidance_query", RETURN, crate::accounting::TOOL, crate::memory::TOOL,
];

/// The tools of the review context. It has no edit tool. It has run only
/// for check commands; the harness refuses other commands.
pub const REVIEW_TOOLS: &[&str] = &[
    "list", "search", "read", "outline", "find_symbol", "run", "recall", "load_skill", "docs", "web_search", "web_fetch", "web_find", "piton_search",
    "piton_list", "piton_query", "piton_relations", "piton_context", "piton_diff", "piton_check", "piton_associations", "piton_outstanding", "guidance_search",
    "guidance_query", crate::review::TOOL, crate::memory::TOOL,
];

/// The tools of the final accounting: the report and the tools that only
/// read the project. No other call runs, whatever request it comes from.
// piton: ImplementationLifecycle.completionBoundary
pub const REPORTING_TOOLS: &[&str] = &[
    "list", "search", "read", "outline", "find_symbol", "recall", "piton_search", "piton_list", "piton_query", "piton_relations", "piton_context", "piton_diff", "piton_check", "piton_associations", "piton_outstanding",
];

/// The label of the final accounting.
pub const REPORTING: &str = "reporting";

/// The label of the implementer while it corrects review findings.
pub const CORRECTING: &str = "correcting findings";

/// The three inference contexts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Context {
    Specification,
    Implementation,
    Review,
}

impl Context {
    pub fn tools(self) -> &'static [&'static str] {
        match self {
            Context::Specification => SPECIFICATION_TOOLS,
            Context::Implementation => IMPLEMENTATION_TOOLS,
            Context::Review => REVIEW_TOOLS,
        }
    }

    /// True when the context has the tool in the final accounting. Its own
    /// way to end the step is the only call that does not read.
    // piton: ImplementationLifecycle.completionBoundary
    pub fn reports_with(self, tool: &str) -> bool {
        let own = match self {
            Context::Specification => TRANSITION,
            Context::Implementation => crate::accounting::TOOL,
            Context::Review => crate::review::TOOL,
        };
        tool == own || REPORTING_TOOLS.contains(&tool)
    }

    pub fn label(self) -> &'static str {
        match self {
            Context::Specification => "specification",
            Context::Implementation => "implementation",
            Context::Review => "review",
        }
    }
}

// piton: Chat.specificationFirst.formatting
/// Applies the canonical format to some specification files, with the
/// changes. A deleted file and a file with an error stay as they are.
pub fn format_files(root: &Path, files: &BTreeSet<String>) -> Vec<piton_source::edit::FileChange> {
    use piton_source::edit;
    let paths: Vec<PathBuf> = files.iter().map(|f| root.join(f)).filter(|p| p.is_file()).collect();
    let (project, _) = piton_dev::Workspace::open(root).project();
    let imports = piton_query::imports::Imports::new(project, &paths);
    let mut out = Vec::new();
    for path in paths {
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        let content = piton_syntax::format::format(&imports.organize(&path, &text), &path);
        if content == text {
            continue;
        }
        // The plan refuses when the file changed after the read above.
        let expected = [(path.clone(), Some(piton_source::revision(text.as_bytes())))].into();
        let set = edit::ChangeSet { ops: vec![edit::Op::Write { path, content }], expected, require_observation: true };
        out.extend(edit::plan(root, &set).and_then(|plan| edit::apply(&plan)).unwrap_or_default());
    }
    out
}

/// The label that the status line shows while a check runs.
pub const VERIFICATION: &str = "verification";

/// True for a specification source.
pub fn is_specification(path: &str) -> bool {
    path.ends_with(".pi")
}

pub use crate::checks::{is_build, is_check};

/// The places that only the specification context or the harness change:
/// the specification root, `piton.config.pi` and `.piton/`.
#[derive(Debug, Clone)]
pub struct Protected {
    pub root: PathBuf,
    pub specification: PathBuf,
    /// The directories that hold the conversation: the session transcripts
    /// and the request logs. The implementation context cannot read them.
    pub hidden: Vec<PathBuf>,
}

impl Protected {
    pub fn new(root: &Path, specification: &Path) -> Protected {
        Protected { root: root.to_path_buf(), specification: real(specification), hidden: Vec::new() }
    }

    /// True when a path is below a directory that holds the conversation.
    pub fn hides(&self, path: &str) -> bool {
        let path = self.real(path);
        self.hidden.iter().any(|dir| path.starts_with(dir))
    }

    /// The real path of a project path: symbolic links of the path and its
    /// parents resolve.
    pub fn real(&self, path: &str) -> PathBuf {
        real(&self.root.join(path))
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("piton.config.pi")
    }

    /// True for a path that the implementation context must not change.
    pub fn guards(&self, path: &str) -> bool {
        let real = self.real(path);
        is_specification(path)
            || is_specification(&real.to_string_lossy())
            || real == self.config()
            || real.starts_with(self.root.join(".piton"))
            || (self.specification != self.root && real.starts_with(&self.specification))
    }

    /// The refusal of a path in the specification context, if any. That
    /// context changes only `.pi` sources inside the project.
    pub fn specification_refusal(&self, path: &str, delete: bool) -> Option<String> {
        let real = self.real(path);
        if !real.starts_with(&self.root) {
            return Some(format!("{path} is outside the project"));
        }
        if !is_specification(&real.to_string_lossy()) {
            let target = if real == self.root.join(path) { String::new() } else { format!(" (its real location is {})", real.display()) };
            return Some(format!("{path} is not a .pi specification source{target}"));
        }
        if delete && real == self.config() {
            return Some("piton.config.pi defines the project; it cannot be deleted".into());
        }
        None
    }

    /// The state of the whole specification: the revision of each file
    /// below the specification root, and of `piton.config.pi`.
    pub fn state(&self) -> BTreeMap<String, String> {
        let mut files: Vec<PathBuf> = Vec::new();
        if self.specification != self.root {
            collect(&self.specification, &mut files);
        } else {
            collect_pi(&self.root, &mut files);
        }
        files.push(self.config());
        files
            .into_iter()
            .map(|file| {
                let revision = std::fs::read(&file).map(|bytes| piton_source::revision(&bytes)).unwrap_or_else(|_| "none".into());
                (file.strip_prefix(&self.root).unwrap_or(&file).to_string_lossy().into_owned(), revision)
            })
            .collect()
    }
}

/// The files that differ between two states of the specification.
pub fn differ(before: &BTreeMap<String, String>, after: &BTreeMap<String, String>) -> Vec<String> {
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    keys.into_iter().filter(|k| before.get(*k) != after.get(*k)).cloned().collect()
}

/// The path with symbolic links resolved. A part that does not exist yet
/// keeps its name below the real path of its nearest existing parent.
pub fn real(path: &Path) -> PathBuf {
    if let Ok(found) = path.canonicalize() {
        return found;
    }
    let mut rest = Vec::new();
    let mut current = path.to_path_buf();
    while let Some(name) = current.file_name().map(|n| n.to_os_string()) {
        rest.push(name);
        if !current.pop() {
            break;
        }
        if let Ok(found) = current.canonicalize() {
            let mut out = found;
            for name in rest.iter().rev() {
                out.push(name);
            }
            return out;
        }
    }
    path.to_path_buf()
}

fn collect(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for entry in entries.flatten() {
        let path = entry.path();
        match entry.file_type() {
            Ok(kind) if kind.is_dir() => collect(&path, files),
            Ok(_) => files.push(path),
            Err(_) => {}
        }
    }
}

/// The `.pi` files below a root that is also the specification root.
fn collect_pi(root: &Path, files: &mut Vec<PathBuf>) {
    let found = piton_source::walk::Walk::new(root).glob(Some("**/*.pi")).files();
    files.extend(found.files);
}

/// The size and the time of change of each implementation file. A
/// comparison of two of them gives the files that changed.
pub type Files = BTreeMap<PathBuf, (u64, Option<std::time::SystemTime>)>;

pub fn files(root: &Path) -> Files {
    piton_source::walk::Walk::new(root)
        .files()
        .files
        .into_iter()
        .filter(|f| !is_specification(&f.to_string_lossy()))
        .filter_map(|f| {
            let meta = std::fs::metadata(&f).ok()?;
            Some((f, (meta.len(), meta.modified().ok())))
        })
        .collect()
}

/// The files that differ between two states, relative to the root.
pub fn changed(root: &Path, before: &Files, after: &Files) -> Vec<String> {
    let keys: BTreeSet<&PathBuf> = before.keys().chain(after.keys()).collect();
    keys.into_iter()
        .filter(|k| before.get(*k) != after.get(*k))
        .map(|k| k.strip_prefix(root).unwrap_or(k).to_string_lossy().into_owned())
        .collect()
}

/// The revision of the content of each file. A very large file counts by
/// its size and its time of change.
pub type Contents = BTreeMap<PathBuf, String>;

const LARGE: u64 = 4 * 1024 * 1024;

fn content(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > LARGE {
        return Some(format!("{} {:?}", meta.len(), meta.modified().ok()));
    }
    std::fs::read(path).ok().map(|bytes| piton_source::revision(&bytes))
}

pub fn contents(files: &Files) -> Contents {
    files.keys().filter_map(|path| Some((path.clone(), content(path)?))).collect()
}

/// What a handoff gives to the implementation context.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Kind {
    /// The changes of this user message.
    Changes,
    /// A defect of code against an unchanged specification.
    Repair { problem: String },
}

/// One handoff to the implementation context.
#[derive(Debug, Clone)]
pub struct Handoff {
    pub kind: Kind,
    /// Changed keys with their status, affected keys, and the governing
    /// keys of a repair.
    pub changed: Vec<(String, String)>,
    pub affected: Vec<String>,
    pub governing: Vec<String>,
    /// The resolved fingerprints at the handoff, for the baseline.
    pub fingerprints: BTreeMap<String, Option<String>>,
    /// One line for the transcript.
    pub summary: String,
    /// The task message, exactly as the implementation context got it.
    pub task: String,
    /// The resolved specification of the work and the keys of its scope,
    /// from which a review renders its own task.
    pub context: String,
    pub scope: Vec<String>,
    /// The state of the whole specification at the handoff.
    pub state: BTreeMap<String, String>,
    /// The specification at the handoff.
    pub snapshot: SpecSnapshot,
}

/// The status of a handoff. The harness decides it from facts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// The accounting closed declarations, and a check passed on the final
    /// files.
    Completed,
    /// The accounting closed declarations, and no check passed on the final
    /// files.
    Unchecked,
    /// The accounting closed declarations, and a failed check that cannot
    /// affect them keeps others open.
    // piton: ImplementationLifecycle.independence
    Partial,
    /// A failed or a required check is outstanding.
    Failed,
    /// The specification changed during the work.
    Invalidated(Vec<String>),
    /// The implementer gave the work back with a problem.
    Returned(String),
    /// The accounting closed no declaration, with the reason.
    Open(String),
    /// The user cancelled, or a limit or an error stopped the work.
    Stopped(String),
}

impl Status {
    pub fn label(&self) -> String {
        match self {
            Status::Completed => "completed".into(),
            Status::Unchecked => "completed but not checked".into(),
            Status::Partial => "completed in part: a check is outstanding".into(),
            Status::Failed => "failed: a check is outstanding".into(),
            Status::Invalidated(files) => format!("failed: the specification changed during the work ({})", files.join(", ")),
            Status::Returned(_) => "returned to the specification".into(),
            Status::Open(why) => format!("nothing recorded as implemented: {why}"),
            Status::Stopped(why) => format!("stopped: {why}"),
        }
    }

    /// True when the status lets the accounting close declarations.
    pub fn closes(&self) -> bool {
        matches!(self, Status::Completed | Status::Unchecked | Status::Partial)
    }
}

/// The facts of the implementation context that runs.
#[derive(Debug, Clone, Default)]
pub struct Progress {
    /// The number of calls so far.
    pub step: usize,
    /// The step of the last change of an implementation file.
    pub last_change: Option<usize>,
    /// The implementation files before the work, and their content.
    pub before: Files,
    pub original: Contents,
    /// The implementation files after the last call.
    pub last: Files,
    pub contents: Contents,
    // piton: ImplementationLifecycle.accounting
    /// What the implementer claims about the declarations of the work.
    pub accounting: crate::accounting::Accounting,
    /// The returned problem, or the changed specification files.
    pub returned: Option<String>,
    pub invalidated: Option<Vec<String>>,
    /// The id of the last background process before the work.
    pub processes_before: usize,
    /// True after the implementer got the recovery for a missing outcome.
    pub nudged: bool,
    /// The progress monitor of the handoff.
    pub monitor: crate::monitor::Monitor,
    /// The start of the handoff.
    pub started: Option<std::time::Instant>,
    // piton: ContextRenewal.continuation
    /// The last useful action in words, for the renewed context.
    pub last_action: Option<String>,
    /// The time of the last change of an implementation file.
    pub last_change_at: Option<std::time::SystemTime>,
    /// The commands that worked, by kind: `launch` and `capture`, and the
    /// other commands that worked while the program ran.
    pub procedures: BTreeMap<String, String>,
    pub inputs: Vec<String>,
    /// The last capture.
    pub capture: Option<Capture>,
    // piton: ExecutionReliability.checks
    /// The records of the checks and the revision of the inputs.
    pub settlement: crate::checks::Settlement,
    /// True in the final accounting of the harness: the work is over.
    // piton: ImplementationLifecycle.completionBoundary
    pub reporting: bool,
    /// True after the implementer got the request to settle its checks.
    pub settle_asked: bool,
    /// True when the brief skips tests and lints.
    pub skip_tests: bool,
    /// The objective that the implementer named.
    pub focus: Option<String>,
    // piton: ExecutionRecord.end
    pub metrics: Metrics,
}

/// One image that a command wrote, and who looked at it.
// piton: ExecutionReliability.optional
#[derive(Debug, Clone, PartialEq)]
pub struct Capture {
    pub path: String,
    /// The revision of the inputs at the capture. None is older than the
    /// work.
    pub revision: Option<usize>,
    /// A program examined the image.
    pub examined: bool,
    /// The time of the file at the capture.
    pub written: Option<std::time::SystemTime>,
}

impl Capture {
    /// The capture in words, with what nobody observed.
    pub fn describe(&self, now: usize) -> String {
        let age = if self.revision == Some(now) { "after the last change" } else { "older than the last change" };
        let seen = if self.examined { "a program examined it; the model did not see the image" } else { "the file exists; nobody examined the image" };
        format!("{}, {age}; {seen}", self.path)
    }
}

/// The measures of one handoff for its record. Intervals are measured;
/// the counts are exact.
#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub permission_wait_ms: u64,
    pub tool_wall_ms: u64,
    pub first_build_ms: Option<u64>,
    pub first_launch_ms: Option<u64>,
    pub first_check_ms: Option<u64>,
    /// A process that the harness saw alive after its start.
    pub first_live_ms: Option<u64>,
    pub first_capture_ms: Option<u64>,
    pub last_change_ms: Option<u64>,
    /// Every renewal of the handoff, whatever its trigger.
    pub renewals: usize,
    pub guidance_deliveries: u64,
    pub guidance_held: u64,
}


// piton: Chat.specificationFirst.status
/// True when the output of a passed test command shows that its runner
/// selected zero tests. Only runners whose summary says so count.
pub fn zero_tests(output: &str) -> bool {
    let mut results = 0;
    let mut passed = 0;
    for line in output.lines().map(str::trim) {
        // libtest: "test result: ok. 0 passed; 0 failed; ..."
        if let Some(rest) = line.strip_prefix("test result: ") {
            results += 1;
            for part in rest.split(['.', ';']) {
                let words: Vec<&str> = part.split_whitespace().collect();
                if words.len() == 2 && matches!(words[1], "passed" | "failed") {
                    passed += words[0].parse::<usize>().unwrap_or(1);
                }
            }
        }
        if line.contains("no tests ran") || line.starts_with("collected 0 items") || line.starts_with("No tests found") || line.contains("Ran 0 tests") {
            return true;
        }
    }
    results > 0 && passed == 0
}

/// What a status text needs besides the status.
#[derive(Debug, Clone, Copy)]
pub struct Told<'a> {
    /// The declarations that this handoff acknowledged.
    pub acknowledged: &'a [String],
    pub settlement: &'a crate::checks::Settlement,
    /// True when the user asked to skip tests.
    pub skipped: bool,
    /// The outstanding declarations of this work, and the other ones.
    pub open: usize,
    pub remaining: usize,
}

/// The checks on the final files in words. A kind that passed only before
/// the last change is named as such.
// piton: ExecutionReliability.checks
pub fn checks_text(settlement: &crate::checks::Settlement, skipped: bool) -> String {
    use crate::checks::Purpose;
    let kinds = settlement.kinds();
    let (now, old): (Vec<_>, Vec<_>) = kinds.into_iter().partition(|(_, current)| *current);
    let words = |list: &[(Purpose, bool)]| list.iter().map(|(p, _)| match p { Purpose::Test => "tests", Purpose::Build => "build", _ => "lint" }).collect::<Vec<_>>().join(" and ");
    match (now.is_empty(), old.is_empty()) {
        (true, _) if skipped => "tests skipped at your request".into(),
        (true, _) => "no check passed after the last change".into(),
        (false, true) if now.iter().all(|(p, _)| *p == Purpose::Build) => "build passed".into(),
        (false, true) => "checks passed".into(),
        (false, false) => format!("{} passed; {} not run again after the last change", words(&now), words(&old)),
    }
}

// piton: ImplementationLifecycle.reporting
/// The status of a handoff in words, from its facts, for each display:
/// the status line, the turn summary, /status and headless output. It names
/// what the handoff recorded as implemented and, apart from that, the other
/// outstanding declarations.
pub fn status_text(status: &Status, told: &Told<'_>) -> String {
    let names = |keys: &[String]| {
        let mut names: Vec<String> = keys.iter().map(|k| crate::ledger::short(k).to_string()).collect();
        if names.len() > 4 {
            let more = names.len() - 3;
            names.truncate(3);
            names.push(format!("{more} more"));
        }
        names.join(", ")
    };
    let mut parts = Vec::new();
    if status.closes() {
        parts.push(if told.acknowledged.is_empty() { "nothing recorded as implemented".to_string() } else { format!("implemented {}", names(told.acknowledged)) });
        match told.settlement.open().first().filter(|_| *status == Status::Partial) {
            Some(check) => parts.push(format!("a check is outstanding: {}", check.command)),
            None => parts.push(checks_text(told.settlement, told.skipped)),
        }
    } else {
        // A failed check stays visible by its command.
        let failed = told.settlement.open().first().filter(|_| *status == Status::Failed).map(|c| format!(": {}", c.command));
        parts.push(format!("{}{}", status.label(), failed.unwrap_or_default()));
    }
    let missed = told.settlement.not_run();
    if missed.iter().any(|c| c.why.as_deref() == Some(crate::checks::ZERO)) {
        parts.push("a test run selected zero tests".into());
    }
    let missed = missed.iter().filter(|c| c.why.as_deref() != Some(crate::checks::ZERO)).count();
    if missed > 0 {
        parts.push(format!("{missed} check{} could not run", if missed == 1 { "" } else { "s" }));
    }
    if told.open > 0 {
        parts.push(format!("{} of this work outstanding", told.open));
    }
    if let Some(rest) = crate::ledger::remainder(told.remaining) {
        parts.push(rest);
    }
    parts.join(" · ")
}

impl Handoff {
    // piton: ImplementationLifecycle.acknowledgement
    /// The declarations of the handoff: the changed and the affected ones,
    /// and for a repair the declarations of its governing keys.
    pub fn keys(&self) -> Vec<String> {
        let mut keys: Vec<String> = self.changed.iter().map(|(k, _)| k.clone()).chain(self.affected.iter().cloned()).collect();
        for key in &self.governing {
            // A governing key can name a property: `file.pi#Decl.property`.
            let declaration = match key.split_once('#') {
                Some((file, name)) => format!("{file}#{}", name.split('.').next().unwrap_or(name)),
                None => key.clone(),
            };
            if self.snapshot.declarations.contains_key(&declaration) {
                keys.push(declaration);
            }
        }
        keys.sort();
        keys.dedup();
        keys
    }
}

impl Progress {
    /// The failed checks that block an acknowledgement. The brief can skip
    /// tests and lints.
    pub fn open_failures(&self) -> Vec<&crate::checks::Check> {
        self.settlement.open().into_iter().filter(|c| !self.skip_tests || c.purpose == crate::checks::Purpose::Build).collect()
    }

    /// The checks to ask for at the end of the work.
    // piton: ExecutionReliability.checks
    pub fn retries(&self) -> Vec<&crate::checks::Check> {
        self.settlement.retries().into_iter().filter(|c| !self.skip_tests || c.purpose == crate::checks::Purpose::Build).collect()
    }

    /// The required checks of the project that did not pass on the current
    /// files, without the ones that the brief skips.
    pub fn unmet(&self) -> Vec<&crate::checks::ProjectCheck> {
        self.settlement.unmet().into_iter().filter(|c| !self.skip_tests || c.kind == crate::checks::Purpose::Build).collect()
    }

    // piton: ExecutionReliability.checks
    /// Compares the files with the last look. Returns the files whose
    /// content differs, relative to the root.
    pub fn look(&mut self, root: &Path) -> Vec<String> {
        let now = files(root);
        let mut out = Vec::new();
        for path in changed(root, &self.last, &now) {
            let full = root.join(&path);
            let content = content(&full).filter(|_| now.contains_key(&full));
            let differs = self.contents.get(&full) != content.as_ref();
            match content {
                Some(content) => self.contents.insert(full, content),
                None => self.contents.remove(&full),
            };
            if differs {
                out.push(path);
            }
        }
        self.last = now;
        out
    }

    /// Finds the changes that no call made, by an editor or a background
    /// process. They make the earlier checks older than the files.
    pub fn reconcile(&mut self, root: &Path) -> Vec<String> {
        let known: BTreeSet<PathBuf> = self.last.keys().cloned().collect();
        let found: Vec<String> = self.look(root).into_iter().filter(|p| is_input(p, known.contains(&root.join(p)))).collect();
        if !found.is_empty() {
            self.settlement.revision += 1;
            self.changed(self.step);
        }
        found
    }

    /// The files whose content differs from the start of the handoff, also
    /// the ones that are gone.
    pub fn delivered(&self) -> impl Iterator<Item = &PathBuf> {
        let keys: BTreeSet<&PathBuf> = self.original.keys().chain(self.contents.keys()).collect();
        keys.into_iter().filter(|k| self.original.get(*k) != self.contents.get(*k))
    }

    /// Records a change of the project inputs.
    pub fn changed(&mut self, step: usize) {
        self.last_change = Some(step);
        self.last_change_at = Some(std::time::SystemTime::now());
        self.metrics.last_change_ms = self.started.map(|t| t.elapsed().as_millis() as u64);
    }

    /// The status from the facts. `closed` are the declarations that the
    /// accounting closes, and `open` the other ones with their reasons.
    // piton: ImplementationLifecycle.acknowledgement
    pub fn status(&self, closed: &[String], open: &[(String, String)]) -> Status {
        if let Some(problem) = &self.returned {
            return Status::Returned(problem.clone());
        }
        if let Some(files) = &self.invalidated {
            return Status::Invalidated(files.clone());
        }
        // The accounting already left open what a failed check can affect.
        // A required check holds for the whole project.
        if !self.unmet().is_empty() || !self.open_failures().is_empty() && closed.is_empty() {
            return Status::Failed;
        }
        if !self.open_failures().is_empty() {
            return Status::Partial;
        }
        if closed.is_empty() {
            let why = if self.accounting.claims.is_empty() { "the implementer gave no accounting of the work".to_string() } else { open.first().map(|(_, why)| why.clone()).unwrap_or_else(|| "the work has no declaration".into()) };
            return Status::Open(why);
        }
        if self.settlement.passed_now() { Status::Completed } else { Status::Unchecked }
    }
}

/// True for a file whose change makes a check older: source code, or a
/// file that the project had, apart from images, documents and lock files.
fn is_input(path: &str, known: bool) -> bool {
    let image = [".png", ".jpg", ".jpeg", ".ppm", ".bmp", ".webp"].iter().any(|e| path.to_ascii_lowercase().ends_with(e));
    !image && !crate::accounting::is_lock(path) && !crate::accounting::is_document(path) && (known || piton_source::index::is_source(Path::new(path)))
}

/// The result of one handoff.
#[derive(Debug, Clone)]
pub struct Outcome {
    pub status: Status,
    pub files: Vec<String>,
    /// The status in words, as each display shows it.
    pub text: String,
    /// The last text of the implementer.
    pub message: String,
    /// The review rounds of the handoff.
    pub reviews: Vec<crate::review::Round>,
    /// Actionable findings that no correction resolved.
    pub unresolved: Vec<crate::review::Finding>,
}

/// The review that runs. The implementer conversation waits in it.
pub struct Reviewing {
    pub round: usize,
    pub mode: crate::review::Mode,
    /// Why the harness reviews.
    pub reason: String,
    /// The conversation of the implementer, which waits.
    pub conversation: crate::context::Conversation,
    pub recall: BTreeMap<String, crate::tools::Recalled>,
    /// The system prompt of the reviewer.
    pub system: String,
    /// The result of submit_review: the summary and the findings.
    pub result: Option<(String, Vec<crate::review::Finding>)>,
    /// True after the harness asked for a missing result once.
    pub nudged: bool,
    /// The files at the start of the review, to find a change.
    pub files: Files,
    /// The reason that the review is not valid, such as a changed file.
    pub invalid: Option<String>,
    /// The first message of the round, which a renewal gives again.
    pub packet: String,
}

/// The implementation context that runs, and the state that it hides.
pub struct Active {
    pub handoff: Handoff,
    pub progress: Progress,
    /// The specification conversation while the implementer works.
    pub conversation: crate::context::Conversation,
    pub recall: BTreeMap<String, crate::tools::Recalled>,
    /// The results of the response that called the handoff. The result of
    /// the handoff call gets the outcome at the end.
    pub held: Vec<crate::provider::Block>,
    pub call: String,
    /// The system prompt of the implementer of this handoff.
    pub system: String,
    /// The text of each implementation file before its first change, by
    /// relative path. `None` means that the file did not exist.
    pub originals: BTreeMap<String, Option<String>>,
    /// The review that runs, if any.
    pub review: Option<Reviewing>,
    /// The review rounds that ended.
    pub rounds: Vec<crate::review::Round>,
    /// True while the implementer corrects review findings.
    pub correcting: bool,
    /// The last message of the implementer.
    pub last_message: String,
    /// Why the harness did not review, for the report.
    pub review_note: Option<String>,
}

#[derive(Default)]
pub struct Workflow {
    /// The specification at the start of the user message.
    pub start: Option<SpecSnapshot>,
    /// The specification at the last handoff of the user message.
    pub origin: Option<SpecSnapshot>,
    /// The handoffs of the user message.
    pub handoffs: usize,
    /// True after the author got the recovery for a missing outcome in
    /// this user message.
    pub nudged: bool,
    /// True after the author changed a `.pi` source in this user message.
    pub specified: bool,
    /// The fewest errors at an end of this turn, and the number of rounds
    /// without fewer.
    pub invalid: Option<(usize, usize)>,
    /// The implementation context that runs.
    pub active: Option<Active>,
    /// A handoff that waits for the end of the response that called it,
    /// with the id of the call.
    pub pending: Option<(Handoff, String)>,
    /// The outcomes of the user message.
    pub outcomes: Vec<(Handoff, Outcome)>,
    /// The last handoff, also after the turn, for `/spec context`.
    pub last: Option<Handoff>,
    /// The files that earlier handoffs of the message changed.
    pub earlier_files: Vec<String>,
    /// The label that the status line shows now.
    pub shown: String,
    /// The execution brief of the operation. See [`crate::brief`].
    pub brief: Option<crate::brief::Brief>,
    // piton: ExecutionBrief.lifecycle
    /// The declarations that the brief belongs to. `None` while its work is
    /// not known: the message that set it did not end yet.
    pub brief_work: Option<BTreeSet<String>>,
    /// True when an earlier message set the brief.
    pub brief_carried: bool,
    /// A review mode for the next handoff, from `/review next`.
    pub review_next: Option<crate::review::Mode>,
}

impl Workflow {
    /// Starts a user message in the specification context.
    pub fn begin(&mut self, start: Option<SpecSnapshot>) {
        self.origin = start.clone();
        self.start = start;
        self.handoffs = 0;
        self.nudged = false;
        self.specified = false;
        self.invalid = None;
        self.pending = None;
        self.outcomes.clear();
        self.earlier_files.clear();
    }

    // piton: ExecutionBrief.lifecycle
    /// Ends the brief of work that is complete or dropped. Returns true when
    /// a brief of an earlier message stays in force.
    pub fn carry_brief(&mut self, open: &BTreeSet<String>) -> bool {
        let Some(brief) = &self.brief else { return false };
        if !brief.persistent && self.brief_work.as_ref().is_some_and(|work| work.is_disjoint(open)) {
            self.brief = None;
            self.brief_work = None;
            return false;
        }
        self.brief_carried = true;
        true
    }

    /// Joins a handoff to the work of the brief. Returns true when the
    /// brief ended, because the handoff takes only other work than the
    /// earlier message that set it.
    pub fn brief_for(&mut self, keys: &[String]) -> bool {
        let Some(brief) = &self.brief else { return false };
        if brief.persistent {
            return false;
        }
        if self.brief_carried && self.brief_work.as_ref().is_some_and(|work| !keys.iter().any(|k| work.contains(k))) {
            self.brief = None;
            self.brief_work = None;
            return true;
        }
        self.brief_work.get_or_insert_default().extend(keys.iter().cloned());
        false
    }

    pub fn context(&self) -> Context {
        match &self.active {
            Some(active) if active.review.is_some() => Context::Review,
            Some(_) => Context::Implementation,
            None => Context::Specification,
        }
    }

    /// True while the reviewer works.
    pub fn reviewing(&self) -> bool {
        self.active.as_ref().is_some_and(|a| a.review.is_some())
    }

    /// True in the final accounting, which the user or the harness starts.
    // piton: ImplementationLifecycle.completionBoundary
    pub fn reporting(&self) -> bool {
        self.ended_by_user() || self.active.as_ref().is_some_and(|a| a.progress.reporting)
    }

    /// True when the user ended the work and asks only for a report.
    pub fn ended_by_user(&self) -> bool {
        self.brief.as_ref().is_some_and(|b| b.report_only)
    }

    pub fn implementing(&self) -> bool {
        self.active.is_some()
    }
}

/// The directory for a new specbase, or `None` when the project has one, or
/// when the root is the home directory or the file system root.
pub fn new_specbase(root: &Path) -> Option<&'static str> {
    if root.join("piton.config.pi").exists() || root.parent().is_none() {
        return None;
    }
    if std::env::var_os("HOME").is_some_and(|home| Path::new(&home) == root) {
        return None;
    }
    ["spec", "specification", "piton-spec"].into_iter().find(|name| {
        let path = root.join(name);
        !path.exists()
            || std::fs::read_dir(&path).is_ok_and(|entries| {
                entries.flatten().all(|e| e.path().is_dir() || is_specification(&e.file_name().to_string_lossy()))
            })
    })
}

/// Writes a minimal specbase in a project without one. Files that exist
/// already stay as they are. Returns a note for the user.
pub fn start_project(root: &Path) -> Option<String> {
    let dir = new_specbase(root)?;
    std::fs::create_dir_all(root.join(dir)).ok()?;
    std::fs::write(root.join("piton.config.pi"), format!("use @piton/config\n\nexport piton-config Config:\n    root: ./{dir}\n")).ok()?;
    let index = root.join(dir).join("index.pi");
    if !index.exists() {
        std::fs::write(&index, "// The specification of this project. Piton Chat develops it from your requests.\n").ok()?;
    }
    Some(format!(
        "started the Piton specification of this project (piton.config.pi and {dir}/index.pi)"
    ))
}

/// True when the specification of a project says something. The minimal one
/// of [`start_project`] holds only a comment.
pub fn has_declarations(root: &Path) -> bool {
    root.join("piton.config.pi").exists()
        && piton_source::walk::Walk::new(root).files().files.iter().filter(|f| f.extension().is_some_and(|e| e == "pi") && !f.ends_with("piton.config.pi")).any(|f| std::fs::read_to_string(f).is_ok_and(|t| t.lines().any(|l| !l.trim().is_empty() && !l.trim().starts_with("//"))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_and_status() {
        let root = std::env::temp_dir().join(format!("piton-chat-workflow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        let root = root.canonicalize().unwrap();
        std::fs::write(root.join("src/main.rs"), "fn main() {}\n").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.join("src/main.rs"), root.join("spec/main.pi")).unwrap();
        let protected = Protected::new(&root, &root.join("spec"));
        assert!(protected.specification_refusal("spec/a.pi", false).is_none());
        assert!(protected.specification_refusal("src/a.rs", false).is_some());
        assert!(protected.specification_refusal("spec/helper.rs", false).is_some(), "code below the specification root");
        assert!(protected.specification_refusal("piton.config.pi", true).is_some(), "the config cannot be deleted");
        assert!(protected.specification_refusal("../x.pi", false).is_some());
        #[cfg(unix)]
        assert!(protected.specification_refusal("spec/main.pi", false).is_some(), "a link to code is code");
        assert!(protected.guards("spec/index.pi") && protected.guards("spec/notes.txt") && protected.guards(".piton/chat.toml"));
        assert!(protected.guards("piton.config.pi") && !protected.guards("src/main.rs"));

        let before = protected.state();
        std::fs::write(root.join("spec/index.pi"), "// x\n").unwrap();
        std::fs::write(root.join("spec/notes.txt"), "x\n").unwrap();
        assert_eq!(differ(&before, &protected.state()), vec!["spec/index.pi".to_string(), "spec/notes.txt".to_string()], "each file below the root counts");

        let mut progress = Progress::default();
        assert_eq!(progress.status(&[], &[]), Status::Open("the implementer gave no accounting of the work".into()));
        let files = ["src/a.rs".to_string()];
        assert_eq!(progress.status(&files, &[]), Status::Unchecked);
        let run = |progress: &mut Progress, command: &str, failed: bool, wrote: bool, rid: &str| {
            progress.settlement.record(&crate::checks::Finished { command, root: "/p", failed, cancelled: false, output: "", statuses: &[], wrote, rid, step: 0 });
        };
        run(&mut progress, "cargo test", true, false, "r1");
        assert_eq!(progress.status(&[], &[]), Status::Failed);
        assert_eq!(progress.status(&files, &[]), Status::Partial, "the accounting closes only what the failure cannot affect");
        run(&mut progress, "cargo build", false, false, "r2");
        assert_eq!(progress.status(&[], &[]), Status::Failed, "a build does not settle a test");
        run(&mut progress, "cargo test", false, false, "r3");
        assert_eq!(progress.status(&files, &[]), Status::Completed);
        run(&mut progress, "sed -i s/a/b/ src/a.rs", false, true, "r4");
        assert_eq!(progress.status(&files, &[]), Status::Unchecked, "a change after the checks");
        assert!(is_check("cargo test -p x") && !is_check("cargo run"));
    }

    #[test]
    fn new_specbase_in_a_project_with_files() {
        let root = std::env::temp_dir().join(format!("piton-chat-start-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::write(root.join("spec/models_spec.rb"), "describe X\n").unwrap();
        std::fs::write(root.join("Cargo.toml"), "[package]\n").unwrap();
        assert!(start_project(&root).is_some());
        let config = std::fs::read_to_string(root.join("piton.config.pi")).unwrap();
        assert!(config.contains("root: ./specification"), "spec/ holds other files: {config}");
        assert!(root.join("specification/index.pi").exists());
        assert!(start_project(&root).is_none(), "once");
    }
}
