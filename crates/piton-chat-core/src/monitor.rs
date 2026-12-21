//! The progress monitor of an implementation.
//!
//! piton: ProgressAwareness
//!
//! The monitor watches the calls of the implementer and finds patterns of
//! repetition: the same call with the same result, different searches with
//! the same result, the same failure of a check, a long investigation
//! outside the project, a short loop of calls, and a long run of calls that
//! found nothing new. It uses fingerprints of keys and results, not a model.
//! Its memory is bounded: a few thousand hashes per handoff.

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// The calls that one note leaves before the next pattern can fire.
const COOLDOWN: usize = 4;
// piton: ChatLimits.monitor
/// The same key with the same result this many times is a repeated call.
const REPEATS: u32 = crate::limits::MONITOR_REPEATS;
/// Calls outside the project without an edit before their note can fire,
/// and the share of the recent ones that must have found nothing new.
const OUTSIDE_STALE: usize = 10;
const OUTSIDE_RECENT: usize = 8;
/// A run of calls that found nothing new.
const NO_NEWS: usize = 15;
/// Calls without a pattern, two thirds of them discoveries, that lower the
/// level by one step.
const CALM: usize = 2 * NO_NEWS;
/// The most entries of each map, so that a long handoff stays small.
const BOUND: usize = 4096;
/// The reads of one dependency in a window, the line observations that
/// the window needs, and the percentage of them that must be known.
/// The volume keeps a small, focused lookup from a note.
const DEPENDENCY_WINDOW: usize = 6;
const DEPENDENCY_VOLUME: usize = 30;
const DEPENDENCY_KNOWN: usize = 70;
/// A line of a result is substantial with at least this many characters
/// that are not spaces, after its location prefix. A signature always is.
const SUBSTANTIAL: usize = 20;

/// One read of dependency sources: its substantial lines, the new ones,
/// and the new interface signatures.
#[derive(Debug, Clone, Copy, Default)]
struct Gain {
    lines: usize,
    new: usize,
    signatures: usize,
}

/// The recent reads of one dependency: its package, or the dependency
/// sources whose package the paths do not show.
#[derive(Debug, Clone, Default)]
struct Group {
    recent: VecDeque<Gain>,
    /// Reads since the last note of the group.
    since_note: usize,
    /// The public signatures that its results showed.
    signatures: Vec<String>,
}

/// The reads of dependency sources in the handoff, whatever the command.
#[derive(Debug, Clone, Default)]
struct Dependencies {
    /// The substantial lines that the results showed. Renewals and edits
    /// keep them.
    lines: HashSet<u64>,
    groups: HashMap<String, Group>,
    /// The judgment of the last call: None when it was no dependency read
    /// with substantial lines, else whether it found little new.
    last: Option<bool>,
}

impl Group {
    /// The sums of the window: lines, known lines and new signatures.
    fn sums(&self) -> (usize, usize, usize) {
        let lines: usize = self.recent.iter().map(|g| g.lines).sum();
        let new: usize = self.recent.iter().map(|g| g.new).sum();
        let signatures: usize = self.recent.iter().map(|g| g.signatures).sum();
        (lines, lines - new, signatures)
    }

    /// True when the window returned a large volume that was mostly known,
    /// and at most one new signature.
    fn diminishing(&self) -> bool {
        let (lines, known, signatures) = self.sums();
        self.recent.len() >= DEPENDENCY_WINDOW && self.since_note >= DEPENDENCY_WINDOW && lines >= DEPENDENCY_VOLUME && known * 100 >= lines * DEPENDENCY_KNOWN && signatures <= 1
    }
}

/// A line without the location that a search puts before it, such as
/// `src/a.rs:12:` or `12-`.
fn without_location(line: &str) -> &str {
    let mut rest = line.trim();
    // A path: no space, with a slash or a dot, before the first colon.
    if let Some((head, tail)) = rest.split_once(':') {
        if !head.is_empty() && !head.contains(' ') && (head.contains('/') || head.contains('.')) {
            rest = tail;
        }
    }
    // A line number, followed by a colon or a dash.
    let digits = rest.chars().take_while(|c| c.is_ascii_digit()).count();
    if digits > 0 && matches!(rest[digits..].chars().next(), Some(':') | Some('-')) {
        rest = &rest[digits + 1..];
    }
    rest.trim()
}

