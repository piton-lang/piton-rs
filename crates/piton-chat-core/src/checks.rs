//! The parts of a command and the settlement of checks.
//!
//! piton: ExecutionReliability.checks
//!
//! A command is read by its parts. Quoted text, heredocs and comments are
//! data, so a search for `test` is not a test. Each check has a record, and
//! a failed check stays outstanding until a later success covers it.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// What one part of a command does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Purpose {
    Test,
    Build,
    Lint,
    /// It only reads: a search, a listing or a filter.
    Read,
    /// It starts the program of the project.
    Launch,
    /// It is known to change files.
    Write,
    /// The harness does not know what it does.
    Other,
}

impl Purpose {
    pub fn is_check(self) -> bool {
        matches!(self, Purpose::Test | Purpose::Build | Purpose::Lint)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Purpose::Test => "test",
            Purpose::Build => "build",
            Purpose::Lint => "lint",
            Purpose::Read => "read",
            Purpose::Launch => "launch",
            Purpose::Write => "write",
            Purpose::Other => "command",
        }
    }
}

/// The separator after a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum After {
    End,
    Next,
    And,
    Or,
    Pipe,
    Background,
}

/// One simple command of a command line.
#[derive(Debug, Clone)]
pub struct Part {
    pub words: Vec<String>,
    pub after: After,
    pub purpose: Purpose,
    /// True when it writes to a file through a redirection.
    pub redirects: bool,
    /// The directory of the part, as `cd` before it gives.
    pub dir: String,
    /// The bytes of the part in the command.
    pub start: usize,
    pub end: usize,
    pub heredoc: bool,
}

impl Part {
    /// The part in words, without its filter and its redirections.
    pub fn text(&self) -> String {
        let words: Vec<String> = self.words.iter().map(|w| if w.is_empty() || w.contains(|c: char| c.is_whitespace() || "'\"$;&|<>()".contains(c)) { format!("'{}'", w.replace('\'', "'\\''")) } else { w.clone() }).collect();
        let text = words.join(" ");
        if self.dir.is_empty() { text } else { format!("cd {} && {text}", self.dir) }
    }

    /// True when the part can change the files of the project.
    pub fn may_write(&self) -> bool {
        self.redirects || matches!(self.purpose, Purpose::Write | Purpose::Other)
    }
}

/// The words of shell control flow. A part with one of them is inside a
/// block that this reader does not model.
const CONTROL: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "function", "{", "}", "("];

/// A check that the project file names, such as a test script.
// piton: ExecutionReliability.checks
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectCheck {
    pub command: String,
    /// test, build or lint.
    pub kind: Purpose,
    /// True when it must pass on the final files.
    #[serde(default)]
    pub required: bool,
}

impl ProjectCheck {
    /// True when a part runs this command, with or without more arguments.
    fn names(&self, words: &[String]) -> bool {
        let clean = |w: &String| w.trim_start_matches("./").to_string();
        let mine: Vec<String> = self.command.split_whitespace().map(|w| clean(&w.to_string())).collect();
        let theirs: Vec<String> = words.iter().map(clean).collect();
        let shell = |w: &str| matches!(program(w), "sh" | "bash" | "zsh");
        let bare = |list: &[String]| if list.len() > 1 && shell(&list[0]) { list[1..].to_vec() } else { list.to_vec() };
        let (mine, theirs) = (bare(&mine), bare(&theirs));
        !mine.is_empty() && theirs.starts_with(&mine)
    }
}

/// The simple commands, with the purpose that the project gives its own
/// checks.
pub fn parts_with(command: &str, project: &[ProjectCheck]) -> Vec<Part> {
    let mut all = parts(command);
    for part in &mut all {
        if let Some(check) = project.iter().find(|c| c.names(&part.words)) {
            part.purpose = check.kind;
        }
    }
    all
}

/// What a part covers. A script of the project has one scope for each way
/// to start it.
fn scope_of(part: &Part, project: &[ProjectCheck]) -> Scope {
    let Some(check) = project.iter().find(|c| c.names(&part.words)).filter(|_| !purpose(&part.words).is_check()) else { return Scope::of(part) };
    let name = check.command.split_whitespace().last().unwrap_or("").trim_start_matches("./");
    let rest = part.words.iter().skip_while(|w| w.trim_start_matches("./") != name).skip(1);
    Scope { runner: name.to_string(), dir: part.dir.clone(), filters: rest.cloned().collect(), ..Default::default() }
}

