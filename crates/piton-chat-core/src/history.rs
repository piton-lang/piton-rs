//! The git history of the work: each round that changes files ends with a
//! commit of only those files.
//!
//! piton: ImplementationLifecycle.history
//!
//! The harness compares the files that git does not see as clean at the
//! start and at the end of a round. A file whose content differs is a
//! change of the round. A change of the user that the round did not touch
//! stays out of the commit. The harness never pushes, never rewrites
//! history and never changes the branch.

use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// The trailer of a round that changed the specification.
pub const SPECIFICATION: &str = "Piton: specification";
/// The trailer of a build that the user recorded.
pub const BUILD: &str = "Piton: build";

/// The longest subject of a commit message, in characters.
const SUBJECT: usize = 72;

fn git(dir: &Path) -> Command {
    let mut command = Command::new("git");
    command.arg("-C").arg(dir);
    // No editor, no prompt for a password and no pager can wait for a person.
    command.env("GIT_EDITOR", "true").env("GIT_LITERAL_PATHSPECS", "1").env("GIT_TERMINAL_PROMPT", "0").env("GIT_PAGER", "cat").env_remove("GIT_DIR").env_remove("GIT_WORK_TREE").env_remove("GIT_INDEX_FILE");
    command.stdin(Stdio::null());
    command
}

fn output(dir: &Path, args: &[&str]) -> Option<String> {
    let out = git(dir).args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The top level of the git repository of a directory. `None` outside one.
pub fn top(root: &Path) -> Option<PathBuf> {
    let text = output(root, &["rev-parse", "--show-toplevel"])?;
    let path = PathBuf::from(text.trim());
    Some(piton_compile::paths::canonicalize(&path).unwrap_or(path))
}

/// True when a directory is in a git repository with a work tree.
// piton: ImplementationLifecycle.state
pub fn repository(root: &Path) -> bool {
    output(root, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|t| t.trim() == "true")
}

/// Starts a git repository in a directory.
pub fn init(root: &Path) -> Result<(), String> {
    let out = git(root).args(["init", "-q"]).output().map_err(|e| format!("cannot run git: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(format!("git init failed: {}", String::from_utf8_lossy(&out.stderr).trim()))
    }
}

/// The content of each file that is not clean in git, relative to the top
/// level of the repository. `None` is a file that is gone.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Tree {
    pub files: BTreeMap<String, Option<String>>,
}

impl Tree {
    /// The files below `root` that differ from HEAD or that git does not
    /// track. Ignored files are not in it. `None` outside a repository.
    pub fn now(root: &Path) -> Option<Tree> {
        let top = top(root)?;
        let scope = scope(&top, root);
        let out = git(&top).args(["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames", "--ignore-submodules=all", "--", &scope]).output().ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        let files = text
            .split('\0')
            .filter(|entry| entry.len() > 3)
            // A new file in build output or in dependencies is no work of a
            // round, also when no ignore file names its directory.
            .filter(|entry| !entry.starts_with("??") || !output_dir(&entry[3..]))
            .map(|entry| entry[3..].to_string())
            .map(|path| {
                let content = revision(&top.join(&path));
                (path, content)
            })
            .collect();
        Some(Tree { files })
    }

    /// The files whose content differs from `before` and that differ from
    /// HEAD now.
    pub fn changed_since(&self, before: &Tree) -> Vec<String> {
        self.files.iter().filter(|(path, content)| before.files.get(*path) != Some(*content)).map(|(path, _)| path.clone()).collect()
    }
}

/// The largest file whose content the comparison reads. A larger one
/// counts by its size and its time of change.
const LARGE: u64 = 1024 * 1024;

/// The revision of the content of a file, or `None` when it is gone.
fn revision(path: &Path) -> Option<String> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() > LARGE {
        return Some(format!("{} {:?}", meta.len(), meta.modified().ok()));
    }
    std::fs::read(path).ok().map(|bytes| piton_source::revision(&bytes))
}

/// True for a path in a directory of build output or of dependencies. The
/// state in .piton/ is not one.
fn output_dir(path: &str) -> bool {
    let mut parts: Vec<&str> = path.split('/').collect();
    parts.pop();
    parts.iter().any(|part| *part != ".piton" && piton_source::walk::SKIPPED.contains(part))
}

/// The path of `root` for a pathspec at the top level.
fn scope(top: &Path, root: &Path) -> String {
    let root = piton_compile::paths::canonicalize(&root).unwrap_or_else(|_| root.to_path_buf());
    match root.strip_prefix(top) {
        Ok(rest) if !rest.as_os_str().is_empty() => rest.to_string_lossy().replace('\\', "/"),
        _ => ".".into(),
    }
}