/// A pattern that the monitor found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Pattern {
    RepeatedCall,
    RepeatedResult,
    RepeatedFailure,
    OutsideInvestigation,
    Loop,
    NoNews,
    DiminishingDependency,
}

impl Pattern {
    /// The event of the recovery guidance of the pattern.
    pub fn event(self) -> &'static str {
        match self {
            Pattern::RepeatedCall => "repeated-call",
            Pattern::RepeatedResult => "repeated-result",
            Pattern::RepeatedFailure => "repeated-diagnostic",
            Pattern::OutsideInvestigation => "outside-sources",
            Pattern::Loop => "tool-loop",
            Pattern::NoNews => "no-progress",
            Pattern::DiminishingDependency => "diminishing-dependency",
        }
    }
}

/// What the harness does about a pattern.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// A note that names the behaviour.
    Inform,
    /// A note that asks for a different approach.
    Redirect,
    /// A renewal of the context.
    Renew,
    /// The end of the handoff.
    Stop,
}

/// One intervention: the pattern, the step and the facts in words.
#[derive(Debug, Clone, PartialEq)]
pub struct Intervention {
    pub pattern: Pattern,
    pub step: Step,
    pub detail: String,
}

/// The kind of a call, for the counts of the record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Class {
    Read,
    Search,
    Edit,
    Build,
    Test,
    Run,
    Other,
}

/// The facts of one call that the monitor needs.
pub struct Call<'a> {
    pub tool: &'a str,
    pub input: &'a Value,
    /// The text of the result, without its result id.
    pub result: &'a str,
    pub is_error: bool,
    /// The files that the call changed, relative to the root.
    pub changed: Vec<String>,
    /// For a check: its command and whether it passed.
    pub check: Option<(&'a str, bool)>,
    /// True when the check only builds.
    pub build: bool,
    pub outside: bool,
    pub elapsed_ms: u64,
}

/// The counts of a handoff, for its record.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Counts {
    pub calls: usize,
    pub reads: usize,
    pub searches: usize,
    pub outside: usize,
    pub edits: usize,
    pub repeated: usize,
    pub patterns: BTreeMap<String, usize>,
    pub interventions: usize,
    pub renewals: usize,
    pub tool_ms: u64,
    /// The bytes of results that repeated an earlier result of the same call.
    pub repeated_bytes: u64,
    /// Calls after a renewal that repeat a call from before it, other than
    /// edits and checks.
    pub redundant_after_renewal: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Monitor {
    /// The result and the count of each key.
    keys: HashMap<u64, (u64, u32)>,
    /// The count of each result of a search, and the keys that gave it.
    results: HashMap<u64, HashSet<u64>>,
    /// Each result seen.
    seen: HashSet<u64>,
    /// The contents that each file had in the handoff.
    contents: HashMap<String, Vec<u64>>,
    /// The latest diagnostic of each check, and how many failures in a row
    /// gave it.
    failures: HashMap<u64, (u64, u32)>,
    /// The latest result of each check: passed or not.
    checks: HashMap<u64, bool>,
    /// The recent calls, for loops.
    recent: VecDeque<(u64, u64)>,
    /// Calls in a row that found nothing new.
    no_news: usize,
    /// Calls outside the project since the last edit, and whether the
    /// recent ones found something new.
    outside: usize,
    outside_recent: VecDeque<bool>,
    /// Files that the conversation read before a renewal: a read of one is
    /// neutral once.
    renewed: HashSet<String>,
    /// Calls until the next pattern can fire.
    cooldown: usize,
    /// Calls since the last pattern, and those of them that found
    /// something new.
    calm: usize,
    calm_news: usize,
    /// The reads of dependency sources.
    dependencies: Dependencies,
    /// The keys of the calls before the last renewal.
    before_renewal: HashSet<u64>,
    /// The intervention level since the last progress: 0 to 4.
    pub level: u8,
    /// The patterns that fired since the last progress, in words.
    pub history: Vec<String>,
    pub counts: Counts,
    /// The reason when the monitor stopped the handoff.
    pub stopped: Option<String>,
    /// The account of a stop for the report.
    pub stop_report: Option<String>,
}