/// Splits a command line into its simple commands.
pub fn parts(command: &str) -> Vec<Part> {
    let bytes = command.as_bytes();
    let mut out: Vec<Part> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut open = false;
    let mut start: Option<usize> = None;
    let mut redirects = false;
    let mut target = false;
    let mut heredocs: Vec<(String, bool)> = Vec::new();
    let mut had_heredoc = false;
    let mut i = 0;
    macro_rules! end_word {
        () => {
            if open {
                let w = std::mem::take(&mut word);
                open = false;
                if target {
                    target = false;
                    if !w.starts_with('&') && w != "/dev/null" && w != "/dev/stderr" && w != "/dev/stdout" {
                        redirects = true;
                    }
                } else {
                    words.push(w);
                }
            }
        };
    }
    macro_rules! end_part {
        ($after:expr, $at:expr) => {
            end_word!();
            if !words.is_empty() || redirects {
                out.push(Part { words: std::mem::take(&mut words), after: $after, purpose: Purpose::Other, redirects, dir: String::new(), start: start.unwrap_or($at), end: $at, heredoc: had_heredoc });
            } else if let Some(last) = out.last_mut() {
                if $after != After::Next && $after != After::End {
                    last.after = $after;
                }
            }
            redirects = false;
            had_heredoc = false;
            start = None;
        };
    }
    while i < bytes.len() {
        let c = command[i..].chars().next().unwrap();
        let next = bytes.get(i + 1).copied();
        if !c.is_whitespace() && start.is_none() && !matches!(c, ';' | '&' | '|') {
            start = Some(i);
        }
        match c {
            '\\' => {
                if next == Some(b'\n') {
                    i += 2;
                    continue;
                }
                if let Some(escaped) = command[i + 1..].chars().next() {
                    word.push(escaped);
                    open = true;
                    i += 1 + escaped.len_utf8();
                    continue;
                }
            }
            '\'' => {
                let rest = &command[i + 1..];
                let close = rest.find('\'').unwrap_or(rest.len());
                word.push_str(&rest[..close]);
                open = true;
                i += close + 2;
                continue;
            }
            '"' => {
                let mut k = i + 1;
                open = true;
                while k < bytes.len() && bytes[k] != b'"' {
                    if bytes[k] == b'\\' && k + 1 < bytes.len() {
                        k += 1;
                    }
                    let ch = command[k..].chars().next().unwrap_or(' ');
                    word.push(ch);
                    k += ch.len_utf8();
                }
                i = k + 1;
                continue;
            }
            '#' if !open => {
                end_word!();
                i += command[i..].find('\n').unwrap_or(command.len() - i);
                if words.is_empty() {
                    start = None;
                }
                continue;
            }
            '\n' => {
                end_part!(After::Next, i);
                i += 1;
                // The bodies of the heredocs of this line are data.
                for (mark, strip) in std::mem::take(&mut heredocs) {
                    while i < bytes.len() {
                        let end = command[i..].find('\n').map(|n| i + n).unwrap_or(command.len());
                        let line = &command[i..end];
                        i = (end + 1).min(command.len());
                        if (if strip { line.trim_start_matches('\t') } else { line }) == mark {
                            break;
                        }
                    }
                }
                continue;
            }
            '<' if command[i..].starts_with("<<") && !command[i..].starts_with("<<<") => {
                end_word!();
                let strip = command[i + 2..].starts_with('-');
                let from = i + 2 + usize::from(strip);
                let rest = command[from..].trim_start_matches(' ');
                let skipped = command[from..].len() - rest.len();
                let length = rest.find(|c: char| c.is_whitespace() || ";&|)".contains(c)).unwrap_or(rest.len());
                heredocs.push((rest[..length].replace(['\'', '"', '\\'], ""), strip));
                had_heredoc = true;
                i = from + skipped + length;
                continue;
            }
            '<' => {
                end_word!();
                // The source of an input redirection is no argument.
                let rest = command[i + 1..].trim_start_matches(['<', ' ']);
                let length = rest.find(|c: char| c.is_whitespace() || ";&|)".contains(c)).unwrap_or(rest.len());
                i = command.len() - rest.len() + length;
                continue;
            }
            '>' => {
                // A number before it is a descriptor, not an argument.
                if open && word.chars().all(|c| c.is_ascii_digit()) {
                    word.clear();
                    open = false;
                } else {
                    end_word!();
                }
                i += 1;
                while matches!(bytes.get(i), Some(b'>' | b'|')) {
                    i += 1;
                }
                if bytes.get(i) == Some(&b'&') {
                    i += 1;
                    while bytes.get(i).is_some_and(|b| b.is_ascii_digit() || *b == b'-') {
                        i += 1;
                    }
                } else {
                    target = true;
                }
                continue;
            }
            ';' => {
                end_part!(After::Next, i);
            }
            '&' if next == Some(b'&') => {
                end_part!(After::And, i);
                i += 2;
                continue;
            }
            '&' if next == Some(b'>') => {
                end_word!();
                i += 1;
                continue;
            }
            '&' => {
                end_part!(After::Background, i);
            }
            '|' if next == Some(b'|') => {
                end_part!(After::Or, i);
                i += 2;
                continue;
            }
            '|' => {
                end_part!(After::Pipe, i);
                if next == Some(b'&') {
                    i += 1;
                }
            }
            '(' | ')' if !open => {
                if c == '(' {
                    words.push("(".into());
                }
            }
            c if c.is_whitespace() => {
                end_word!();
            }
            c => {
                word.push(c);
                open = true;
            }
        }
        i += c.len_utf8();
    }
    end_part!(After::End, command.len());
    let _ = (start, redirects, had_heredoc, target, open);
    if let Some(last) = out.last_mut() {
        if last.after != After::Background {
            last.after = After::End;
        }
    }
    // The directory of each part, and what it does.
    let mut dir = String::new();
    let mut done = Vec::new();
    for mut part in out {
        // Control words in front are not the command.
        let controlled = part.words.iter().take_while(|w| CONTROL.contains(&w.as_str())).count();
        part.words.drain(..controlled);
        if part.words.is_empty() && !part.redirects {
            continue;
        }
        if part.words.first().is_some_and(|w| w == "cd") && part.words.len() == 2 {
            let to = part.words[1].trim_end_matches('/').trim_start_matches("./").to_string();
            dir = if to.starts_with('/') || dir.is_empty() { to } else if to == "." { dir } else { format!("{dir}/{to}") };
            part.purpose = Purpose::Read;
            done.push(part);
            continue;
        }
        part.dir = dir.clone();
        strip_wrappers(&mut part.words);
        // The text of `sh -c` is a command line of its own.
        let shell = part.words.first().map(|w| program(w)).is_some_and(|p| matches!(p, "sh" | "bash" | "zsh" | "dash"));
        if shell {
            if let Some(at) = part.words.iter().position(|w| w.starts_with('-') && w.ends_with('c')) {
                if let Some(script) = part.words.get(at + 1).cloned() {
                    let mut inner = parts(&script);
                    for p in inner.iter_mut() {
                        if p.dir.is_empty() {
                            p.dir = part.dir.clone();
                        }
                        p.start = part.start;
                        p.end = part.end;
                        p.heredoc = true;
                    }
                    if let Some(last) = inner.last_mut() {
                        last.after = part.after;
                    }
                    done.extend(inner);
                    continue;
                }
            }
        }
        part.purpose = purpose(&part.words);
        done.push(part);
    }
    done
}