/// Why the repository takes no commit now: a detached HEAD, or a merge, a
/// rebase or a cherry-pick in progress. `None` when it can take one.
pub fn blocked(top: &Path) -> Option<String> {
    if output(top, &["symbolic-ref", "-q", "HEAD"]).is_none() {
        return Some("HEAD is detached".into());
    }
    let dir = output(top, &["rev-parse", "--absolute-git-dir"])?;
    let dir = PathBuf::from(dir.trim());
    for (file, what) in [("MERGE_HEAD", "a merge"), ("rebase-merge", "a rebase"), ("rebase-apply", "a rebase"), ("CHERRY_PICK_HEAD", "a cherry-pick"), ("REVERT_HEAD", "a revert")] {
        if dir.join(file).exists() {
            return Some(format!("{what} is in progress"));
        }
    }
    None
}

/// The subject of a commit: the first line of the request, short.
pub fn subject(request: &str) -> String {
    let line = request.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("");
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = if line.is_empty() { "Piton Chat round".to_string() } else { line };
    if line.chars().count() <= SUBJECT {
        return line;
    }
    let mut short: String = line.chars().take(SUBJECT - 1).collect();
    short.push('…');
    short
}

/// The message of a commit: the subject, the files that the user changed
/// too, and the trailers.
pub fn message(subject: &str, shared: &[String], trailers: &[&str]) -> String {
    let mut text = subject.to_string();
    text.push('\n');
    if !shared.is_empty() {
        text.push_str(&format!("\nIt also holds the earlier changes of the user in these files: {}.\n", shared.join(", ")));
    }
    if !trailers.is_empty() {
        text.push('\n');
        for trailer in trailers {
            text.push_str(trailer);
            text.push('\n');
        }
    }
    text
}

/// Commits only `paths`, relative to the top level, with `message`. The
/// other staged and unstaged changes stay as they are. Hooks run, with the
/// time limit of commands. An error says why no commit was made.
pub fn commit(root: &Path, paths: &[String], message: &str, timeout: Duration) -> Result<String, String> {
    let top = top(root).ok_or("the directory is not in a git repository")?;
    if let Some(why) = blocked(&top) {
        return Err(why);
    }
    // A new file must be in the index before a commit of only some paths.
    let untracked: Vec<&String> = paths.iter().filter(|p| top.join(p).exists() && output(&top, &["ls-files", "--error-unmatch", "--", p]).is_none()).collect();
    if !untracked.is_empty() {
        let mut add = git(&top);
        add.args(["add", "--"]).args(untracked.iter().map(|p| p.as_str()));
        let out = add.output().map_err(|e| format!("cannot run git: {e}"))?;
        if !out.status.success() {
            return Err(format!("git add failed: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
    }
    // A file that is gone and that git never tracked has nothing to commit.
    let paths: Vec<&String> = paths.iter().filter(|p| top.join(p).exists() || output(&top, &["ls-files", "--error-unmatch", "--", p]).is_some() || output(&top, &["cat-file", "-e", &format!("HEAD:{p}")]).is_some()).collect();
    if paths.is_empty() {
        return Err("no file of the round has a change to commit".into());
    }
    let mut command = git(&top);
    command.args(["commit", "--quiet", "--only", "--file=-", "--"]).args(paths.iter().map(|p| p.as_str()));
    command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let (status, text) = run(command, message, timeout)?;
    if !status {
        let why = text.lines().map(str::trim).filter(|l| !l.is_empty()).take(3).collect::<Vec<_>>().join(" ");
        return Err(format!("git commit failed: {}", if why.is_empty() { "no reason given".into() } else { why }));
    }
    Ok(output(&top, &["rev-parse", "--short", "HEAD"]).map(|t| t.trim().to_string()).unwrap_or_default())
}

/// Runs a command with `input` on its standard input, and stops it after
/// `timeout`. Gives the success and the output.
fn run(mut command: Command, input: &str, timeout: Duration) -> Result<(bool, String), String> {
    let mut child = command.spawn().map_err(|e| format!("cannot run git: {e}"))?;
    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(input.as_bytes());
    }
    let mut readers = Vec::new();
    for stream in [child.stdout.take().map(|s| Box::new(s) as Box<dyn Read + Send>), child.stderr.take().map(|s| Box::new(s) as Box<dyn Read + Send>)].into_iter().flatten() {
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut stream = stream;
            let mut text = String::new();
            let _ = stream.read_to_string(&mut text);
            let _ = sender.send(text);
        });
        readers.push(receiver);
    }
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("git commit did not end in {} seconds, so it was stopped", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(error) => return Err(format!("git commit: {error}")),
        }
    };
    let text = readers.into_iter().filter_map(|r| r.recv_timeout(Duration::from_secs(2)).ok()).collect::<Vec<_>>().join("\n");
    Ok((status.success(), text))
}

/// The paths of a round to commit, relative to the top level of the
/// repository, and the paths of them that the user had changed before.
pub fn round(before: &Tree, after: &Tree) -> (Vec<String>, Vec<String>) {
    let changed = after.changed_since(before);
    let shared = changed.iter().filter(|p| before.files.contains_key(*p)).cloned().collect();
    (changed, shared)
}