fn hash<T: Hash + ?Sized>(value: &T) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// A command without its cosmetic parts: the limits of `head` and `tail`,
/// redirections and extra spaces.
pub fn normalize_command(command: &str) -> String {
    let mut words: Vec<&str> = Vec::new();
    let mut skip = false;
    for word in command.split_whitespace() {
        if skip {
            skip = false;
            continue;
        }
        match word {
            "2>&1" | "2>/dev/null" | "|&" => continue,
            "-n" | "-c" if matches!(words.last(), Some(&"head") | Some(&"tail")) => {
                skip = true;
                continue;
            }
            w if (w.starts_with("-n") || w.starts_with('-')) && w[1..].trim_start_matches('n').chars().all(|c| c.is_ascii_digit()) && matches!(words.last(), Some(&"head") | Some(&"tail")) => continue,
            _ => words.push(word),
        }
    }
    // A pipe to head or tail only cuts the same output.
    let mut text = words.join(" ");
    for cut in ["| head", "| tail"] {
        if let Some(i) = text.find(cut) {
            let rest = &text[i + cut.len()..];
            if !rest.contains('|') && !rest.contains(';') && !rest.contains("&&") {
                text.truncate(i);
            }
        }
    }
    text.trim().to_lowercase()
}

/// A result without the parts that change on each run: result ids such
/// as `[r12]` and times such as `0.4s`.
fn normalize_result(text: &str) -> String {
    let rid = |w: &str| {
        let w = w.trim_matches(|c: char| "[](),.:;".contains(c));
        w.len() > 1 && w.starts_with('r') && w[1..].chars().all(|c| c.is_ascii_digit())
    };
    let time = |w: &str| {
        let w = w.trim_end_matches([']', ')', ',', '.']);
        w.len() > 1 && w.ends_with('s') && w[..w.len() - 1].chars().all(|c| c.is_ascii_digit() || c == '.')
    };
    text.split_whitespace().map(|w| if rid(w) { "r#" } else if time(w) { "#s" } else { w }).collect::<Vec<_>>().join(" ")
}

/// A text without its numbers, so that the same error at another line is
/// the same text.
fn without_numbers(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut digits = false;
    for c in text.chars() {
        if c.is_ascii_digit() {
            if !digits {
                out.push('#');
            }
            digits = true;
        } else {
            digits = false;
            out.push(c);
        }
    }
    out
}

/// The diagnostic of a failed check: its error lines, without numbers, so
/// that the same error at another line is the same diagnostic.
pub fn diagnostic(output: &str) -> String {
    let lines: Vec<&str> = output
        .lines()
        .map(str::trim)
        .filter(|l| {
            let lower = l.to_lowercase();
            lower.starts_with("error") || lower.contains(" error") || lower.contains("error:") || lower.contains("failed") || lower.contains("panicked")
        })
        .filter(|l| !l.starts_with("warning"))
        .take(6)
        .collect();
    without_numbers(&lines.join("\n"))
}

fn class(tool: &str, check: Option<(&str, bool)>, build: bool, changed: bool) -> Class {
    match tool {
        "read" | "outline" | "find_symbol" | "recall" => Class::Read,
        "grep" | "find" | "list" | "search" | "docs" | "web_search" | "web_fetch" | "guidance_search" | "guidance_query" => Class::Search,
        "edit" | "write" => Class::Edit,
        "run" if check.is_some() && build => Class::Build,
        "run" if check.is_some() => Class::Test,
        "run" if changed => Class::Edit,
        "run" => Class::Run,
        t if t.starts_with("piton_") => Class::Search,
        _ => Class::Other,
    }
}

/// The key of a call: its tool and its normalized arguments.
pub fn key(tool: &str, input: &Value) -> u64 {
    match tool {
        "run" => hash(&("run", normalize_command(input.get("command").and_then(Value::as_str).unwrap_or("")))),
        _ => {
            let mut text = input.to_string();
            text.retain(|c| !c.is_whitespace());
            hash(&(tool, text.to_lowercase()))
        }
    }
}

