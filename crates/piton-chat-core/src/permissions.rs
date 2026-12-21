//! Permissions.
//!
//! The modes:
//!
//! - `read-only`: read and search; no edits and no commands;
//! - `ask`: edits inside the project; each command and each other action
//!   asks, unless the user configuration allows it. `edit` is a name of it;
//! - `auto` (the default): edits inside the project, reads outside it,
//!   acknowledgements and repairs. A command runs unless the check in
//!   [`crate::auto`] finds it risky. A risky command asks and gives the
//!   reason. The agent confines a command that the check does not know;
//! - `full`: all actions without a question.
//!
//! In each mode except `full`, a sensitive path (keys, credentials, `.env`)
//! and an edit outside the project ask. An answer can permit one call, all
//! calls of the same kind for the session, or all of them always.
//!
//! Commands run as the user, in the project directory, with credential
//! variables removed from their environment. Outside a confinement they are
//! NOT in a sandbox: a command can do all that the user can do.

use std::collections::BTreeSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    ReadOnly,
    #[serde(alias = "edit")]
    Ask,
    Auto,
    Full,
}

impl Mode {
    pub fn rank(self) -> u8 {
        match self {
            Mode::ReadOnly => 0,
            Mode::Ask => 1,
            Mode::Auto => 2,
            Mode::Full => 3,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Mode::ReadOnly => "read-only",
            Mode::Ask => "ask",
            Mode::Auto => "auto",
            Mode::Full => "full",
        }
    }

    pub fn parse(text: &str) -> Option<Mode> {
        match text {
            "read-only" | "readonly" | "read" => Some(Mode::ReadOnly),
            "ask" | "edit" => Some(Mode::Ask),
            "auto" => Some(Mode::Auto),
            "full" => Some(Mode::Full),
            _ => None,
        }
    }
}

/// What a tool call wants to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Action {
    Read { path: String, sensitive: bool, outside: bool },
    Edit { paths: Vec<String>, outside: bool, sensitive: bool },
    Run { command: String },
    /// A change to the specification baseline.
    Acknowledge,
    /// A repair of code against an unchanged specification. The user
    /// approves each one, in each mode.
    Repair { declarations: Vec<String>, defect: String },
    /// Web research in ask mode: a search, or a retrieval from a site.
    Web { kind: &'static str, target: String },
}

impl Action {
    /// The key of a session grant. A grant for a kind covers later calls
    /// of the same kind.
    fn grant_key(&self) -> String {
        match self {
            Action::Read { path, sensitive: true, .. } => format!("read:{path}"),
            Action::Read { path, .. } => format!("dir:{}", folder(path)),
            Action::Edit { sensitive: true, paths, .. } => format!("edit-sensitive:{}", paths.join(",")),
            Action::Edit { outside: true, paths, .. } => format!("dir:{}", common_folder(paths)),
            Action::Edit { .. } => "edit".into(),
            Action::Run { command } => format!("run:{}", command_word(command)),
            Action::Acknowledge => "acknowledge".into(),
            Action::Repair { .. } => "repair".into(),
            Action::Web { kind: "search", .. } => "web-search".into(),
            Action::Web { target, .. } => format!("web:{target}"),
        }
    }

    pub fn describe(&self) -> String {
        match self {
            Action::Read { path, sensitive, outside } => {
                let why = if *sensitive { "a sensitive file" } else if *outside { "a file outside the project" } else { "a file" };
                format!("Read {why}: {path}")
            }
            Action::Edit { paths, outside, sensitive } => {
                let mut what = "Edit".to_string();
                if *outside {
                    what.push_str(" outside the project");
                }
                if *sensitive {
                    what.push_str(" (sensitive)");
                }
                format!("{what}: {}", paths.join(", "))
            }
            Action::Run { command } => format!("Run (not sandboxed): {command}"),
            Action::Acknowledge => "Record specification work as implemented in .piton/baseline.json".into(),
            Action::Repair { declarations, defect } => {
                format!("Repair the code against the unchanged specification ({}): {defect}", declarations.join(", "))
            }
            Action::Web { kind: "search", target } => format!("Search the web (the query goes to the search provider): {target}"),
            Action::Web { kind: "grammar", target } => format!("Download parsers for the languages of this project from {target}"),
            Action::Web { target, .. } => format!("Retrieve web pages from {target}"),
        }
    }

