//! Project instruction files: `AGENTS.md`, `CLAUDE.md` and
//! `.piton/chat.md`.
//!
//! The files at the root go into the system prompt. A file in a
//! subdirectory applies to the files below that directory. It goes to the
//! model with the first tool result that reads or changes a file there. Thus a large repository does not put all its
//! instruction files into each request.
//!
//! Files with the same text go to the model once. Piton and Belay often
//! write the same text to `AGENTS.md` and `CLAUDE.md` for two harnesses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Mutex;

pub const NAMES: &[&str] = &["AGENTS.md", "CLAUDE.md"];

/// The most bytes of one instruction file.
pub const LIMIT: usize = 24_000;

/// One instruction file.
#[derive(Debug, Clone)]
pub struct File {
    /// The path relative to the root, such as `crates/CLAUDE.md`.
    pub path: String,
    /// The directory that the file applies to, relative to the root. It has
    /// no slash at the end. It is empty for the root.
    pub scope: String,
    pub text: String,
    /// Other files with the same text.
    pub same_as: Vec<String>,
    pub hash: String,
}

#[derive(Debug, Default)]
pub struct Instructions {
    /// The root files, in prompt order, without duplicates.
    pub root: Vec<File>,
    /// The files in subdirectories, without duplicates of each other or of
    /// a root file.
    pub scoped: Vec<File>,
    /// Scoped files that already went to the model, by path.
    delivered: Mutex<BTreeSet<String>>,
}

fn read(root: &Path, relative: &str) -> Option<String> {
    let text = std::fs::read_to_string(root.join(relative)).ok()?;
    let text = text.trim();
    if text.is_empty() {
        return None;
    }
    if text.len() > LIMIT {
        let mut end = LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        return Some(format!("{}\n[{relative} is longer; the rest is not included. Read the file for it.]", &text[..end]));
    }
    Some(text.to_string())
}

impl Instructions {
    /// Finds the instruction files. `scoped` also finds the files in
    /// subdirectories.
    pub fn discover(root: &Path, scoped: bool) -> Instructions {
        let mut seen: BTreeMap<String, usize> = BTreeMap::new();
        let mut out = Instructions::default();
        for name in NAMES.iter().copied().chain([".piton/chat.md"]) {
            let Some(text) = read(root, name) else { continue };
            let hash = piton_source::revision(text.as_bytes());
            if let Some(index) = seen.get(&hash) {
                out.root[*index].same_as.push(name.to_string());
                continue;
            }
            seen.insert(hash.clone(), out.root.len());
            out.root.push(File { path: name.to_string(), scope: String::new(), text, same_as: Vec::new(), hash });
        }
        if !scoped {
            return out;
        }
        let found = piton_source::walk::Walk::new(root).glob(Some("**/{AGENTS,CLAUDE}.md")).limit(200).files();
        let mut scoped_seen: BTreeMap<String, usize> = BTreeMap::new();
        for file in found.files {
            let relative = piton_source::relative(root, &file);
            let Some(scope) = relative.rsplit_once('/').map(|(s, _)| s.to_string()) else { continue };
            let Some(text) = read(root, &relative) else { continue };
            let hash = piton_source::revision(text.as_bytes());
            if seen.contains_key(&hash) {
                continue;
            }
            let key = format!("{scope}\u{0}{hash}");
            if let Some(index) = scoped_seen.get(&key) {
                out.scoped[*index].same_as.push(relative);
                continue;
            }
            scoped_seen.insert(key, out.scoped.len());
            out.scoped.push(File { path: relative, scope, text, same_as: Vec::new(), hash });
        }
        out
    }

    /// The scoped files that apply to a path relative to the root.
    pub fn applicable(&self, path: &str) -> Vec<&File> {
        self.scoped.iter().filter(|file| path.starts_with(&format!("{}/", file.scope))).collect()
    }

    /// The scoped files for the paths of a result that did not go to the
    /// model yet. Each one is then marked as delivered.
    pub fn take_new(&self, paths: &[String]) -> Vec<File> {
        let mut delivered = self.delivered.lock().unwrap();
        let mut out = Vec::new();
        for path in paths {
            for file in self.applicable(path) {
                if delivered.insert(file.path.clone()) {
                    out.push(file.clone());
                }
            }
        }
        out
    }

    /// Marks scoped files as delivered, for a resumed session.
    pub fn mark_delivered(&self, paths: impl IntoIterator<Item = String>) {
        self.delivered.lock().unwrap().extend(paths);
    }

    /// A list for the project card.
    pub fn summary(&self) -> Vec<String> {
        let mut out = Vec::new();
        for file in &self.root {
            if file.same_as.is_empty() {
                out.push(format!("{} (below)", file.path));
            } else {
                out.push(format!("{} (below; {} has the same text)", file.path, file.same_as.join(", ")));
            }
        }
        let scoped: Vec<String> = self.scoped.iter().take(12).map(|f| format!("{} for {}/", f.path, f.scope)).collect();
        if !scoped.is_empty() {
            let more = if self.scoped.len() > 12 { format!(", and {} more", self.scoped.len() - 12) } else { String::new() };
            out.push(format!("scoped, sent when you first read or edit a file below their directory: {}{more}", scoped.join(", ")));
        }
        out
    }
}

/// The appendix of a tool result that brings scoped instructions.
pub fn appendix(files: &[File]) -> String {
    let mut out = String::new();
    for file in files {
        out.push_str(&format!(
            "\n\n[Project instructions from {} apply to the files below {}/:]\n{}",
            file.path, file.scope, file.text
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_and_scopes() {
        let root = std::env::temp_dir().join(format!("piton-chat-instructions-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crates/a")).unwrap();
        std::fs::write(root.join("AGENTS.md"), "Be careful.\n").unwrap();
        std::fs::write(root.join("CLAUDE.md"), "Be careful.\n").unwrap();
        std::fs::write(root.join("crates/CLAUDE.md"), "Comments in STE.\n").unwrap();
        std::fs::write(root.join("crates/AGENTS.md"), "Comments in STE.\n").unwrap();
        let found = Instructions::discover(&root, true);
        assert_eq!(found.root.len(), 1);
        assert_eq!(found.root[0].same_as, vec!["CLAUDE.md"]);
        assert_eq!(found.scoped.len(), 1);
        assert_eq!(found.applicable("crates/a/lib.rs").len(), 1);
        assert!(found.applicable("src/lib.rs").is_empty());
        assert_eq!(found.take_new(&["crates/a/lib.rs".into()]).len(), 1);
        assert!(found.take_new(&["crates/b.rs".into()]).is_empty(), "a file goes to the model once");
    }
}