fn program(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Removes variable assignments and programs that only start another one.
fn strip_wrappers(words: &mut Vec<String>) {
    loop {
        let Some(first) = words.first() else { return };
        let assignment = first.split_once('=').is_some_and(|(n, _)| !n.is_empty() && n.chars().all(|c| c.is_alphanumeric() || c == '_'));
        if assignment || matches!(program(first), "env" | "time" | "nohup" | "exec" | "command" | "nice" | "stdbuf" | "sudo" | "xvfb-run" | "setsid" | "!") {
            words.remove(0);
            while words.len() > 1 && words[0].starts_with('-') && !assignment {
                words.remove(0);
            }
        } else if program(first) == "timeout" && words.len() > 1 {
            words.remove(0);
            while words.len() > 1 && (words[0].starts_with('-') || words[0].starts_with(|c: char| c.is_ascii_digit())) {
                words.remove(0);
            }
        } else {
            return;
        }
    }
}

const READERS: &[&str] = &[
    "grep", "egrep", "fgrep", "rg", "ag", "fd", "ls", "cat", "bat", "head", "tail", "awk", "wc", "which", "whereis", "type", "sort", "uniq", "cut", "tr", "echo", "printf", "pwd", "stat", "file", "du", "df", "tree", "ps", "pgrep", "date",
    "sleep", "true", "false", "test", "[", "[[", "less", "diff", "cmp", "jq", "column", "nl", "basename", "dirname", "realpath", "readlink", "uname", "id", "whoami", "hostname", "set", "export", "unset", "wait", "exit", "read", "tput", "lsof", "free",
    "strings", "hexdump", "xxd", "od", "md5sum", "sha256sum", "identify",
];
const WRITERS: &[&str] = &["rm", "mv", "cp", "touch", "mkdir", "rmdir", "tee", "ln", "install", "rsync", "patch", "dd", "truncate", "tar", "unzip"];
const NEITHER: &[&str] = &["kill", "pkill", "killall", "man", "docker", "podman", "ssh", "curl", "wget"];

/// What a simple command does, from its program and its first arguments.
pub fn purpose(words: &[String]) -> Purpose {
    let Some(first) = words.first() else { return Purpose::Other };
    let name = program(first);
    let args: Vec<&str> = words[1..].iter().map(String::as_str).collect();
    let plain: Vec<&str> = args.iter().copied().filter(|a| !a.starts_with('-') && !a.starts_with('+')).collect();
    if READERS.contains(&name) {
        return Purpose::Read;
    }
    if WRITERS.contains(&name) {
        return Purpose::Write;
    }
    if NEITHER.contains(&name) {
        return Purpose::Other;
    }
    if name == "sed" || name == "find" {
        let writes = args.iter().any(|a| a.starts_with("-i") && name == "sed" || *a == "--in-place" || matches!(*a, "-delete" | "-exec" | "-execdir") && name == "find");
        return if writes { Purpose::Write } else { Purpose::Read };
    }
    if name == "git" {
        return if plain.first().is_some_and(|s| matches!(*s, "status" | "log" | "diff" | "show" | "grep" | "blame" | "ls-files" | "rev-parse" | "branch" | "describe")) { Purpose::Read } else { Purpose::Write };
    }
    if args.iter().any(|a| *a == "--fix") {
        return Purpose::Write;
    }
    if name == "cargo" {
        return match plain.first().copied() {
            Some("test" | "t" | "nextest") => Purpose::Test,
            Some("build" | "b" | "check" | "c" | "rustc") => Purpose::Build,
            Some("clippy") => Purpose::Lint,
            Some("fmt") if args.contains(&"--check") => Purpose::Lint,
            Some("run" | "r") => Purpose::Launch,
            Some("fmt" | "fix" | "add" | "remove" | "update" | "init" | "new" | "generate") => Purpose::Write,
            Some("tree" | "metadata" | "search" | "info" | "doc") => Purpose::Read,
            _ => Purpose::Other,
        };
    }
    // A general runner names the check itself, or in its first arguments.
    let named = std::iter::once(name).chain(plain.iter().take(3).copied().filter(|w| !w.contains('/'))).flat_map(|w| w.split(':'));
    for word in named {
        match word {
            "test" | "tests" | "pytest" | "unittest" | "jest" | "vitest" | "nextest" => return Purpose::Test,
            "build" | "tsc" => return Purpose::Build,
            "check" | "clippy" | "lint" | "eslint" | "vet" | "mypy" | "typecheck" => return Purpose::Lint,
            _ => {}
        }
    }
    if name == "make" && plain.is_empty() {
        return Purpose::Build;
    }
    if first.contains("target/") || first.starts_with("./") && !name.ends_with(".sh") && !name.ends_with(".py") || plain.iter().take(2).any(|w| matches!(*w, "dev" | "start" | "serve")) {
        return Purpose::Launch;
    }
    Purpose::Other
}

/// The checks of a command, in order.
pub fn checks_of(command: &str) -> Vec<Part> {
    parts(command).into_iter().filter(|p| p.purpose.is_check()).collect()
}

/// True when a part of the command checks the work.
pub fn is_check(command: &str) -> bool {
    parts(command).iter().any(|p| p.purpose.is_check())
}

/// [`is_check`] with the checks that the project names.
pub fn is_check_in(command: &str, project: &[ProjectCheck]) -> bool {
    parts_with(command, project).iter().any(|p| p.purpose.is_check())
}

/// True when the command checks the work only by a build.
pub fn is_build(command: &str) -> bool {
    let checks = checks_of(command);
    !checks.is_empty() && checks.iter().all(|p| p.purpose == Purpose::Build)
}

/// What a check covers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    /// The program that runs it, such as `cargo` or `npm test`.
    pub runner: String,
    pub dir: String,
    pub packages: BTreeSet<String>,
    pub workspace: bool,
    /// The kinds of targets, such as `--lib` or `--test parser`.
    pub targets: BTreeSet<String>,
    /// The filters that select some of it. Empty means all.
    pub filters: BTreeSet<String>,
    /// The options that change what it proves.
    pub config: BTreeSet<String>,
    /// True for a check that compiles but does not link.
    pub partial: bool,
}

