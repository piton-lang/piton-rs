//! Checked source edits: one mechanism for each change to a file.
//!
//! A change set holds replacements, whole-file writes and deletions, in
//! one or more files. The plan step reads each file, checks each edit and
//! makes the new text. It writes nothing. The apply step checks again that
//! no file changed since the plan. Then it writes each file through a
//! staging file and a rename. If a write fails, it puts back the files that
//! it wrote before. Thus a change set applies whole or not at all.
//!
//! A replacement must find its old text exactly one time, unless it asks
//! for all matches. A caller can give the revision of a file that it read.
//! A file with a different revision now changed after the read, and the
//! edit refuses it. Thus an edit never writes over a change that a person
//! made in the meantime.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

/// One operation.
#[derive(Debug, Clone)]
pub enum Op {
    /// Replace `old` with `new`. `all` replaces each match. Else `old` must
    /// match exactly one time.
    Replace { path: PathBuf, old: String, new: String, all: bool },
    /// Write the whole file. It creates the file when it is not there.
    Write { path: PathBuf, content: String },
    /// Delete the file.
    Delete { path: PathBuf },
}

impl Op {
    pub fn path(&self) -> &Path {
        match self {
            Op::Replace { path, .. } | Op::Write { path, .. } | Op::Delete { path } => path,
        }
    }
}

/// Operations that apply together.
#[derive(Debug, Clone, Default)]
pub struct ChangeSet {
    pub ops: Vec<Op>,
    /// The revision that the caller last saw for each file, by absolute
    /// path. `None` means that the caller saw no file there.
    pub expected: BTreeMap<PathBuf, Option<String>>,
    /// Refuse a write over a file that the caller did not read, and a
    /// replacement in such a file. Piton Chat sets this.
    pub require_observation: bool,
}

/// The change to one file.
#[derive(Debug, Clone, Serialize)]
pub struct FileChange {
    pub path: String,
    /// `created`, `modified` or `deleted`.
    pub action: &'static str,
    /// The revision before the change. It is `None` for a new file.
    pub before_revision: Option<String>,
    /// The revision after the change. It is `None` for a deleted file.
    pub after_revision: Option<String>,
    /// The text before the change. An undo uses it. It is not serialized.
    #[serde(skip)]
    pub before_text: Option<String>,
    pub added: usize,
    pub removed: usize,
    /// A unified diff with 3 lines of context.
    pub diff: String,
}

/// A checked plan. Nothing is written yet.
#[derive(Debug, Clone)]
pub struct Plan {
    root: PathBuf,
    /// The text before (or `None`) and after (or `None` to delete).
    files: BTreeMap<PathBuf, (Option<String>, Option<String>)>,
}

impl Plan {
    /// The changes that the plan makes, with diffs.
    pub fn changes(&self) -> Vec<FileChange> {
        self.files
            .iter()
            .filter(|(_, (before, after))| before != after)
            .map(|(path, (before, after))| describe(&self.root, path, before.as_deref(), after.as_deref()))
            .collect()
    }

    pub fn paths(&self) -> impl Iterator<Item = &PathBuf> {
        self.files.keys()
    }
}

/// Resolves a path that a caller gives. The result is absolute and has no
/// `..`. A path outside `root` is an error unless `outside` is true.
pub fn resolve(root: &Path, path: &Path, outside: bool) -> Result<PathBuf, String> {
    let joined = if path.is_absolute() { path.to_path_buf() } else { root.join(path) };
    let mut out = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if !outside && !out.starts_with(root) {
        return Err(format!("{} is outside the project ({})", path.display(), root.display()));
    }
    Ok(out)
}