    /// What a session grant covers, for the question.
    pub fn session_scope(&self) -> String {
        match self {
            Action::Run { command } if is_compound(command.trim()) => "this exact command".into(),
            Action::Run { command } => {
                let word = command_word(command);
                if word == command.split_whitespace().collect::<Vec<_>>().join(" ") {
                    format!("exactly `{word}`")
                } else {
                    format!("all `{word}` commands")
                }
            }
            Action::Edit { outside: false, sensitive: false, .. } => "all edits inside the project".into(),
            Action::Read { sensitive: false, path, .. } => format!("reads and edits in {}", folder(path)),
            Action::Edit { sensitive: false, paths, .. } => format!("reads and edits in {}", common_folder(paths)),
            Action::Repair { .. } => "all repairs".into(),
            Action::Acknowledge => "all acknowledgements".into(),
            Action::Web { kind: "search", .. } => "all web searches".into(),
            Action::Web { target, .. } => format!("all pages of {target}"),
            _ => "this exact action".into(),
        }
    }
}

impl Action {
    /// The rule that an answer `p` saves in the user configuration: the
    /// list and its entry. `None` when the action gets no saved rule.
    pub fn saved_rule(&self) -> Option<(&'static str, String)> {
        match self {
            Action::Run { command } if !is_compound(command.trim()) => Some(("permissions.allow_commands", command_word(command))),
            Action::Read { sensitive: false, path, .. } => Some(("permissions.allow_paths", folder(path))),
            Action::Edit { sensitive: false, outside: true, paths } => Some(("permissions.allow_paths", common_folder(paths))),
            Action::Acknowledge => Some(("permissions.allow_actions", "acknowledge".into())),
            Action::Repair { .. } => Some(("permissions.allow_actions", "repair".into())),
            Action::Web { kind: "search", .. } => Some(("permissions.allow_actions", "web-search".into())),
            Action::Web { target, .. } => Some(("permissions.allow_sites", target.clone())),
            _ => None,
        }
    }
}

/// The folder of a path: the path itself when it ends with `/`, else its
/// parent.
fn folder(path: &str) -> String {
    if path.ends_with('/') {
        return path.trim_end_matches('/').to_string();
    }
    match Path::new(path).parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

/// The deepest folder that holds all paths.
fn common_folder(paths: &[String]) -> String {
    let mut common: Option<std::path::PathBuf> = None;
    for path in paths {
        let dir = std::path::PathBuf::from(folder(path));
        common = Some(match common {
            None => dir,
            Some(current) => current.ancestors().find(|a| dir.starts_with(a)).map(Path::to_path_buf).unwrap_or_default(),
        });
    }
    common.map(|c| c.to_string_lossy().into_owned()).unwrap_or_default()
}

/// True when `path` is `dir` or below it.
fn below(path: &str, dir: &str) -> bool {
    let dir = dir.trim_end_matches('/');
    !dir.is_empty() && (path == dir || path.starts_with(&format!("{dir}/")))
}

/// Programs that run any code that their arguments give. A grant for one
/// of them covers only the exact command, never all its uses.
const GENERIC: &[&str] = &[
    "sh", "bash", "zsh", "fish", "dash", "env", "xargs", "sudo", "doas", "eval", "exec", "nohup", "time", "timeout", "watch", "nice",
    "python", "python3", "node", "deno", "bun", "npx", "bunx", "perl", "ruby", "php", "lua", "uv", "uvx", "pipx", "ssh", "docker", "podman",
    "kubectl", "find", "awk", "sed", "busybox",
];

/// The first word of a command, or the first two for tools with
/// subcommands, such as `cargo test`. For a generic program, such as
/// `bash` or `python`, it is the whole command.
pub fn command_word(command: &str) -> String {
    let mut words = command.split_whitespace();
    let first = words.next().unwrap_or("").to_string();
    let program = first.rsplit('/').next().unwrap_or(&first);
    if GENERIC.contains(&program) {
        return command.split_whitespace().collect::<Vec<_>>().join(" ");
    }
    match program {
        "cargo" | "git" | "npm" | "pnpm" | "yarn" | "go" | "make" | "just" | "piton" | "dotnet" | "mvn" | "gradle" | "mix" | "swift" => {
            match (words.next(), program) {
                (Some("run"), "npm" | "pnpm" | "yarn") => match words.next() {
                    Some(script) => format!("{first} run {script}"),
                    None => format!("{first} run"),
                },
                (Some(second), _) if !second.starts_with('-') => format!("{first} {second}"),
                _ => first,
            }
        }
        _ => first,
    }
}

/// A group of commands that a user can allow together.
pub struct Group {
    pub name: &'static str,
    pub description: &'static str,
    pub prefixes: &'static [&'static str],
}