/// Options of reports. They never change what a check proves.
const QUIET: &[&str] = &["-q", "--quiet", "-v", "-vv", "-vvv", "--verbose", "--nocapture", "--no-capture", "--show-output", "-s", "--color", "--message-format", "--no-fail-fast", "--offline", "--locked", "--frozen", "-j", "--jobs", "--test-threads", "--keep-going", "--timings", "--tb", "-x"];
const VALUED: &[&str] = &["--color", "--message-format", "-j", "--jobs", "--test-threads", "--features", "-F", "--target", "--profile", "--manifest-path", "--target-dir", "--config", "--skip"];
const SELECTORS: &[&str] = &["-k", "-m", "-t", "-run", "--grep", "--testNamePattern", "--filter"];

impl Scope {
    pub fn of(part: &Part) -> Scope {
        let name = program(part.words.first().map(String::as_str).unwrap_or("")).to_string();
        let cargo = name == "cargo";
        let mut scope = Scope { runner: name.clone(), dir: part.dir.clone(), ..Default::default() };
        let mut args = part.words[1.min(part.words.len())..].iter().peekable();
        let mut verb = false;
        while let Some(arg) = args.next() {
            let (key, inline) = match arg.split_once('=') {
                Some((k, v)) if k.starts_with('-') => (k.to_string(), Some(v.to_string())),
                _ => (arg.clone(), None),
            };
            if arg == "--" || arg.starts_with('+') || arg.starts_with("2>") {
                continue;
            }
            let mut value = |inline: Option<String>| inline.or_else(|| args.next().cloned()).unwrap_or_default();
            match key.as_str() {
                "-p" | "--package" if cargo => {
                    scope.packages.insert(value(inline));
                }
                "--workspace" | "--all" if cargo => scope.workspace = true,
                "--lib" | "--bins" | "--tests" | "--examples" | "--benches" | "--all-targets" | "--doc" if cargo => {
                    scope.targets.insert(key);
                }
                "--bin" | "--test" | "--example" | "--bench" if cargo => {
                    let v = value(inline);
                    scope.targets.insert(format!("{key} {v}"));
                }
                k if SELECTORS.contains(&k) => {
                    let v = value(inline);
                    scope.filters.insert(v);
                }
                k if QUIET.contains(&k) => {
                    if VALUED.contains(&k) && inline.is_none() {
                        value(None);
                    }
                }
                k if k.starts_with('-') => {
                    let k = if k == "-r" && cargo { "--release" } else { k };
                    let text = match (VALUED.contains(&k), inline) {
                        (_, Some(v)) => format!("{k}={v}"),
                        (true, None) => format!("{k}={}", value(None)),
                        (false, None) => k.to_string(),
                    };
                    scope.config.insert(text);
                }
                word if !verb && (cargo || matches!(name.as_str(), "npm" | "pnpm" | "yarn" | "bun" | "npx" | "go" | "just" | "make" | "python" | "python3" | "piton" | "deno" | "dotnet" | "mix" | "gradle" | "gradlew")) => {
                    if word == "run" || word == "-m" {
                        continue;
                    }
                    verb = true;
                    if cargo {
                        scope.partial = matches!(word, "check" | "c");
                    } else {
                        scope.runner = format!("{name} {word}");
                    }
                }
                word => {
                    scope.filters.insert(word.trim_start_matches("./").to_string());
                }
            }
        }
        scope
    }

    /// True when a success with this scope proves what the other scope
    /// failed to prove. It is equal or wider, with the same configuration.
    pub fn covers(&self, other: &Scope, test: bool) -> bool {
        let packages = self.workspace || (!other.workspace && (self.packages == other.packages || !other.packages.is_empty() && other.packages.is_subset(&self.packages)));
        let wide = self.targets.contains("--all-targets");
        let needs: Vec<&String> = other.targets.iter().filter(|t| !self.targets.contains(*t)).collect();
        let targets = wide || if self.targets.is_empty() { needs.iter().all(|t| !matches!(t.as_str(), "--all-targets" | "--benches") && (test || matches!(t.as_str(), "--lib" | "--bins") || t.starts_with("--bin "))) } else { !other.targets.is_empty() && needs.is_empty() };
        // A test filter of cargo is a part of a name, so a shorter one
        // selects more.
        let narrower = |f: &String| other.filters.iter().any(|o| self.runner == "cargo" && o.contains(f.as_str()));
        let filters = self.filters.is_empty() || self.filters == other.filters || (other.filters.len() == 1 && self.filters.len() == 1 && self.filters.iter().all(narrower));
        self.runner == other.runner && self.dir == other.dir && self.config == other.config && !(self.partial && !other.partial) && packages && targets && filters
    }
}

/// The outcome of a check as the harness knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    Passed,
    Failed,
    /// The status of the command does not tell.
    Unknown,
    /// The check could not start, such as a missing program.
    NotRun,
}

/// The record of one check.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Check {
    pub purpose: Purpose,
    pub scope: Scope,
    /// The check alone, without the rest of its command line.
    pub command: String,
    /// The revision of the project inputs that it saw.
    pub revision: usize,
    pub outcome: Outcome,
    pub rid: String,
    pub step: usize,
    /// Why it did not run.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    /// True when the output shows that tests ran and one of them failed.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ran: bool,
}

/// The reason of a run whose runner selected nothing.
pub const ZERO: &str = "its runner selected zero tests";

impl Check {
    /// True when this later success settles a failure.
    pub fn settles(&self, failure: &Check) -> bool {
        self.outcome == Outcome::Passed && self.purpose == failure.purpose && self.revision >= failure.revision && self.scope.covers(&failure.scope, self.purpose == Purpose::Test)
    }
}