impl Monitor {
    // piton: ProgressAwareness.observation
    /// Observes one call. Returns the intervention when a pattern fires.
    /// `limit` is limits.stall_calls; 0 turns the safeguard off.
    pub fn observe(&mut self, root: &Path, call: &Call, limit: usize) -> Option<Intervention> {
        let class = class(call.tool, call.check, call.build, !call.changed.is_empty());
        self.count(class, call);
        let key = key(call.tool, call.input);
        let result = hash(&normalize_result(call.result));
        let mut progress = false;
        let mut news = false;
        let mut neutral = false;

        // Changes: only content that the file did not have before counts.
        let mut edited = false;
        for path in &call.changed {
            let content = std::fs::read(root.join(path)).map(|b| hash(&b)).unwrap_or(0);
            let history = self.contents.entry(path.clone()).or_default();
            if !history.contains(&content) {
                progress = true;
                edited = true;
                history.push(content);
                if history.len() > 16 {
                    history.remove(0);
                }
            }
            // A file that changed makes its reads new again.
            self.renewed.remove(path);
        }
        if edited {
            self.counts.edits += 1;
            self.outside = 0;
            self.outside_recent.clear();
        }

        // Checks: a pass after a failure, or a new diagnostic, is progress.
        let mut failure: Option<(u64, u32)> = None;
        if let Some((_, passed)) = call.check {
            // The kind of the check, not its command: a build is a build,
            // whatever filter follows it.
            let check = hash(if call.build { "build" } else { "test" });
            let before = self.checks.insert(check, passed);
            if passed {
                self.failures.remove(&check);
                if before == Some(false) {
                    progress = true;
                }
            } else {
                let diag = hash(&diagnostic(call.result));
                let entry = self.failures.entry(check).or_insert((diag, 0));
                if entry.0 == diag {
                    entry.1 += 1;
                } else {
                    *entry = (diag, 1);
                    progress = true;
                }
                failure = Some(*entry);
            }
        }

        // News: a key or a result not seen before, or a read of a file that
        // the conversation read before a renewal.
        if !self.seen.contains(&result) {
            news = true;
            if self.seen.len() < BOUND {
                self.seen.insert(result);
            }
        }
        if class == Class::Read && !news {
            if let Some(path) = call.input.get("path").and_then(Value::as_str) {
                if self.renewed.remove(path) {
                    neutral = true;
                }
            }
        }
        // A neutral read does not count as a repetition of its key.
        let earlier = self.keys.get(&key).copied();
        let repeats = match earlier {
            Some((r, n)) if r == result && neutral => n,
            Some((r, n)) if r == result => n + 1,
            _ => 1,
        };
        if self.keys.len() < BOUND || earlier.is_some() {
            self.keys.insert(key, (result, repeats));
        }
        if class == Class::Search {
            let keys = self.results.entry(result).or_default();
            if keys.len() < 64 {
                keys.insert(key);
            }
        }
        if repeats > 1 && !neutral {
            self.counts.repeated += 1;
            self.counts.repeated_bytes += call.result.len() as u64;
        }
        if matches!(class, Class::Read | Class::Search | Class::Run) && self.before_renewal.remove(&key) {
            self.counts.redundant_after_renewal += 1;
        }
        // piton: ProgressAwareness.observation
        // A read outside the project finds something new only when at
        // least half of its substantive lines are new. Edits and renewals do
        // not reset the lines.
        let mut dependency: Option<String> = None;
        self.dependencies.last = None;
        let package = package_of(call);
        let reads_dependency = package.is_some() || (call.outside && call.tool == "run" && reads_registry(call));
        if progress {
            // The information led to the implementation: the windows start
            // again. The known lines stay.
            for g in self.dependencies.groups.values_mut() {
                g.recent.clear();
            }
        }
        if reads_dependency {
            let group = package.unwrap_or_else(|| "dependency sources".to_string());
            if let Some(little) = self.dependency(&group, call) {
                news = !little;
                if self.dependencies.groups.get(&group).is_some_and(Group::diminishing) {
                    dependency = Some(group);
                }
            }
        }
        if call.outside && !reads_dependency {
            self.outside += 1;
            self.outside_recent.push_back(news);
            if self.outside_recent.len() > OUTSIDE_RECENT {
                self.outside_recent.pop_front();
            }
        }
        self.recent.push_back((key, result));
        if self.recent.len() > 12 {
            self.recent.pop_front();
        }

        if progress {
            self.level = 0;
            self.history.clear();
            self.no_news = 0;
        } else if news {
            self.no_news = 0;
        } else if !neutral {
            // A read of a file from before a renewal is neutral: it does
            // not count, and it does not reset the count.
            self.no_news += 1;
        }
        self.cooldown = self.cooldown.saturating_sub(1);
        // piton: ProgressAwareness.interventions
        // A long run of discoveries without a pattern lowers the level by
        // one step: the agent left the repetition.
        self.calm += 1;
        if news {
            self.calm_news += 1;
        }
        if self.calm >= CALM && self.level > 0 && self.level < 4 {
            if self.calm_news * 3 >= self.calm * 2 {
                self.level -= 1;
            }
            self.calm = 0;
            self.calm_news = 0;
        }

        // piton: ProgressAwareness.safeguard
        if limit > 0 && self.no_news >= limit {
            let detail = format!("{} calls in a row found nothing new.", self.no_news);
            return Some(self.fire(Pattern::NoNews, detail, true));
        }
        if progress || neutral || self.cooldown > 0 {
            return None;
        }
        // piton: ProgressAwareness.patterns
        let found = if let Some((_, n)) = failure.filter(|(_, n)| *n >= REPEATS) {
            Some((Pattern::RepeatedFailure, format!("`{}` failed {n} times in a row with the same diagnostic.", call.check.map(|c| c.0).unwrap_or(""))))
        } else if let Some(period) = self.cycle() {
            Some((Pattern::Loop, format!("The last {} calls repeat the {} calls before them with the same results.", period, period)))
        } else if repeats >= REPEATS {
            Some((Pattern::RepeatedCall, format!("The same {} call gave the same result {repeats} times{}.", call.tool, describe(call))))
        } else if class == Class::Search && self.results.get(&result).is_some_and(|k| k.len() >= REPEATS as usize) && !news {
            let n = self.results[&result].len();
            Some((Pattern::RepeatedResult, format!("{n} different searches gave the same result{}.", describe(call))))
        } else if let Some(name) = dependency {
            let group = self.dependencies.groups.get_mut(&name).expect("the group is known");
            group.since_note = 0;
            let (lines, known, signatures) = group.sums();
            let source = if name == "dependency sources" { name.clone() } else { format!("the dependency {name}") };
            let shown = if group.signatures.is_empty() { String::new() } else { format!(" They already showed: {}.", group.signatures.join("; ")) };
            Some((
                Pattern::DiminishingDependency,
                format!("The last {} reads of {source} returned {lines} lines, {}% of them shown before, and {signatures} new signatures, with different commands.{shown}", group.recent.len(), known * 100 / lines.max(1)),
            ))
        } else if call.outside && !reads_dependency && self.outside >= OUTSIDE_STALE && self.outside_recent.len() == OUTSIDE_RECENT && self.outside_recent.iter().filter(|n| !**n).count() * 4 >= OUTSIDE_RECENT * 3 {
            let detail = format!("{} calls read outside the project, such as dependency sources, since the last edit, and the recent ones found little new.", self.outside);
            self.outside = 0;
            self.outside_recent.clear();
            Some((Pattern::OutsideInvestigation, detail))
        } else if self.no_news >= NO_NEWS && self.no_news % NO_NEWS == 0 {
            Some((Pattern::NoNews, format!("{} calls in a row found nothing new.", self.no_news)))
        } else {
            None
        };
        found.map(|(pattern, detail)| self.fire(pattern, detail, false))
    }