fn read(path: &Path) -> Result<Option<String>, String> {
    match std::fs::read(path) {
        Ok(bytes) => {
            if crate::is_binary(&bytes) {
                return Err(format!("{} is a binary file; it cannot be edited as text", path.display()));
            }
            String::from_utf8(bytes).map(Some).map_err(|_| format!("{} is not UTF-8 text", path.display()))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(format!("cannot read {}: {error}", path.display())),
    }
}

/// Checks a change set and makes its plan.
pub fn plan(root: &Path, set: &ChangeSet) -> Result<Plan, String> {
    let mut files: BTreeMap<PathBuf, (Option<String>, Option<String>)> = BTreeMap::new();
    for op in &set.ops {
        let path = resolve(root, op.path(), true)?;
        if !files.contains_key(&path) {
            let current = read(&path)?;
            if let Some(expected) = set.expected.get(&path) {
                let now = current.as_ref().map(|text| crate::revision(text.as_bytes()));
                if *expected != now {
                    return Err(match (expected, &now) {
                        (Some(_), None) => format!("{} was deleted after it was read", shown(root, &path)),
                        (None, Some(_)) => format!("{} was created by someone else after it was checked", shown(root, &path)),
                        _ => format!(
                            "{} changed after it was last read (someone else edited it); read it again before editing",
                            shown(root, &path)
                        ),
                    });
                }
            } else if set.require_observation && current.is_some() && !matches!(op, Op::Delete { .. }) {
                return Err(format!("{} exists, and no current read of it is known: read it first (a read before the file changed, or before a resumed session found it changed, does not count)", shown(root, &path)));
            }
            files.insert(path.clone(), (current.clone(), current));
        }
        let entry = files.get_mut(&path).expect("inserted");
        match op {
            Op::Write { content, .. } => entry.1 = Some(content.clone()),
            Op::Delete { .. } => {
                if entry.1.is_none() {
                    return Err(format!("{} does not exist", shown(root, &path)));
                }
                entry.1 = None;
            }
            Op::Replace { old, new, all, .. } => {
                let Some(text) = entry.1.as_mut() else {
                    return Err(format!("{} does not exist; write it as a new file", shown(root, &path)));
                };
                if old.is_empty() {
                    return Err("the text to replace is empty; give text that is in the file".into());
                }
                if old == new {
                    return Err(format!("the replacement in {} changes nothing", shown(root, &path)));
                }
                let count = text.matches(old.as_str()).count();
                match (count, all) {
                    (0, _) => return Err(not_found(root, &path, text, old)),
                    (1, _) | (_, true) => *text = text.replace(old.as_str(), new),
                    (many, false) => {
                        let lines: Vec<String> = text
                            .match_indices(old.as_str())
                            .map(|(at, _)| (text[..at].matches('\n').count() + 1).to_string())
                            .collect();
                        return Err(format!(
                            "the text to replace matches {many} times in {} (lines {}); add surrounding lines to make it unique, or replace all",
                            shown(root, &path),
                            lines.join(", ")
                        ));
                    }
                }
            }
        }
    }
    Ok(Plan { root: root.to_path_buf(), files })
}

fn shown(root: &Path, path: &Path) -> String {
    crate::relative(root, path)
}

/// A failure to find text, with the nearest line as a hint.
fn not_found(root: &Path, path: &Path, text: &str, old: &str) -> String {
    let mut message = format!("the text to replace is not in {}", shown(root, path));
    let normalized = |s: &str| s.lines().map(str::trim_end).collect::<Vec<_>>().join("\n");
    if normalized(text).contains(&normalized(old)) {
        message.push_str("; it matches when trailing spaces are ignored, so copy the exact text from a fresh read");
        return message;
    }
    let first = old.lines().find(|line| !line.trim().is_empty()).unwrap_or("").trim();
    if !first.is_empty() {
        if let Some((number, line)) = text.lines().enumerate().find(|(_, line)| line.trim() == first) {
            message.push_str(&difference(text, old, number, line.trim()));
        } else {
            message.push_str("; read the file again and copy the exact text");
        }
    }
    message
}

/// Where a text starts to differ from the file, with the current lines.
fn difference(text: &str, old: &str, start: usize, first: &str) -> String {
    const SHOWN: usize = 24;
    let file: Vec<&str> = text.lines().collect();
    let wanted: Vec<&str> = old.lines().skip_while(|line| line.trim().is_empty()).collect();
    let same = wanted.iter().zip(&file[start..]).take_while(|(a, b)| a.trim_end() == b.trim_end()).count();
    let at = start + same;
    let mut out = format!("; its first line is at line {}: `{first}`, and it differs from line {} on", start + 1, at + 1);
    if let (Some(yours), Some(now)) = (wanted.get(same), file.get(at)) {
        if yours.trim() == now.trim() {
            out.push_str(", where only the indentation differs");
        }
    }
    // The lines before the difference matched, so the window follows it.
    let from = at.saturating_sub(2).max(start);
    let to = (start + wanted.len()).max(at + 1).min(from + SHOWN).min(file.len());
    out.push_str(&format!(". The file has now, from line {}:\n{}", from + 1, file[from..to].join("\n")));
    out
}

/// Applies a plan. It checks first that no file changed since the plan.
pub fn apply(plan: &Plan) -> Result<Vec<FileChange>, String> {
    for (path, (before, _)) in &plan.files {
        if read(path)? != *before {
            return Err(format!("{} changed while the edit was prepared; nothing was written", shown(&plan.root, path)));
        }
    }
    let mut done: Vec<(&PathBuf, &Option<String>)> = Vec::new();
    for (path, (before, after)) in &plan.files {
        if before == after {
            continue;
        }
        let result = match after {
            Some(text) => write(path, text),
            None => std::fs::remove_file(path).map_err(|error| format!("cannot delete {}: {error}", path.display())),
        };
        if let Err(error) = result {
            // Put back what the plan already changed.
            for (path, before) in done {
                let _ = match before {
                    Some(text) => write(path, text),
                    None => std::fs::remove_file(path).map_err(|e| e.to_string()),
                };
            }
            return Err(format!("{error}; the files that this edit changed were restored"));
        }
        done.push((path, before));
    }
    Ok(plan.changes())
}

/// Writes a file through a staging file in the same directory and a
/// rename. It keeps the permissions of a file that it replaces.
pub fn write(path: &Path, text: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let staging = path.with_file_name(format!(".{name}.piton-{}", std::process::id()));
    std::fs::write(&staging, text).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    if let Ok(meta) = std::fs::metadata(path) {
        let _ = std::fs::set_permissions(&staging, meta.permissions());
    }
    std::fs::rename(&staging, path).map_err(|error| {
        let _ = std::fs::remove_file(&staging);
        format!("cannot replace {}: {error}", path.display())
    })
}

/// The change between two texts of one file.
pub fn describe(root: &Path, path: &Path, before: Option<&str>, after: Option<&str>) -> FileChange {
    let old = before.unwrap_or("");
    let new = after.unwrap_or("");
    let diff = similar::TextDiff::from_lines(old, new);
    let (mut added, mut removed) = (0, 0);
    for change in diff.iter_all_changes() {
        match change.tag() {
            similar::ChangeTag::Insert => added += 1,
            similar::ChangeTag::Delete => removed += 1,
            similar::ChangeTag::Equal => {}
        }
    }
    let name = shown(root, path);
    let unified = diff.unified_diff().context_radius(3).header(&format!("a/{name}"), &format!("b/{name}")).to_string();
    FileChange {
        path: name,
        action: match (before, after) {
            (None, _) => "created",
            (_, None) => "deleted",
            _ => "modified",
        },
        before_revision: before.map(|text| crate::revision(text.as_bytes())),
        after_revision: after.map(|text| crate::revision(text.as_bytes())),
        before_text: before.map(str::to_string),
        added,
        removed,
        diff: unified,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("piton-edit-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn replace(path: &str, old: &str, new: &str) -> Op {
        Op::Replace { path: path.into(), old: old.into(), new: new.into(), all: false }
    }

    #[test]
    fn a_change_set_applies_whole_or_not_at_all() {
        let root = scratch("whole");
        std::fs::write(root.join("a.rs"), "fn a() {}\nfn b() {}\n").unwrap();
        std::fs::write(root.join("b.rs"), "fn c() {}\n").unwrap();
        let set = ChangeSet {
            ops: vec![replace("a.rs", "fn a()", "fn alpha()"), replace("b.rs", "fn missing()", "x")],
            ..Default::default()
        };
        let error = plan(&root, &set).unwrap_err();
        assert!(error.contains("not in b.rs"), "{error}");
        assert_eq!(std::fs::read_to_string(root.join("a.rs")).unwrap(), "fn a() {}\nfn b() {}\n");

        let set = ChangeSet {
            ops: vec![
                replace("a.rs", "fn a()", "fn alpha()"),
                Op::Write { path: "new/c.rs".into(), content: "fn c() {}\n".into() },
                Op::Delete { path: "b.rs".into() },
            ],
            ..Default::default()
        };
        let changes = apply(&plan(&root, &set).unwrap()).unwrap();
        let actions: Vec<(&str, &str)> = changes.iter().map(|c| (c.path.as_str(), c.action)).collect();
        assert_eq!(actions, [("a.rs", "modified"), ("b.rs", "deleted"), ("new/c.rs", "created")]);
        assert_eq!(changes[0].added, 1);
        assert!(!root.join("b.rs").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn ambiguous_matches_and_stale_reads_are_refused() {
        let root = scratch("stale");
        std::fs::write(root.join("a.rs"), "x\nx\n").unwrap();
        let error = plan(&root, &ChangeSet { ops: vec![replace("a.rs", "x", "y")], ..Default::default() }).unwrap_err();
        assert!(error.contains("matches 2 times") && error.contains("lines 1, 2"), "{error}");
        let all = Op::Replace { path: "a.rs".into(), old: "x".into(), new: "y".into(), all: true };
        let read = crate::revision(b"x\nx\n");
        // Someone edits the file after the read.
        std::fs::write(root.join("a.rs"), "x\nx\nz\n").unwrap();
        let set = ChangeSet {
            ops: vec![all.clone()],
            expected: BTreeMap::from([(root.join("a.rs"), Some(read))]),
            require_observation: true,
        };
        let error = plan(&root, &set).unwrap_err();
        assert!(error.contains("changed after it was last read"), "{error}");
        // Without a read, the edit is refused too.
        let set = ChangeSet { ops: vec![all], require_observation: true, ..Default::default() };
        assert!(plan(&root, &set).unwrap_err().contains("no current read"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_change_between_plan_and_apply_writes_nothing() {
        let root = scratch("race");
        std::fs::write(root.join("a.rs"), "one\n").unwrap();
        let planned = plan(&root, &ChangeSet { ops: vec![replace("a.rs", "one", "two")], ..Default::default() }).unwrap();
        std::fs::write(root.join("a.rs"), "one\nmore\n").unwrap();
        assert!(apply(&planned).unwrap_err().contains("changed while"));
        assert_eq!(std::fs::read_to_string(root.join("a.rs")).unwrap(), "one\nmore\n");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn paths_outside_the_root_are_found() {
        let root = Path::new("/project");
        assert!(resolve(root, Path::new("../etc/passwd"), false).is_err());
        assert_eq!(resolve(root, Path::new("src/../a.rs"), false).unwrap(), PathBuf::from("/project/a.rs"));
    }

    #[test]
    fn a_text_that_differs_shows_the_current_lines() {
        let file = "a:\n    one: 1\n    two: 2\n    three: 3\nb:\n";
        let root = Path::new("/p");
        let message = not_found(root, Path::new("/p/x.pi"), file, "a:\n    one: 1\n    two: 9\n    three: 3");
        assert!(message.contains("differs from line 3 on"), "{message}");
        assert!(message.ends_with("from line 1:\na:\n    one: 1\n    two: 2\n    three: 3"), "{message}");
        let indented = not_found(root, Path::new("/p/x.pi"), file, "a:\n  one: 1");
        assert!(indented.contains("only the indentation differs"), "{indented}");
        // A text that goes past the end of the file does not panic.
        assert!(not_found(root, Path::new("/p/x.pi"), file, "b:\n    more: 1").contains("differs from line 6 on"));
    }
}