/// The checks of one handoff and the revision of its inputs.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Settlement {
    pub checks: Vec<Check>,
    /// The count of changes of the project inputs.
    pub revision: usize,
    /// The checks that the project file names.
    #[serde(default)]
    pub project: Vec<ProjectCheck>,
}

/// The counts of the runs of one handoff. Each display uses them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tally {
    pub passed: usize,
    pub failed: usize,
    pub not_run: usize,
    pub unknown: usize,
    pub tests: usize,
    pub builds: usize,
}

/// The facts of one finished command.
pub struct Finished<'a> {
    pub command: &'a str,
    /// The directory of the project, which a `cd` can name.
    pub root: &'a str,
    pub failed: bool,
    pub cancelled: bool,
    pub output: &'a str,
    /// The status of each check part by its order, when the shell gave it.
    pub statuses: &'a [(usize, i32)],
    /// True when the command changed inputs of the project.
    pub wrote: bool,
    pub rid: &'a str,
    pub step: usize,
}

impl Settlement {
    /// Records the checks of a command. Returns them, with whether the
    /// command changed the inputs after the program of a check.
    pub fn record(&mut self, done: &Finished<'_>) -> Vec<Check> {
        let parts = parts_with(done.command, &self.project);
        let first = parts.iter().position(|p| p.purpose.is_check());
        let last = parts.iter().rposition(|p| p.purpose.is_check());
        if done.wrote {
            self.revision += 1;
        }
        let (Some(_), Some(last)) = (first, last) else { return Vec::new() };
        // A write after a check, or between checks, makes it older than
        // the files.
        let mut out = Vec::new();
        for (order, (index, part)) in parts.iter().enumerate().filter(|(_, p)| p.purpose.is_check()).enumerate() {
            let later_write = done.wrote && parts[index + 1..].iter().any(Part::may_write);
            let revision = if later_write { self.revision - 1 } else { self.revision };
            let mut scope = scope_of(part, &self.project);
            scope.dir = relative(&scope.dir, done.root);
            let mut outcome = outcome(&parts, index, last, order, done);
            let mut why = None;
            if outcome == Outcome::Failed {
                if let Some(reason) = unselected(part, done.output) {
                    (outcome, why) = (Outcome::NotRun, Some(reason));
                }
            }
            if part.purpose == Purpose::Test && outcome == Outcome::Passed && crate::workflow::zero_tests(done.output) {
                // A runner that selected zero tests tested nothing. Behind a
                // filter the summary can be one of several: it then proves
                // that only for a run without a selection of tests.
                outcome = match (part.after == After::Pipe, scope.filters.is_empty()) {
                    (false, _) => Outcome::NotRun,
                    (true, true) => Outcome::Passed,
                    (true, false) => Outcome::Unknown,
                };
                why = (outcome == Outcome::NotRun).then(|| ZERO.to_string());
            }
            let mut text = part.clone();
            text.dir = scope.dir.clone();
            out.push(Check { purpose: part.purpose, scope, command: text.text(), revision, outcome, rid: done.rid.to_string(), step: done.step, why, ran: part.purpose == Purpose::Test && outcome == Outcome::Failed && tests_failed(done.output) });
        }
        self.checks.extend(out.iter().cloned());
        out
    }

    /// The failed checks that no later success covers, the latest of each
    /// scope.
    // piton: ExecutionReliability.checks
    pub fn open(&self) -> Vec<&Check> {
        let mut out: Vec<&Check> = Vec::new();
        for (index, failure) in self.checks.iter().enumerate().filter(|(_, c)| c.outcome == Outcome::Failed) {
            let settled = self.checks[index + 1..].iter().any(|c| c.settles(failure));
            let again = self.checks[index + 1..].iter().any(|c| c.outcome == Outcome::Failed && c.purpose == failure.purpose && c.scope == failure.scope);
            if !settled && !again {
                out.push(failure);
            }
        }
        out
    }

    /// Each run with a known result, in order: the command and whether it
    /// passed.
    pub fn results(&self) -> Vec<(String, bool)> {
        self.checks.iter().filter(|c| matches!(c.outcome, Outcome::Passed | Outcome::Failed)).map(|c| (c.command.clone(), c.outcome == Outcome::Passed)).collect()
    }

    pub fn tally(&self) -> Tally {
        let of = |outcome| self.checks.iter().filter(|c| c.outcome == outcome).count();
        let kind = |purpose| self.checks.iter().filter(|c| c.purpose == purpose && c.outcome != Outcome::NotRun).count();
        Tally { passed: of(Outcome::Passed), failed: of(Outcome::Failed), not_run: of(Outcome::NotRun), unknown: of(Outcome::Unknown), tests: kind(Purpose::Test), builds: kind(Purpose::Build) }
    }

    /// The kinds of checks that ran, each with whether one of the kind
    /// passed on the current inputs.
    pub fn kinds(&self) -> Vec<(Purpose, bool)> {
        [Purpose::Test, Purpose::Build, Purpose::Lint]
            .into_iter()
            .filter(|p| self.checks.iter().any(|c| c.purpose == *p && matches!(c.outcome, Outcome::Passed | Outcome::Failed)))
            .map(|p| (p, self.checks.iter().any(|c| c.purpose == p && c.outcome == Outcome::Passed && c.revision == self.revision)))
            .collect()
    }

    /// The last of each command that did not run, while no later check of
    /// its kind passed.
    pub fn not_run(&self) -> Vec<&Check> {
        let mut out: Vec<&Check> = Vec::new();
        for (index, check) in self.checks.iter().enumerate().filter(|(_, c)| c.outcome == Outcome::NotRun) {
            let later = &self.checks[index + 1..];
            if !later.iter().any(|c| c.purpose == check.purpose && c.outcome == Outcome::Passed || c.outcome == Outcome::NotRun && c.command == check.command) {
                out.push(check);
            }
        }
        out
    }