    /// A period of 2 to 4 calls that repeats with the same results.
    fn cycle(&self) -> Option<usize> {
        let calls: Vec<&(u64, u64)> = self.recent.iter().collect();
        for period in 2..=4 {
            if calls.len() < period * 2 {
                break;
            }
            let n = calls.len();
            let (a, b) = (&calls[n - period * 2..n - period], &calls[n - period..]);
            // A loop needs different calls, not one call again.
            if a == b && a.iter().map(|c| c.0).collect::<HashSet<_>>().len() > 1 {
                return Some(period);
            }
        }
        None
    }

    // piton: ProgressAwareness.interventions
    fn fire(&mut self, pattern: Pattern, detail: String, safeguard: bool) -> Intervention {
        self.level = if safeguard { 4 } else { (self.level + 1).min(4) };
        self.cooldown = COOLDOWN;
        self.calm = 0;
        self.calm_news = 0;
        self.counts.interventions += 1;
        *self.counts.patterns.entry(pattern.event().to_string()).or_default() += 1;
        self.history.push(detail.clone());
        if self.history.len() > 8 {
            self.history.remove(0);
        }
        let step = match self.level {
            1 => Step::Inform,
            2 => Step::Redirect,
            3 => Step::Renew,
            _ => Step::Stop,
        };
        if step == Step::Renew {
            self.counts.renewals += 1;
        }
        if step == Step::Stop {
            self.stopped = Some(match pattern {
                Pattern::NoNews if safeguard => format!("no progress: {detail}"),
                _ => format!("repeated without progress: {detail}"),
            });
        }
        Intervention { pattern, step, detail }
    }

