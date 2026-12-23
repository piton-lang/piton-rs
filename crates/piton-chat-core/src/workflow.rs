//! The specification-driven workflow.
//!
//! piton: AuthoringWorkflow
//!
//! One agent, the author, holds the conversation with the user and changes
//! only `.pi` sources. It implements nothing: `/build` gives the work to a
//! coding agent (see [`crate::handover`]). The harness starts the
//! specification of a project, guards its files and formats them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use piton_query::snapshot::SpecSnapshot;

/// The label that the status line shows while the author works.
pub const SPECIFICATION: &str = "specification";

/// The start of each refusal of a call that the author cannot make.
pub const REFUSAL: &str = "Not in this context:";

/// The tools of the author. It has no command tool.
pub const SPECIFICATION_TOOLS: &[&str] = &[
    "list", "search", "read", "outline", "find_symbol", "edit", "recall", "load_skill", "docs", "web_search", "web_fetch", "web_find", "piton_search",
    "piton_list", "piton_query", "piton_relations", "piton_context", "piton_diff", "piton_check", "piton_associations", "piton_outstanding", "guidance_search",
    "guidance_query", crate::memory::TOOL, crate::import::EVIDENCE, crate::import::UPDATE, crate::import::ADOPT,
];

// piton: AuthoringWorkflow.formatting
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

/// True for a specification source.
pub fn is_specification(path: &str) -> bool {
    path.ends_with(".pi")
}

pub use crate::checks::is_check;

/// The places of the specification: its root, `piton.config.pi` and
/// `.piton/`.
#[derive(Debug, Clone)]
pub struct Protected {
    pub root: PathBuf,
    pub specification: PathBuf,
}

impl Protected {
    pub fn new(root: &Path, specification: &Path) -> Protected {
        Protected { root: root.to_path_buf(), specification: real(specification) }
    }

    /// The real path of a project path: symbolic links of the path and its
    /// parents resolve.
    pub fn real(&self, path: &str) -> PathBuf {
        real(&self.root.join(path))
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("piton.config.pi")
    }

    /// True for a path that belongs to the specification and not to the code.
    pub fn guards(&self, path: &str) -> bool {
        let real = self.real(path);
        is_specification(path)
            || is_specification(&real.to_string_lossy())
            || real == self.config()
            || real.starts_with(self.root.join(".piton"))
            || (self.specification != self.root && real.starts_with(&self.specification))
    }

    /// The refusal of a path of the author, if any. The author
    /// changes only `.pi` sources inside the project.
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

}

/// The path with symbolic links resolved. A part that does not exist yet
/// keeps its name below the real path of its nearest existing parent.
pub fn real(path: &Path) -> PathBuf {
    if let Ok(found) = piton_compile::paths::canonicalize(&path) {
        return found;
    }
    let mut rest = Vec::new();
    let mut current = path.to_path_buf();
    while let Some(name) = current.file_name().map(|n| n.to_os_string()) {
        rest.push(name);
        if !current.pop() {
            break;
        }
        if let Ok(found) = piton_compile::paths::canonicalize(&current) {
            let mut out = found;
            for name in rest.iter().rev() {
                out.push(name);
            }
            return out;
        }
    }
    path.to_path_buf()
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

/// The facts of the user message that runs.
#[derive(Default)]
pub struct Workflow {
    /// The specification at the start of the user message.
    pub start: Option<SpecSnapshot>,
    /// True after the author changed a `.pi` source in this user message.
    pub specified: bool,
    /// The fewest errors at an end of this turn, and the number of rounds
    /// without fewer.
    pub invalid: Option<(usize, usize)>,
    /// The label that the status line shows now.
    pub shown: String,
}

impl Workflow {
    /// Starts a user message.
    pub fn begin(&mut self, start: Option<SpecSnapshot>) {
        self.start = start;
        self.specified = false;
        self.invalid = None;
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
    fn the_author_changes_only_specification_sources() {
        let root = std::env::temp_dir().join(format!("piton-chat-workflow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("spec")).unwrap();
        std::fs::create_dir_all(root.join("src")).unwrap();
        let root = piton_compile::paths::canonicalize(&root).unwrap();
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