    /// The required checks of the project that did not pass on the current
    /// inputs.
    pub fn unmet(&self) -> Vec<&ProjectCheck> {
        self.project
            .iter()
            .filter(|p| p.required)
            .filter(|p| {
                let wanted: Vec<Scope> = parts_with(&p.command, &self.project).iter().filter(|w| w.purpose.is_check()).map(|w| scope_of(w, &self.project)).collect();
                !self.checks.iter().any(|c| c.outcome == Outcome::Passed && c.revision == self.revision && c.purpose == p.kind && wanted.iter().any(|w| c.scope.covers(w, p.kind == Purpose::Test)))
            })
            .collect()
    }

    /// True when a check passed on the current inputs.
    pub fn passed_now(&self) -> bool {
        self.checks.iter().any(|c| c.outcome == Outcome::Passed && c.revision == self.revision)
    }

    /// The last check on the current inputs whose outcome is not known,
    /// when no check passed on them.
    pub fn ambiguous(&self) -> Option<&Check> {
        if self.passed_now() {
            return None;
        }
        self.checks.iter().rev().find(|c| c.outcome == Outcome::Unknown && c.revision == self.revision)
    }

    /// The smallest checks that can settle what is open: a wider one
    /// replaces the ones that it covers.
    pub fn retries(&self) -> Vec<&Check> {
        let open = self.open();
        if open.is_empty() {
            return self.ambiguous().into_iter().collect();
        }
        let covered = |c: &Check| open.iter().any(|o| o.rid != c.rid && o.purpose == c.purpose && o.scope != c.scope && o.scope.covers(&c.scope, c.purpose == Purpose::Test));
        open.iter().copied().filter(|c| !covered(c)).collect()
    }

    /// One line for an open failure.
    pub fn describe(&self, check: &Check) -> String {
        let age = if check.outcome == Outcome::NotRun {
            return format!("`{}` ({}, {}): it did not run, {}", check.command, check.purpose.as_str(), check.rid, check.why.as_deref().unwrap_or("its program or its target is missing"));
        } else if check.outcome == Outcome::Unknown {
            "its result is not known"
        } else if check.revision < self.revision {
            "it failed, and no check that covers it ran after the later changes"
        } else {
            "it failed on the current files"
        };
        format!("`{}` ({}, {}): {age}", check.command, check.purpose.as_str(), check.rid)
    }
}

fn relative(dir: &str, root: &str) -> String {
    let dir = dir.trim_end_matches('/');
    let root = root.trim_end_matches('/');
    match dir.strip_prefix(root) {
        Some("") => String::new(),
        Some(rest) if rest.starts_with('/') && !root.is_empty() => rest[1..].to_string(),
        _ if dir == "." => String::new(),
        _ => dir.to_string(),
    }
}

/// The outcome of one check of a command, from the status of its part, the
/// status of the command, or the summary that its runner printed.
fn outcome(parts: &[Part], index: usize, last: usize, order: usize, done: &Finished<'_>) -> Outcome {
    let part = &parts[index];
    if done.cancelled || part.after == After::Background {
        return Outcome::Unknown;
    }
    let known = done.statuses.iter().find(|(o, _)| *o == order).map(|(_, s)| *s);
    let missing = ["command not found", "no such command", "No such file or directory (os error 2)"].iter().any(|m| done.output.contains(m));
    if let Some(status) = known {
        return match status {
            0 => Outcome::Passed,
            126 | 127 => Outcome::NotRun,
            _ if missing && done.output.contains("no such command") => Outcome::NotRun,
            _ => Outcome::Failed,
        };
    }
    // The parts after the check: a filter belongs to its pipeline.
    let end = (index..parts.len()).find(|i| parts[*i].after != After::Pipe).unwrap_or(parts.len() - 1);
    let decides = end + 1 == parts.len() && parts[end].after != After::Background;
    let masked = parts[end].after == After::Or || parts[..index].iter().any(|p| p.after == After::Or);
    let proof = proof(part.purpose, done.output);
    if !done.statuses.is_empty() {
        // The shell gave a status to each check that ran. This one did
        // not run.
        return Outcome::NotRun;
    }
    if !done.failed {
        let chain = parts[end..].iter().take(parts.len() - end - 1).all(|p| matches!(p.after, After::And | After::Pipe));
        if (decides || chain) && !masked {
            return Outcome::Passed;
        }
        return match proof {
            Some(false) => Outcome::Failed,
            _ => Outcome::Unknown,
        };
    }
    if done.output.contains("command not found") || done.output.contains("no such command") {
        return Outcome::NotRun;
    }
    if decides && index == last {
        // A part before it in the same chain can have failed instead.
        let chained = index > 0 && parts[..index].iter().any(|p| p.after == After::And && p.purpose != Purpose::Read);
        return if proof == Some(false) || !chained { Outcome::Failed } else { Outcome::Unknown };
    }
    match proof {
        Some(false) => Outcome::Failed,
        _ => Outcome::Unknown,
    }
}

/// Why a check could not select what it names: a package, a feature, a
/// target, a script or a file. The name must be one of the words of the
/// check, so that the message of another command never counts.
fn unselected(part: &Part, output: &str) -> Option<String> {
    const MARKS: &[&str] = &[
        "did not match any packages",
        "does not contain this feature",
        "does not contain these features",
        "does not have feature",
        "does not have these features",
        "no test target named",
        "no bin target named",
        "no example target named",
        "no bench target named",
        "is not installed",
        "missing script",
        "no rule to make target",
        "file or directory not found",
        "could not find specification for target",
        "no such file or directory",
        "invalid character",
        "unexpected argument",
    ];
    let named = |line: &str| {
        let names: Vec<&str> = line.split(['`', '"', '\'', ' ', ',']).map(|n| n.trim_matches(['.', ':'])).filter(|n| n.len() > 1).collect();
        part.words.iter().skip(1).filter(|w| !matches!(w.as_str(), "test" | "build" | "check" | "run" | "lint")).any(|w| names.iter().any(|n| w.trim_start_matches('+') == *n || w.split([',', '=', '/']).any(|piece| piece.len() > 1 && piece == *n)))
            || names.windows(2).any(|w| w[0] == "target" && part.words.iter().skip(1).any(|p| p == w[1]))
    };
    output.lines().map(str::trim).find_map(|line| {
        let lower = line.to_lowercase();
        let says = MARKS.iter().any(|m| lower.contains(m));
        let error = ["error", "npm err", "make:", "make[", "bash:", "sh:"].iter().any(|s| lower.starts_with(s));
        (says && error && !lower.contains("needed by") && named(line)).then(|| line.chars().take(160).collect())
    })
}