    /// Prepares a renewal: a read of a file that the old conversation read
    /// is neutral once. The level stays.
    pub fn renewed(&mut self, read: impl IntoIterator<Item = String>) {
        self.renewed.extend(read);
        self.recent.clear();
        self.before_renewal = self.keys.keys().copied().collect();
        // piton: ProgressAwareness.observation
        // A renewal clears no count of the monitor.
    }

    /// The recent dependency reads that the next note judges, and how
    /// many of them mostly repeated earlier lines.
    pub fn dependency_window(&self) -> (usize, usize) {
        self.dependencies.groups.values().map(|g| (g.recent.len(), g.recent.iter().filter(|x| x.new * 100 <= x.lines * (100 - DEPENDENCY_KNOWN) && x.signatures == 0).count())).max_by_key(|w| w.1).unwrap_or((0, 0))
    }

    /// The judgment of the last call on dependency sources: whether it
    /// found little new.
    pub fn last_dependency(&self) -> Option<bool> {
        self.dependencies.last
    }

    /// Records the result of a read of dependency sources in its group.
    /// Returns whether it found little new, or None when it has no
    /// substantial line.
    fn dependency(&mut self, name: &str, call: &Call) -> Option<bool> {
        let lines = substantial(call.result);
        let deps = &mut self.dependencies;
        if deps.groups.len() >= 64 && !deps.groups.contains_key(name) {
            return None;
        }
        let group = deps.groups.entry(name.to_string()).or_default();
        if lines.is_empty() {
            return None;
        }
        let mut gain = Gain { lines: lines.len(), ..Default::default() };
        for (id, line) in &lines {
            if deps.lines.contains(id) {
                continue;
            }
            gain.new += 1;
            if deps.lines.len() < BOUND * 4 {
                deps.lines.insert(*id);
            }
            if is_interface(line) {
                gain.signatures += 1;
                if group.signatures.len() < 8 {
                    group.signatures.push(without_location(line).trim_end_matches('{').trim().chars().take(100).collect());
                }
            }
        }
        // A new signature is a discovery, whatever the share.
        let little = gain.signatures == 0 && gain.new * 100 <= gain.lines * (100 - DEPENDENCY_KNOWN);
        deps.last = Some(little);
        group.recent.push_back(gain);
        if group.recent.len() > DEPENDENCY_WINDOW {
            group.recent.pop_front();
        }
        group.since_note += 1;
        Some(little)
    }

    fn count(&mut self, class: Class, call: &Call) {
        self.counts.calls += 1;
        self.counts.tool_ms += call.elapsed_ms;
        match class {
            Class::Read => self.counts.reads += 1,
            Class::Search => self.counts.searches += 1,
            _ => {}
        }
        if call.outside {
            self.counts.outside += 1;
        }
    }
}

/// The distinct substantial lines of a result, with their hashes.
fn substantial(result: &str) -> Vec<(u64, &str)> {
    let mut seen = HashSet::new();
    result
        .lines()
        .map(str::trim)
        .filter(|l| is_interface(l) || without_location(l).chars().filter(|c| !c.is_whitespace()).count() >= SUBSTANTIAL)
        .map(|l| (hash(without_location(l)), l))
        .filter(|(id, _)| seen.insert(*id))
        .collect()
}

/// True when a command names a path in a package registry or a vendored
/// dependency, though no package shows in it.
fn reads_registry(call: &Call) -> bool {
    let command = call.input.get("command").and_then(Value::as_str).unwrap_or("");
    [".cargo/registry", ".cargo/git", "node_modules", "site-packages", "/vendor/"].iter().any(|m| command.contains(m))
}

/// True for a line of a result that declares a public item.
fn is_interface(line: &str) -> bool {
    // A line of a search result starts with its path and its line number.
    let text = without_location(line);
    let text = text.trim_start().trim_start_matches(|c: char| c.is_ascii_digit() || c == '|' || c == ':').trim_start();
    ["pub fn ", "pub struct ", "pub enum ", "pub trait ", "pub type ", "pub async fn ", "pub const fn "].iter().any(|k| text.starts_with(k))
}