/// True for a path of the specification: a Piton source or the
/// configuration of the project.
pub fn is_specification(path: &str) -> bool {
    path.ends_with(".pi")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A git repository with an identity of its own, for tests. The global
    /// configuration of git stays as it is.
    pub(crate) fn repository_at(root: &Path) {
        for args in [&["init", "-q"][..], &["config", "user.name", "Piton Test"], &["config", "user.email", "test@example.invalid"], &["config", "commit.gpgsign", "false"], &["config", "core.hooksPath", ".git/no-hooks"]] {
            let out = Command::new("git").arg("-C").arg(root).args(args).output().unwrap();
            assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        }
    }

    pub(crate) fn log(root: &Path) -> Vec<String> {
        output(root, &["log", "--format=%B%x00"]).unwrap_or_default().split('\0').map(|m| m.trim().to_string()).filter(|m| !m.is_empty()).collect()
    }

    pub(crate) fn files_of_head(root: &Path) -> Vec<String> {
        output(root, &["show", "--name-only", "--format=", "HEAD"]).unwrap_or_default().lines().map(str::to_string).filter(|l| !l.is_empty()).collect()
    }

    pub(crate) fn dirty(root: &Path) -> Vec<String> {
        Tree::now(root).map(|t| t.files.into_keys().collect()).unwrap_or_default()
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("piton-history-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        piton_compile::paths::canonicalize(&dir).unwrap()
    }

    #[test]
    fn a_round_commits_only_its_files_and_names_the_shared_ones() {
        let root = scratch("round");
        repository_at(&root);
        std::fs::write(root.join("a.txt"), "1\n").unwrap();
        std::fs::write(root.join("shared.txt"), "1\n").unwrap();
        std::fs::write(root.join("user.txt"), "1\n").unwrap();
        commit(&root, &["a.txt".into(), "shared.txt".into(), "user.txt".into()], "start\n", Duration::from_secs(30)).unwrap();
        // The user changes two files before the round.
        std::fs::write(root.join("shared.txt"), "user\n").unwrap();
        std::fs::write(root.join("user.txt"), "user\n").unwrap();
        let before = Tree::now(&root).unwrap();
        // The round changes one of them, another file, and adds one.
        std::fs::write(root.join("shared.txt"), "user and round\n").unwrap();
        std::fs::write(root.join("a.txt"), "2\n").unwrap();
        std::fs::write(root.join("new.txt"), "new\n").unwrap();
        let (paths, shared) = round(&before, &Tree::now(&root).unwrap());
        assert_eq!(paths, ["a.txt", "new.txt", "shared.txt"]);
        assert_eq!(shared, ["shared.txt"]);
        let text = message(&subject("Make it two.\nMore text"), &shared, &[SPECIFICATION]);
        commit(&root, &paths, &text, Duration::from_secs(30)).unwrap();
        let last = &log(&root)[0];
        assert!(last.starts_with("Make it two.\n") && last.contains("shared.txt") && last.ends_with("Piton: specification"), "{last}");
        assert_eq!(files_of_head(&root), ["a.txt", "new.txt", "shared.txt"]);
        assert_eq!(dirty(&root), ["user.txt"], "the change of the user stays uncommitted");
        // A deletion is a change too.
        let before = Tree::now(&root).unwrap();
        std::fs::remove_file(root.join("a.txt")).unwrap();
        let (paths, _) = round(&before, &Tree::now(&root).unwrap());
        commit(&root, &paths, "remove\n", Duration::from_secs(30)).unwrap();
        assert_eq!(files_of_head(&root), ["a.txt"]);
        assert!(!dirty(&root).contains(&"a.txt".to_string()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_detached_head_takes_no_commit() {
        let root = scratch("detached");
        repository_at(&root);
        std::fs::write(root.join("a.txt"), "1\n").unwrap();
        commit(&root, &["a.txt".into()], "start\n", Duration::from_secs(30)).unwrap();
        output(&root, &["checkout", "-q", "--detach"]).unwrap();
        std::fs::write(root.join("a.txt"), "2\n").unwrap();
        assert_eq!(commit(&root, &["a.txt".into()], "x\n", Duration::from_secs(30)).unwrap_err(), "HEAD is detached");
        assert_eq!(log(&root).len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn new_build_output_is_no_change_of_a_round() {
        assert!(output_dir("target/debug/app") && output_dir("web/node_modules/x/index.js"));
        assert!(!output_dir(".piton/baseline.json") && !output_dir("src/build.rs") && !output_dir("target"));
    }

    #[test]
    fn a_subject_is_short() {
        assert_eq!(subject("  \n Add   a counter \n and more"), "Add a counter");
        assert_eq!(subject(""), "Piton Chat round");
        assert_eq!(subject(&"x".repeat(100)).chars().count(), SUBJECT);
    }
}