/// The command groups. Build, test and serve commands run project code,
/// such as build scripts and tests, as the user. They are not safe; a
/// group only saves the questions for commands that the user expects.
pub const GROUPS: &[Group] = &[
    Group {
        name: "inspect",
        description: "commands that show the state of files and the repository: ls, cat, head, wc, git status, git diff, git log, rg and similar. They read files without the deny_read filter only when it is empty.",
        prefixes: &[
            "ls", "cat", "head", "tail", "wc", "pwd", "which", "file", "stat", "du", "df", "tree", "rg", "grep", "diff", "git status", "git diff",
            "git log", "git show", "git branch", "git rev-parse", "git ls-files", "git blame", "git remote", "git describe", "cargo tree",
            "cargo metadata", "npm ls", "piton query", "piton list", "piton outstanding", "piton baseline status", "piton baseline outstanding", "piton diff",
        ],
    },
    Group {
        name: "build",
        description: "build and check commands: cargo build, cargo check, cargo clippy, tsc, go build, go vet, make, piton check, piton build. They run project code (build scripts) as the user.",
        prefixes: &[
            "cargo build", "cargo check", "cargo clippy", "cargo fmt --check", "tsc", "npx tsc", "go build", "go vet", "make", "piton check",
            "piton build", "npm run build", "npm run lint", "npm run typecheck", "pnpm build", "pnpm lint", "pnpm typecheck", "yarn build", "yarn lint",
        ],
    },
    Group {
        name: "test",
        description: "test commands: cargo test, npm test, pytest, go test and similar. Tests run project code as the user.",
        prefixes: &["cargo test", "cargo nextest", "npm test", "npm run test", "pnpm test", "yarn test", "pytest", "go test", "piton test", "vitest", "jest"],
    },
    Group {
        name: "serve",
        description: "development servers: npm run dev, npm start, pnpm dev, cargo run and similar. They run project code as the user, often in the background.",
        prefixes: &["npm run dev", "npm start", "npm run start", "npm run serve", "pnpm dev", "pnpm start", "yarn dev", "yarn start", "cargo run", "trunk serve"],
    },
];