/// The dependency package that a call reads: the name and version from a
/// path in the cargo registry, a cargo git checkout, `node_modules` or
/// `site-packages`.
pub fn package_of(call: &Call) -> Option<String> {
    let mut words: Vec<&str> = Vec::new();
    for key in ["path", "command", "pattern"] {
        if let Some(text) = call.input.get(key).and_then(Value::as_str) {
            words.extend(text.split(|c: char| c.is_whitespace() || ";&|()\"'=".contains(c)));
        }
    }
    words.into_iter().find_map(package_in)
}

fn package_in(path: &str) -> Option<String> {
    let parts: Vec<&str> = path.split('/').collect();
    let after = |marker: &[&str], skip: usize| -> Option<String> {
        let at = parts.windows(marker.len()).position(|w| w == marker)?;
        parts.get(at + marker.len() + skip).filter(|p| !p.is_empty()).map(|p| p.to_string())
    };
    after(&[".cargo", "registry", "src"], 1)
        .or_else(|| after(&[".cargo", "git", "checkouts"], 0))
        .or_else(|| after(&["node_modules"], 0))
        .or_else(|| after(&["site-packages"], 0))
}

/// The subject of a call in a few words.
fn describe(call: &Call) -> String {
    let subject = ["command", "pattern", "query", "path", "name", "url"].iter().find_map(|k| call.input.get(*k).and_then(Value::as_str));
    match subject {
        Some(s) => {
            let s: String = s.chars().take(80).collect();
            format!(" (`{s}`)")
        }
        None => String::new(),
    }
}

