//! File walks that obey `.gitignore`, `.ignore` and the usual build and
//! dependency directories.

use std::path::{Path, PathBuf};

/// Directories that hold no source that a person edits. The walk skips
/// them also when no ignore file names them.
pub const SKIPPED: &[&str] = &[
    ".git", "target", "node_modules", ".piton", "dist", "build", "__pycache__", ".venv", "venv", ".mypy_cache",
    ".pytest_cache", ".next", ".turbo", ".cache", "vendor",
];

/// A walk over files below `root`.
pub struct Walk {
    pub root: PathBuf,
    /// Only files whose relative path matches this glob.
    pub glob: Option<String>,
    /// Include files that ignore rules exclude.
    pub include_ignored: bool,
    /// The most files to give.
    pub limit: usize,
}

/// The result of a walk.
pub struct Files {
    pub files: Vec<PathBuf>,
    /// True when the walk stopped at its limit.
    pub truncated: bool,
}

impl Walk {
    pub fn new(root: &Path) -> Walk {
        Walk { root: root.to_path_buf(), glob: None, include_ignored: false, limit: 50_000 }
    }

    pub fn glob(mut self, glob: Option<&str>) -> Walk {
        self.glob = glob.map(str::to_string);
        self
    }

    pub fn limit(mut self, limit: usize) -> Walk {
        self.limit = limit;
        self
    }

    /// The files, sorted by path.
    pub fn files(&self) -> Files {
        let matcher = self.glob.as_deref().and_then(|glob| {
            let mut builder = ignore::overrides::OverrideBuilder::new(&self.root);
            builder.add(glob).ok()?;
            builder.build().ok()
        });
        let mut builder = ignore::WalkBuilder::new(&self.root);
        builder
            .hidden(false)
            .git_ignore(!self.include_ignored)
            .git_global(!self.include_ignored)
            .git_exclude(!self.include_ignored)
            .ignore(!self.include_ignored)
            .parents(true)
            .require_git(false)
            .sort_by_file_path(|a, b| a.cmp(b));
        let skipped_root = self.root.clone();
        builder.filter_entry(move |entry| {
            let name = entry.file_name().to_string_lossy();
            !(entry.file_type().is_some_and(|kind| kind.is_dir())
                && entry.path() != skipped_root
                && SKIPPED.contains(&name.as_ref()))
        });
        let mut files = Vec::new();
        let mut truncated = false;
        for entry in builder.build().flatten() {
            if !entry.file_type().is_some_and(|kind| kind.is_file()) {
                continue;
            }
            if let Some(matcher) = &matcher {
                let relative = entry.path().strip_prefix(&self.root).unwrap_or(entry.path());
                if !matcher.matched(relative, false).is_whitelist() {
                    continue;
                }
            }
            if files.len() >= self.limit {
                truncated = true;
                break;
            }
            files.push(entry.into_path());
        }
        Files { files, truncated }
    }
}

/// The entries of one directory, ignore rules applied. Directories end in
/// `/`. The list is sorted: directories first.
pub fn list(root: &Path, directory: &Path, limit: usize) -> (Vec<String>, bool) {
    let mut builder = ignore::WalkBuilder::new(directory);
    builder.hidden(false).max_depth(Some(1)).require_git(false).parents(true);
    let mut directories = Vec::new();
    let mut files = Vec::new();
    for entry in builder.build().flatten() {
        if entry.path() == directory {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        if entry.file_type().is_some_and(|kind| kind.is_dir()) {
            if SKIPPED.contains(&name.as_str()) && name != ".piton" {
                directories.push(format!("{name}/ (skipped: build or dependency directory)"));
            } else {
                directories.push(format!("{name}/"));
            }
        } else {
            files.push(name);
        }
    }
    let _ = root;
    directories.sort();
    files.sort();
    let mut out = directories;
    out.extend(files);
    let truncated = out.len() > limit;
    out.truncate(limit);
    (out, truncated)
}