/// What the summary of a runner proves. Only a failure is proof: a filter
/// can hide a failure after a success.
fn proof(purpose: Purpose, output: &str) -> Option<bool> {
    let line = |start: &str| output.lines().any(|l| l.trim_start().starts_with(start));
    let compile = line("error[E") || line("error: could not compile");
    match purpose {
        Purpose::Test if compile || line("test result: FAILED") || line("error: test failed") => Some(false),
        Purpose::Build | Purpose::Lint if compile => Some(false),
        _ => None,
    }
}

/// True when a runner says that tests ran and failed. A failed build never
/// says it.
// piton: ImplementationLifecycle.independence
fn tests_failed(output: &str) -> bool {
    if proof(Purpose::Build, output).is_some() {
        return false;
    }
    let words: Vec<&str> = output.split(|c: char| c.is_whitespace() || matches!(c, ',' | ';' | '=' | '(' | ')')).filter(|w| !w.is_empty()).collect();
    let counted = words.windows(2).any(|w| w[0].parse::<usize>().is_ok_and(|n| n > 0) && matches!(w[1], "failed" | "failing" | "failures"));
    counted || output.lines().any(|l| l.trim_start().starts_with("test result: FAILED") || l.starts_with("--- FAIL"))
}

/// The mark of a line that carries the status of one check.
pub const STATUS_MARK: &str = "__PITON_CHECK";

/// The command with a status report after each of its checks, for bash.
/// `None` when the command has no check, or has a form that the harness
/// does not rewrite: control flow, a heredoc in the check, or a check in the
/// background.
// piton: ExecutionReliability.checks
pub fn instrumented(command: &str, project: &[ProjectCheck]) -> Option<String> {
    let all = parts_with(command, project);
    let controlled = {
        let mut found = false;
        for word in command.split(|c: char| c.is_whitespace() || c == ';') {
            found |= CONTROL.contains(&word) || word.starts_with('(') || word.ends_with(')') && !word.contains('(');
        }
        found
    };
    let checks: Vec<usize> = (0..all.len()).filter(|i| all[*i].purpose.is_check()).collect();
    if checks.is_empty() || controlled || (all.len() == 1 && all[0].after == After::End) {
        return None;
    }
    let mut spans: Vec<(usize, usize, usize, usize)> = Vec::new();
    for (order, index) in checks.iter().enumerate() {
        let mut from = *index;
        while from > 0 && all[from - 1].after == After::Pipe {
            from -= 1;
        }
        let to = (*index..all.len()).find(|i| all[*i].after != After::Pipe)?;
        if all[from..=to].iter().any(|p| p.heredoc) || all[to].after == After::Background {
            return None;
        }
        spans.push((all[from].start, all[to].end, order, index - from));
    }
    let mut script = command.to_string();
    for (start, end, order, place) in spans.iter().rev() {
        let inner = script[*start..*end].trim_end().to_string();
        if inner.is_empty() || !script.is_char_boundary(*end) {
            return None;
        }
        script.replace_range(*start..*end, &format!("{{ {inner}\n__piton_check {order} {place} \"${{PIPESTATUS[@]}}\"; }}"));
    }
    Some(format!("__piton_check() {{ local o=$1 p=$2; shift 2; local s=(\"$@\"); printf '\\n{STATUS_MARK} %s %s %s\\n' \"$o\" \"${{s[$p]}}\" \"${{s[-1]}}\" >&2; return \"${{s[-1]}}\"; }}\n{script}"))
}