// piton: ProgressAwareness.patterns
/// True when a call reads a path outside the project and outside the
/// temporary directory.
pub fn reads_outside(root: &Path, name: &str, input: &Value) -> bool {
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let temp = std::env::temp_dir();
    let outside = |word: &str| -> bool {
        let path = if let Some(rest) = word.strip_prefix("~/") {
            match &home {
                Some(home) => home.join(rest),
                None => return false,
            }
        } else if word.starts_with('/') {
            PathBuf::from(word)
        } else {
            return false;
        };
        !path.starts_with(root) && !path.starts_with(&temp) && !path.starts_with("/tmp") && !path.starts_with("/dev") && !path.starts_with("/proc") && path.exists()
    };
    match name {
        "read" | "outline" | "search" | "find" | "grep" | "list" | "find_symbol" => input.get("path").and_then(Value::as_str).is_some_and(|p| outside(p.trim())),
        "run" => {
            let command = input.get("command").and_then(Value::as_str).unwrap_or("");
            command.split(|c: char| c.is_whitespace() || ";&|()\"'=".contains(c)).any(|w| !w.is_empty() && outside(w))
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn root() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-monitor-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        dir
    }

    fn run(m: &mut Monitor, command: &str, result: &str, outside: bool) -> Option<Intervention> {
        let input = json!({"command": command});
        m.observe(&root(), &Call { tool: "run", input: &input, result, is_error: false, changed: vec![], check: None, build: false, outside, elapsed_ms: 1 }, 60)
    }

    fn check(m: &mut Monitor, command: &str, output: &str, passed: bool) -> Option<Intervention> {
        let input = json!({"command": command});
        m.observe(&root(), &Call { tool: "run", input: &input, result: output, is_error: !passed, changed: vec![], check: Some((command, passed)), build: true, outside: false, elapsed_ms: 1 }, 60)
    }

    fn edit(m: &mut Monitor, path: &str, content: &str) -> Option<Intervention> {
        std::fs::write(root().join(path), content).unwrap();
        let input = json!({"changes": [{"path": path, "content": content}]});
        m.observe(&root(), &Call { tool: "edit", input: &input, result: "edited", is_error: false, changed: vec![path.into()], check: None, build: false, outside: false, elapsed_ms: 1 }, 60)
    }

    #[test]
    fn result_ids_and_times_do_not_change_a_result() {
        assert_eq!(normalize_result("[r4] [exit code 0 after 0.1s]"), normalize_result("[r9] [exit code 0 after 2.5s]"));
        assert_ne!(normalize_result("fn part1()"), normalize_result("fn part2()"));
    }

    #[test]
    fn cosmetic_differences_are_the_same_command() {
        assert_eq!(normalize_command("grep -rn Foo ~/.cargo/registry | head -20"), normalize_command("grep -rn Foo  ~/.cargo/registry 2>&1 | head -50"));
        assert_ne!(normalize_command("grep Foo a"), normalize_command("grep Bar a"));
    }

    #[test]
    fn the_same_call_with_the_same_result_fires_on_the_third() {
        let mut m = Monitor::default();
        assert!(run(&mut m, "ls src", "a.rs", false).is_none());
        assert!(run(&mut m, "ls src", "a.rs", false).is_none());
        let fired = run(&mut m, "ls  src", "a.rs", false).expect("a repeated call");
        assert_eq!((fired.pattern, fired.step), (Pattern::RepeatedCall, Step::Inform));
    }

    #[test]
    fn the_same_diagnostic_three_times_fires_even_with_edits() {
        let mut m = Monitor::default();
        let error = "error[E0308]: mismatched types at src/a.rs:12";
        assert!(check(&mut m, "cargo build", error, false).is_none());
        edit(&mut m, "m1.rs", "one");
        assert!(check(&mut m, "cargo build", &error.replace("12", "14"), false).is_none());
        edit(&mut m, "m1.rs", "two");
        let fired = check(&mut m, "cargo build", error, false).expect("a repeated failure");
        assert_eq!(fired.pattern, Pattern::RepeatedFailure);
    }

    #[test]
    fn an_edit_back_to_earlier_content_is_not_progress() {
        let mut m = Monitor::default();
        edit(&mut m, "m2.rs", "a");
        edit(&mut m, "m2.rs", "b");
        m.level = 2;
        edit(&mut m, "m2.rs", "a");
        assert_eq!(m.level, 2, "a revert does not reset the monitor");
        edit(&mut m, "m2.rs", "c");
        assert_eq!(m.level, 0);
    }

    #[test]
    fn a_two_call_loop_fires() {
        let mut m = Monitor::default();
        let mut fired = None;
        for _ in 0..3 {
            fired = fired.or(run(&mut m, "grep -rn Thing src", "src/a.rs:1", false));
            fired = fired.or(run(&mut m, "cat src/a.rs", "fn thing() {}", false));
        }
        assert_eq!(fired.map(|f| f.pattern), Some(Pattern::Loop));
    }

    #[test]
    fn interventions_escalate_to_a_stop_without_progress() {
        let mut m = Monitor::default();
        let mut steps = Vec::new();
        let mut calls = Vec::new();
        for i in 0..200 {
            if let Some(f) = run(&mut m, &format!("grep -rn Widget{} ~/.cargo/registry", i % 3), "no match", true) {
                steps.push(f.step);
                calls.push(i + 1);
                if f.step == Step::Stop {
                    break;
                }
            }
        }
        assert_eq!(steps, [Step::Inform, Step::Redirect, Step::Renew, Step::Stop]);
        eprintln!("interventions at calls {calls:?}");
        assert!(calls[3] <= 20, "the stop comes long before 90 calls: {calls:?}");
        assert!(m.stopped.is_some());
    }

    #[test]
    fn new_information_in_the_project_never_fires() {
        let mut m = Monitor::default();
        for i in 0..200 {
            let input = json!({"path": format!("src/file{i}.rs")});
            let content = format!("fn f{i}() {{}}");
            let fired = m.observe(&root(), &Call { tool: "read", input: &input, result: &content, is_error: false, changed: vec![], check: None, build: false, outside: false, elapsed_ms: 1 }, 60);
            assert!(fired.is_none(), "a productive investigation at call {i}");
        }
    }

    #[test]
    fn a_read_after_a_renewal_is_neutral_once() {
        let mut m = Monitor::default();
        let input = json!({"path": "src/a.rs"});
        let read = |m: &mut Monitor| m.observe(&root(), &Call { tool: "read", input: &input, result: "same", is_error: false, changed: vec![], check: None, build: false, outside: false, elapsed_ms: 1 }, 60);
        read(&mut m);
        read(&mut m);
        m.renewed(["src/a.rs".to_string()]);
        assert_eq!(m.no_news, 1, "the second read found nothing new");
        assert!(read(&mut m).is_none(), "the first read after the renewal is neutral");
        assert_eq!(m.no_news, 1, "a renewal clears no count, and a neutral read does not count");
        read(&mut m);
        assert_eq!(m.no_news, 2, "a second read after the renewal counts");
        assert_eq!(m.counts.redundant_after_renewal, 1, "the read repeated a call from before the renewal");
    }
}

