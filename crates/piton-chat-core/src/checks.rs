//! The parts of a command and the status of its checks.
//!
//! piton: ExecutionReliability.checks
//!
//! A command is read by its parts. Quoted text, heredocs and comments are
//! data, so a search for `test` is not a test.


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
    /// Not used: old files that set it still load.
    #[serde(default, skip_serializing)]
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

/// True when a part of the command checks the work.
pub fn is_check(command: &str) -> bool {
    parts(command).iter().any(|p| p.purpose.is_check())
}

/// [`is_check`] with the checks that the project names.
pub fn is_check_in(command: &str, project: &[ProjectCheck]) -> bool {
    parts_with(command, project).iter().any(|p| p.purpose.is_check())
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
        assert!(parts("cargo test > log.txt")[0].redirects && !parts("cargo test 2>&1 >/dev/null")[0].redirects);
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

    /// The words of a command name a check, not the files that it reads.
    #[test]
    fn a_command_is_a_check_by_what_it_runs() {
        for command in ["cargo test", "npm run build:web", "cd app && cargo check"] {
            assert!(is_check(command), "{command}");
        }
        for command in ["cat test.txt", "ls build/out"] {
            assert!(!is_check(command), "{command}");
        }
    }

    // piton: ExecutionReliability.checks
    #[test]
    fn the_project_names_its_own_checks() {
        let script = ProjectCheck { command: "bash scripts/test.sh".into(), kind: Purpose::Test, required: false };
        assert!(is_check_in("./scripts/test.sh --fast", std::slice::from_ref(&script)));
        assert!(!is_check("bash scripts/test.sh"), "without the name of the project it is no check");
    }
}