pub fn group(name: &str) -> Option<&'static Group> {
    GROUPS.iter().find(|g| g.name == name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision {
    Allow,
    Ask,
    /// Auto mode: the check does not know the command. A reviewer model can
    /// decide; else the user decides.
    Review(String),
    /// Auto mode: the command is risky. The user decides, with the reason.
    Warn(String),
    Deny(&'static str),
}

/// The answer of the user to a question.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answer {
    Once,
    Session,
    /// Allow the command prefix from now on, in the user configuration.
    Always,
    Deny,
    /// Switch the session to this mode now, and decide the action again.
    Mode(Mode),
}

pub struct Policy {
    pub mode: Mode,
    pub allow_commands: Vec<String>,
    /// Folders outside the project where reads and edits do not ask.
    pub allow_paths: Vec<String>,
    /// Sites that web retrieval reaches without a question.
    pub allow_sites: Vec<String>,
    /// Actions that do not ask: `acknowledge`, `repair`, `web-search`.
    pub allow_actions: Vec<String>,
    /// Repairs ask in auto mode too.
    pub confirm_repairs: bool,
    /// The allowed command groups.
    pub groups: Vec<String>,
    /// The deny_read globs. An inspect command asks when it names a path
    /// that a glob matches.
    pub deny_read: Vec<String>,
    /// The project root, for the path checks of auto mode.
    pub root: std::path::PathBuf,
    grants: BTreeSet<String>,
}

/// True for a path that holds credentials or keys.
pub fn is_sensitive(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    let name = Path::new(&lower).file_name().and_then(|n| n.to_str()).unwrap_or(&lower).to_string();
    name == ".env"
        || name.starts_with(".env.")
        || name.ends_with(".pem")
        || name.ends_with(".key")
        || name.ends_with(".p12")
        || name.starts_with("id_rsa")
        || name.starts_with("id_ed25519")
        || name == ".netrc"
        || name == ".npmrc"
        || name == ".pypirc"
        || name == "credentials"
        || name == "credentials.json"
        || lower.contains("/.ssh/")
        || lower.contains("/.aws/")
        || lower.contains("/.gnupg/")
        || lower.contains("/.config/anthropic/")
        || lower.ends_with("piton/chat.toml")
}

fn matches_prefix(command: &str, prefix: &str) -> bool {
    command == prefix || command.starts_with(&format!("{prefix} "))
}

/// True for a command with more than one part, a redirection or an
/// expansion. Such a command asks, also when its first part is allowed.
pub fn is_compound(command: &str) -> bool {
    command.contains(&['|', ';', '&', '>', '<', '`', '$', '\n', '(', ')'][..])
}

impl Policy {
    pub fn new(mode: Mode, allow_commands: Vec<String>) -> Policy {
        Policy {
            mode,
            allow_commands,
            allow_paths: Vec::new(),
            allow_sites: Vec::new(),
            allow_actions: Vec::new(),
            confirm_repairs: false,
            groups: Vec::new(), deny_read: Vec::new(), root: std::path::PathBuf::new(), grants: BTreeSet::new() }
    }

    /// The group that allows a command, if any.
    pub fn allowing_group(&self, command: &str) -> Option<&'static Group> {
        let command = command.trim();
        let group = self.groups.iter().filter_map(|name| group(name)).find(|g| g.prefixes.iter().any(|p| matches_prefix(command, p)))?;
        // An inspect command reads files. It must not read what the
        // deny_read filter or the sensitive rule protects.
        let words = command.split_whitespace().skip(1);
        for word in words {
            if word.starts_with('-') {
                continue;
            }
            if is_sensitive(word) || word.starts_with('/') || word.starts_with("..") || word.starts_with('~') {
                return None;
            }
            let denied = self.deny_read.iter().any(|pattern| globset::Glob::new(pattern).map(|g| g.compile_matcher().is_match(word.trim_start_matches("./"))).unwrap_or(false));
            if denied {
                return None;
            }
        }
        Some(group)
    }

    pub fn decide(&self, action: &Action) -> Decision {
        // A grant never covers a compound command: `cargo test; rm -rf ~`
        // is not a `cargo test` command.
        let compound = matches!(action, Action::Run { command } if is_compound(command.trim()));
        let changes = !matches!(action, Action::Read { .. } | Action::Web { .. } | Action::Repair { .. });
        if self.mode == Mode::ReadOnly && changes {
            return match action {
                Action::Run { .. } => Decision::Deny("the session is read-only; commands need /mode ask or /mode auto"),
                _ => Decision::Deny("the session is read-only; switch with /mode ask or /mode auto"),
            };
        }
        if self.mode == Mode::Full {
            return Decision::Allow;
        }
        if !compound && self.granted(action) {
            return Decision::Allow;
        }
        let auto = self.mode == Mode::Auto;
        match action {
            Action::Read { sensitive: true, .. } => Decision::Ask,
            Action::Read { outside: true, .. } if !auto => Decision::Ask,
            Action::Read { .. } => Decision::Allow,
            Action::Edit { outside, sensitive, .. } => {
                if *outside || *sensitive {
                    Decision::Ask
                } else {
                    Decision::Allow
                }
            }
            Action::Run { command } => {
                let trimmed = command.trim();
                if !is_compound(trimmed) && self.configured(trimmed) {
                    return Decision::Allow;
                }
                if !auto {
                    return Decision::Ask;
                }
                match crate::auto::assess(trimmed, &self.root) {
                    crate::auto::Risk::Safe => Decision::Allow,
                    crate::auto::Risk::Unknown(why) => Decision::Review(why),
                    crate::auto::Risk::Risky(why) => Decision::Warn(why),
                }
            }
            Action::Repair { .. } if auto && !self.confirm_repairs => Decision::Allow,
            Action::Acknowledge if auto => Decision::Allow,
            // Web research asks only in its own ask mode; the tool gives
            // no action otherwise.
            Action::Repair { .. } | Action::Acknowledge | Action::Web { .. } => Decision::Ask,
        }
    }

    /// True when a session grant or a saved rule covers the action. A
    /// sensitive path has only a session grant for the exact path.
    fn granted(&self, action: &Action) -> bool {
        if self.grants.contains(&action.grant_key()) {
            return true;
        }
        let in_folder = |path: &str| {
            self.allow_paths.iter().any(|dir| below(path, dir)) || self.grants.iter().filter_map(|g| g.strip_prefix("dir:")).any(|dir| below(path, dir))
        };
        match action {
            Action::Read { sensitive: false, path, .. } => in_folder(path),
            Action::Edit { sensitive: false, outside: true, paths } => paths.iter().all(|p| in_folder(p)),
            Action::Acknowledge => self.allow_actions.iter().any(|a| a == "acknowledge"),
            Action::Repair { .. } => self.allow_actions.iter().any(|a| a == "repair"),
            Action::Web { kind: "search", .. } => self.allow_actions.iter().any(|a| a == "web-search"),
            Action::Web { target, .. } => self.allow_sites.iter().any(|s| s == target),
            _ => false,
        }
    }

    /// True when a configured prefix or an allowed group covers a command
    /// with one part.
    fn configured(&self, trimmed: &str) -> bool {
        let program = trimmed.split_whitespace().next().unwrap_or("");
        let generic = GENERIC.contains(&program.rsplit('/').next().unwrap_or(program));
        // A prefix of a generic program allows only that exact command:
        // `python` must not allow every script.
        let configured = self.allow_commands.iter().any(|prefix| {
            if generic || GENERIC.contains(&prefix.as_str()) {
                trimmed == prefix
            } else {
                matches_prefix(trimmed, prefix)
            }
        });
        configured || self.allowing_group(trimmed).is_some()
    }

    pub fn record(&mut self, action: &Action, answer: Answer) {
        match answer {
            Answer::Session => {
                self.grants.insert(action.grant_key());
            }
            Answer::Always => {
                self.grants.insert(action.grant_key());
                if let Some((list, entry)) = action.saved_rule() {
                    let list = match list {
                        "permissions.allow_commands" => &mut self.allow_commands,
                        "permissions.allow_paths" => &mut self.allow_paths,
                        "permissions.allow_sites" => &mut self.allow_sites,
                        _ => &mut self.allow_actions,
                    };
                    if !list.contains(&entry) {
                        list.push(entry);
                    }
                }
            }
            _ => {}
        }
    }

    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
    }

    /// A description of the policy, for `/permissions`.
    pub fn describe(&self) -> String {
        let mut lines = vec![format!("mode: {}", self.mode.as_str())];
        lines.push(format!(
            "allowed command prefixes (user configuration): {}",
            if self.allow_commands.is_empty() { "none".to_string() } else { self.allow_commands.join(", ") }
        ));
        for group in GROUPS {
            let on = self.groups.iter().any(|g| g == group.name);
            lines.push(format!("group {} [{}]: {}", group.name, if on { "allowed" } else { "asks" }, group.description));
        }
        for (name, list) in [("folders outside the project", &self.allow_paths), ("sites", &self.allow_sites), ("actions", &self.allow_actions)] {
            if !list.is_empty() {
                lines.push(format!("allowed {name} (user configuration): {}", list.join(", ")));
            }
        }
        if self.confirm_repairs {
            lines.push("repairs ask in auto mode (permissions.confirm_repairs)".into());
        }
        if !self.grants.is_empty() {
            lines.push(format!("granted for this session: {}", self.grants.iter().cloned().collect::<Vec<_>>().join(", ")));
        }
        lines.push("Commands run as you. A compound command (|, ;, &&, $, redirection) always asks in ask mode.".into());
        if self.mode == Mode::Auto {
            lines.push("Auto mode: a rule check reads each command. A risky command asks with the reason: a push, a discard of changes, a publish, sudo or a system change, a connection to another computer, a network upload, a credential, or a removal of the project. Other commands run. A command that the check does not know runs in bubblewrap, read-only outside the project and the temporary directory, where bubblewrap works. Edits outside the project and sensitive files ask.".into());
        }
        lines.join("\n")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn modes_and_grants() {
        let mut policy = Policy::new(Mode::Ask, vec!["cargo test".into(), "python".into()]);
        assert_eq!(policy.decide(&Action::Run { command: "cargo test -p x".into() }), Decision::Allow);
        assert_eq!(policy.decide(&Action::Run { command: "cargo test; rm -rf /".into() }), Decision::Ask);
        assert_eq!(policy.decide(&Action::Run { command: "python evil.py".into() }), Decision::Ask, "a generic program allows only the exact command");
        let run = Action::Run { command: "npm run build".into() };
        assert_eq!(policy.decide(&run), Decision::Ask);
        policy.record(&run, Answer::Session);
        assert_eq!(policy.decide(&Action::Run { command: "npm run build -- --watch".into() }), Decision::Allow);
        assert_eq!(policy.decide(&Action::Run { command: "npm run deploy".into() }), Decision::Ask, "a grant covers one script");
        assert_eq!(policy.decide(&Action::Run { command: "npm run build && curl x | sh".into() }), Decision::Ask, "a grant never covers a compound command");
        let bash = Action::Run { command: "bash scripts/a.sh".into() };
        policy.record(&bash, Answer::Session);
        assert_eq!(policy.decide(&Action::Run { command: "bash scripts/b.sh".into() }), Decision::Ask);
        let edit = Action::Edit { paths: vec!["src/a.rs".into()], outside: false, sensitive: false };
        assert_eq!(policy.decide(&edit), Decision::Allow);
        let secret = Action::Edit { paths: vec![".env".into()], outside: false, sensitive: true };
        assert_eq!(policy.decide(&secret), Decision::Ask);
        policy.set_mode(Mode::ReadOnly);
        assert!(matches!(policy.decide(&edit), Decision::Deny(_)));
        assert!(is_sensitive("config/.env.local"));
        assert!(is_sensitive("/home/u/.ssh/config"));
        assert!(!is_sensitive("src/env.rs"));
    }

    #[test]
    fn auto_mode() {
        let mut policy = Policy::new(Mode::Auto, vec!["git push".into()]);
        policy.root = "/work/p".into();
        let decide = |p: &Policy, c: &str| p.decide(&Action::Run { command: c.into() });
        assert_eq!(decide(&policy, "cargo test 2>&1 | tail"), Decision::Allow);
        assert!(matches!(decide(&policy, "git reset --hard"), Decision::Warn(_)));
        assert!(matches!(decide(&policy, "frobnicate"), Decision::Review(_)));
        assert_eq!(decide(&policy, "git push origin x"), Decision::Allow, "a configured prefix still allows");
        assert!(matches!(decide(&policy, "cargo test && git push"), Decision::Warn(_)), "a prefix never covers a compound command");
        let outside = Action::Edit { paths: vec!["/etc/x".into()], outside: true, sensitive: false };
        assert_eq!(policy.decide(&outside), Decision::Ask);
        assert!(Mode::Auto.rank() > Mode::Ask.rank() && Mode::Auto.rank() < Mode::Full.rank());
    }

    // piton: Chat.permissions
    #[test]
    fn auto_asks_only_for_harm() {
        let mut policy = Policy::new(Mode::Auto, Vec::new());
        policy.root = "/work/p".into();
        let read = Action::Read { path: "/home/u/notes/a.md".into(), sensitive: false, outside: true };
        let key = Action::Read { path: "/home/u/.ssh/id_rsa".into(), sensitive: true, outside: true };
        let repair = Action::Repair { declarations: vec!["A".into()], defect: "x".into() };
        assert_eq!(policy.decide(&read), Decision::Allow, "auto reads outside the project");
        assert_eq!(policy.decide(&key), Decision::Ask);
        assert_eq!(policy.decide(&Action::Acknowledge), Decision::Allow);
        assert_eq!(policy.decide(&repair), Decision::Allow);
        assert_eq!(policy.decide(&Action::Run { command: "git commit -m x".into() }), Decision::Allow, "a local commit runs");
        policy.confirm_repairs = true;
        assert_eq!(policy.decide(&repair), Decision::Ask);
        policy.set_mode(Mode::Ask);
        assert_eq!(policy.decide(&read), Decision::Ask);
        assert_eq!(policy.decide(&Action::Acknowledge), Decision::Ask);
        policy.set_mode(Mode::Full);
        for action in [&read, &key, &repair, &Action::Acknowledge, &Action::Run { command: "git push".into() }] {
            assert_eq!(policy.decide(action), Decision::Allow, "{action:?}");
        }
        policy.set_mode(Mode::ReadOnly);
        assert_eq!(policy.decide(&repair), Decision::Ask, "the user approves a repair in read-only mode");
        assert!(matches!(policy.decide(&Action::Acknowledge), Decision::Deny(_)));
        assert_eq!(Mode::parse("edit"), Some(Mode::Ask));
    }

    #[test]
    fn grants_cover_folders_and_save_rules() {
        let mut policy = Policy::new(Mode::Ask, Vec::new());
        let read = Action::Read { path: "/srv/data/a/x.txt".into(), sensitive: false, outside: true };
        policy.record(&read, Answer::Session);
        assert_eq!(policy.decide(&Action::Read { path: "/srv/data/a/y.txt".into(), sensitive: false, outside: true }), Decision::Allow, "a grant covers the folder");
        assert_eq!(policy.decide(&Action::Edit { paths: vec!["/srv/data/a/b/z.txt".into()], outside: true, sensitive: false }), Decision::Allow);
        assert_eq!(policy.decide(&Action::Read { path: "/srv/data/other.txt".into(), sensitive: false, outside: true }), Decision::Ask);
        assert_eq!(policy.decide(&Action::Read { path: "/srv/data/a/.env".into(), sensitive: true, outside: true }), Decision::Ask, "a sensitive file needs its own grant");
        let edit = Action::Edit { paths: vec!["/opt/x/a.txt".into(), "/opt/x/b/c.txt".into()], outside: true, sensitive: false };
        assert_eq!(edit.saved_rule(), Some(("permissions.allow_paths", "/opt/x".to_string())));
        policy.record(&edit, Answer::Always);
        assert_eq!(policy.allow_paths, vec!["/opt/x".to_string()]);
        policy.record(&Action::Acknowledge, Answer::Always);
        policy.record(&Action::Web { kind: "fetch", target: "docs.rs".into() }, Answer::Always);
        assert_eq!(policy.allow_actions, vec!["acknowledge".to_string()]);
        assert_eq!(policy.allow_sites, vec!["docs.rs".to_string()]);
        assert_eq!(Action::Read { path: "/x/.env".into(), sensitive: true, outside: true }.saved_rule(), None);
    }

    #[test]
    fn groups_respect_deny_read() {
        let mut policy = Policy::new(Mode::Ask, Vec::new());
        policy.groups = vec!["inspect".into(), "test".into()];
        policy.deny_read = vec!["secrets/**".into()];
        let decide = |p: &Policy, c: &str| p.decide(&Action::Run { command: c.into() });
        assert_eq!(decide(&policy, "git status"), Decision::Allow);
        assert_eq!(decide(&policy, "cat src/a.rs"), Decision::Allow);
        assert_eq!(decide(&policy, "cat secrets/key.txt"), Decision::Ask);
        assert_eq!(decide(&policy, "cat .env"), Decision::Ask);
        assert_eq!(decide(&policy, "cat /etc/passwd"), Decision::Ask);
        assert_eq!(decide(&policy, "cargo test -p x"), Decision::Allow);
        assert_eq!(decide(&policy, "cargo build"), Decision::Ask, "the build group is off");
        assert_eq!(decide(&policy, "git push"), Decision::Ask);
    }

    #[test]
    fn web_grants_cover_searches_and_sites() {
        let mut policy = Policy::new(Mode::ReadOnly, Vec::new());
        let search = Action::Web { kind: "search", target: "egui paint".into() };
        let site = Action::Web { kind: "fetch", target: "docs.rs".into() };
        assert_eq!(policy.decide(&search), Decision::Ask);
        policy.record(&search, Answer::Session);
        policy.record(&site, Answer::Session);
        assert_eq!(policy.decide(&Action::Web { kind: "search", target: "other".into() }), Decision::Allow, "a grant covers later searches, also in read-only mode");
        assert_eq!(policy.decide(&Action::Web { kind: "fetch", target: "docs.rs".into() }), Decision::Allow);
        assert_eq!(policy.decide(&Action::Web { kind: "fetch", target: "evil.example".into() }), Decision::Ask, "another site asks");
    }
}