/// Removes the status lines from the output. Returns the status of each
/// check and the status of its pipeline.
pub fn take_statuses(output: &mut String) -> Vec<(usize, i32, i32)> {
    if !output.contains(STATUS_MARK) {
        return Vec::new();
    }
    let mut found = Vec::new();
    let kept: Vec<&str> = output
        .lines()
        .filter(|line| match line.trim_start().strip_prefix(STATUS_MARK) {
            Some(rest) => {
                let numbers: Vec<i32> = rest.split_whitespace().filter_map(|w| w.parse().ok()).collect();
                if let [order, own, whole] = numbers[..] {
                    found.push((order as usize, own, whole));
                }
                false
            }
            None => true,
        })
        .collect();
    *output = kept.join("\n");
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn purposes(command: &str) -> Vec<Purpose> {
        parts(command).iter().map(|p| p.purpose).collect()
    }

    // piton: ExecutionReliability.checks
    #[test]
    fn a_command_is_read_by_its_parts() {
        for command in [
            "grep -rn 'request_focus' ~/.cargo/registry/src/*/egui-0.31.1/src/ | grep -v test | head -30",
            "python3 - <<'EOF'\n# check distinct colors\nprint('cargo test')\nEOF",
            "ls build; echo \"cargo build\"",
            "git commit -m 'fix the test'",
            "cargo run # check it",
            "./target/debug/phase",
            "test -f Cargo.toml && cat Cargo.toml",
        ] {
            assert!(!is_check(command), "{command}");
        }
        for command in ["cargo test -p x", "cd app && cargo build 2>&1 | tail -5", "npm run test:unit", "python3 -m pytest -k parser", "sh build.sh build", "timeout 60 cargo +nightly test", "sh -c 'cargo test -q'", "FOO=1 ./gradlew test"] {
            assert!(is_check(command), "{command}: {:?}", purposes(command));
        }
        assert_eq!(purposes("sed -i 's/a/b/' src/a.rs && cargo test svg 2>&1 | grep -E '^test |assert' | head -3"), [Purpose::Write, Purpose::Test, Purpose::Read, Purpose::Read]);
        assert!(is_build("cargo build 2>&1 | tail -3") && !is_build("cargo build && cargo test"));
        assert!(parts("cargo test > log.txt")[0].redirects && !parts("cargo test 2>&1 >/dev/null")[0].redirects);
    }

    fn scope(command: &str) -> Scope {
        Scope::of(&checks_of(command)[0])
    }

    #[test]
    fn a_success_covers_an_equal_or_narrower_scope() {
        let covers = |a: &str, b: &str| scope(a).covers(&scope(b), checks_of(a)[0].purpose == Purpose::Test);
        assert!(covers("cargo test", "cargo test svg -- --nocapture"));
        assert!(covers("cargo test svg", "cargo test svg_and_png"));
        assert!(!covers("cargo test svg_and_png", "cargo test"));
        assert!(!covers("cargo test history", "cargo test svg"));
        assert!(covers("cargo build", "cargo check --message-format short") && !covers("cargo check", "cargo build"));
        assert!(!covers("cargo test --release", "cargo test"));
        assert!(!covers("cargo test -p a", "cargo test -p b") && covers("cargo test --workspace", "cargo test -p b"));
        assert!(!covers("cargo test", "cargo test --workspace"));
        assert!(!covers("cargo test --lib", "cargo test") && covers("cargo test", "cargo test --lib"));
        assert!(covers("cd a && cargo test", "cd a && cargo test x") && !covers("cd b && cargo test", "cd a && cargo test x"));
        assert!(covers("pytest", "pytest -k one") && !covers("pytest tests/b.py", "pytest tests/a.py"));
    }

    #[test]
    fn the_shell_reports_each_check() {
        let text = instrumented("cargo test 2>&1 | head -3; cargo build 2>&1 | tail -1", &[]).unwrap();
        assert!(text.contains("{ cargo test 2>&1 | head -3\n__piton_check 0 0") && text.contains("__piton_check 1 0"), "{text}");
        assert!(instrumented("cargo test", &[]).is_none() && instrumented("ls | head", &[]).is_none());
        assert!(instrumented("for p in a b; do cargo test -p $p; done; ls", &[]).is_none());
        let mut output = String::from("ok\n__PITON_CHECK 0 101 0\nmore\n__PITON_CHECK 1 0 0");
        assert_eq!(take_statuses(&mut output), [(0, 101, 0), (1, 0, 0)]);
        assert_eq!(output, "ok\nmore");
    }

    fn ran(settlement: &mut Settlement, command: &str, output: &str, failed: bool, wrote: bool) -> Outcome {
        let step = settlement.checks.len();
        settlement.record(&Finished { command, root: "/p", failed, cancelled: false, output, statuses: &[], wrote, rid: "r1", step })[0].outcome
    }

    // piton: ExecutionReliability.checks
    #[test]
    fn a_check_that_selects_nothing_did_not_run() {
        for (command, output) in [
            ("cargo test -p nope", "error: package ID specification `nope` did not match any packages"),
            ("cargo build --features gui", "error: the package 'app' does not contain this feature: gui"),
            ("cargo test --test shapes", "error: no test target named `shapes` in default-run packages"),
            ("npm run test:unit", "npm error Missing script: \"test:unit\"\nnpm error"),
            ("make test", "make: *** No rule to make target 'test'.  Stop."),
            ("pytest tests/gone.py", "ERROR: file or directory not found: tests/gone.py"),
        ] {
            let mut s = Settlement::default();
            assert_eq!(ran(&mut s, command, output, true, false), Outcome::NotRun, "{command}");
            assert!(s.open().is_empty() && s.not_run().len() == 1 && !s.passed_now(), "{command}");
            assert_eq!(s.tally().failed, 0);
        }
        // The same words in a real failure, or about something else, fail.
        for (command, output) in [
            ("cargo test", "thread panicked: error: package ID specification `nope` did not match any packages\ntest result: FAILED. 0 passed; 1 failed"),
            ("make test", "make: *** No rule to make target 'a.o', needed by 'test'.  Stop."),
            ("cargo test parser", "error: test failed, to rerun pass `--lib`\nNo such file or directory"),
        ] {
            assert_eq!(ran(&mut Settlement::default(), command, output, true, false), Outcome::Failed, "{command}");
        }
    }

    #[test]
    fn the_project_names_its_own_checks() {
        let script = ProjectCheck { command: "bash scripts/test.sh".into(), kind: Purpose::Test, required: true };
        let mut s = Settlement { project: vec![script], ..Default::default() };
        assert_eq!(s.unmet().len(), 1);
        assert_eq!(ran(&mut s, "./scripts/test.sh", "", true, false), Outcome::Failed);
        assert_eq!((s.open().len(), s.unmet().len()), (1, 1));
        assert_eq!(ran(&mut s, "cargo build", "", false, false), Outcome::Passed);
        assert_eq!((s.open().len(), s.unmet().len()), (1, 1), "another check settles nothing");
        assert_eq!(ran(&mut s, "./scripts/test.sh", "", false, false), Outcome::Passed);
        assert!(s.open().is_empty() && s.unmet().is_empty());
        assert!(parts("bash scripts/test.sh")[0].purpose == Purpose::Other, "without the name of the project it is no check");
    }

    #[test]
    fn a_build_never_renews_an_earlier_test() {
        let mut s = Settlement::default();
        ran(&mut s, "cargo test", "", false, false);
        s.revision += 1;
        ran(&mut s, "cargo build", "", false, false);
        assert_eq!(s.kinds(), [(Purpose::Test, false), (Purpose::Build, true)]);
        assert_eq!((s.tally().tests, s.tally().builds, s.tally().passed), (1, 1, 2));
    }
}
