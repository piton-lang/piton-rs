//! This module writes the output of a build.
//!
//! No part of a build writes files itself. The renderer and each plugin with
//! a build return the files that they will write. This module checks all
//! of these files together and writes them. It records the files that it
//! wrote. It removes the files that an earlier build wrote and this build did
//! not write. Thus each producer has the same guarantees:
//! - Paths stay in the project and in the area that each producer can write.
//! - Two producers never write the same file.
//! - The build never overwrites or deletes a file that it did not write.
//! - A build that stops never leaves half a file.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};

use globset::GlobSet;

/// The file where the build records the files that it owns. It is relative
/// to the project root.
pub const MANIFEST: &str = ".piton/manifest.json";

/// One file that a build writes.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputFile {
    /// Relative to the project root, with forward slashes.
    pub path: String,
    pub data: Vec<u8>,
    /// Tells if the execute permission is necessary. A copied script uses it.
    pub executable: bool,
    /// The source of the file, for diagnostics. It is an anchor or a source
    /// file.
    pub origin: String,
    /// The producer of the file. It is `renderer` or the name of a plugin.
    pub owner: String,
    /// A short description for `--dry-run`, for example `skill, claude-code`.
    pub label: String,
    /// The preview of the editor uses this name to select outputs. An example
    /// is a Belay target id. It is None when the producer gives no name.
    pub group: Option<String>,
}

/// All the files that one build writes.
#[derive(Debug, Clone, Default)]
pub struct BuildPlan {
    pub files: Vec<OutputFile>,
    /// The labels that the manifest records, for example the documentation
    /// date of each target. They are in the order that the producers gave.
    pub targets: Vec<(String, String)>,
}

/// A path in the form that the manifest and the checks use.
pub fn slash(path: &Path) -> String {
    path.components()
        .filter_map(|component| match component {
            Component::Normal(part) => Some(part.to_string_lossy().to_string()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("/")
}

/// Tells if a path from a producer stays in the project. The path must be
/// relative, must have no `..`, and must not be empty.
pub fn is_safe(path: &str) -> bool {
    let candidate = Path::new(path);
    !path.is_empty()
        && !candidate.is_absolute()
        && candidate
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir))
}

/// Tells if `path`, which is below `root` as text, is also below `root` after
/// the system resolves its symbolic links. The part of the path that does not
/// exist stays as text.
pub fn resolves_inside(root: &Path, path: &Path) -> bool {
    let Ok(root) = piton_core::paths::canonicalize(&root) else {
        return false;
    };
    let mut existing = path;
    let mut rest = Vec::new();
    let resolved = loop {
        match piton_core::paths::canonicalize(&existing) {
            Ok(resolved) => break resolved,
            Err(_) => match (existing.file_name(), existing.parent()) {
                (Some(name), Some(parent)) => {
                    rest.push(name.to_os_string());
                    existing = parent;
                }
                _ => return false,
            },
        }
    };
    let full = rest.into_iter().rev().fold(resolved, |path, part| path.join(part));
    full.starts_with(&root)
}

/// The first part of `relative` below `root` that is a symbolic link, with
/// forward slashes. A write through it can go to another place. The function
/// stops at the first part that does not exist.
pub fn symbolic_link_on(root: &Path, relative: &str) -> Option<String> {
    let mut current = root.to_path_buf();
    let mut parts = Vec::new();
    for component in Path::new(relative).components() {
        let Component::Normal(part) = component else { continue };
        current.push(part);
        parts.push(part.to_string_lossy().to_string());
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => return Some(parts.join("/")),
            Ok(_) => {}
            Err(_) => return None,
        }
    }
    None
}

/// Finds the problems in a plan before this module writes a file. `outputs`
/// gives the permitted paths of each producer. A producer with no entry can
/// write to all of the project. Only the renderer and the producers of the
/// compiler have no entry. `previous` holds the records of the manifest from
/// the last build.
// piton: PluginBuild.writing
pub fn check(
    plan: &BuildPlan,
    root: &Path,
    previous: &BTreeSet<String>,
    outputs: &dyn Fn(&str) -> Option<GlobSet>,
) -> Vec<String> {
    let mut problems = Vec::new();
    let mut seen: BTreeMap<&str, &OutputFile> = BTreeMap::new();
    let mut allowed: BTreeMap<&str, Option<GlobSet>> = BTreeMap::new();
    for file in &plan.files {
        if !is_safe(&file.path) {
            problems.push(format!(
                "{} plans `{}`, which is outside the project",
                producer(&file.owner),
                file.path
            ));
            continue;
        }
        let globs = allowed.entry(&file.owner).or_insert_with(|| outputs(&file.owner));
        if let Some(globs) = globs {
            if !globs.is_match(&file.path) {
                problems.push(format!(
                    "{} plans `{}`, which is not among the outputs its declaration lists under capabilities.outputs",
                    producer(&file.owner),
                    file.path
                ));
                continue;
            }
        }
        match seen.get(file.path.as_str()) {
            Some(earlier) if earlier.owner != file.owner => problems.push(format!(
                "{} and {} both plan `{}`",
                producer(&earlier.owner),
                producer(&file.owner),
                file.path
            )),
            Some(earlier) if earlier.data != file.data => problems.push(format!(
                "{} plans `{}` twice, with different contents",
                producer(&file.owner),
                file.path
            )),
            Some(_) => {}
            None => {
                seen.insert(&file.path, file);
                // piton: PluginBuild.writing
                if let Some(link) = symbolic_link_on(root, &file.path) {
                    problems.push(format!(
                        "{} plans `{}`, which goes through the symbolic link `{link}`, and a build never writes through one",
                        producer(&file.owner),
                        file.path
                    ));
                    continue;
                }
                // A dangling symbolic link is also a file of the user.
                if std::fs::symlink_metadata(root.join(&file.path)).is_ok() && !previous.contains(&file.path) {
                    problems.push(format!(
                        "{} plans `{}`, which exists and wasn't written by a build; move it, or delete it if it is not needed",
                        producer(&file.owner),
                        file.path
                    ));
                }
            }
        }
    }
    problems
}

fn producer(owner: &str) -> String {
    if owner == "renderer" {
        "the renderer".to_string()
    } else {
        format!("plugin `{owner}`")
    }
}

/// The files to write. When the plan has a path two times with the same
/// contents, this function keeps one of them.
fn unique(plan: &BuildPlan) -> Vec<&OutputFile> {
    let mut seen = BTreeSet::new();
    plan.files
        .iter()
        .filter(|file| seen.insert(file.path.as_str()))
        .collect()
}

/// All the paths that the plan writes. The list is in sorted order, and each
/// path is there one time.
pub fn paths(plan: &BuildPlan) -> Vec<String> {
    plan.files
        .iter()
        .map(|file| file.path.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Writes a checked plan and returns the written paths. This function does
/// not touch a file with the same contents. Thus its timestamp keeps its
/// sense. This function writes each file to a temporary file next to it.
/// Then it renames the temporary file to the final path. Thus a build that
/// stops never leaves half a file.
// piton: PluginBuild.writing
pub fn write(plan: &BuildPlan, root: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut written = Vec::new();
    for file in unique(plan) {
        if let Some(link) = symbolic_link_on(root, &file.path) {
            return Err(std::io::Error::other(format!(
                "`{}` goes through the symbolic link `{link}`",
                file.path
            )));
        }
        let destination = root.join(&file.path);
        if let Some(parent) = destination.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let unchanged = std::fs::read(&destination)
            .map(|existing| existing == file.data)
            .unwrap_or(false);
        if !unchanged {
            let staging = destination.with_file_name(format!(
                ".{}.piton-staging",
                destination
                    .file_name()
                    .map(|name| name.to_string_lossy().to_string())
                    .unwrap_or_default()
            ));
            std::fs::write(&staging, &file.data)?;
            if let Err(error) = std::fs::rename(&staging, &destination) {
                let _ = std::fs::remove_file(&staging);
                return Err(error);
            }
        }
        if file.executable {
            make_executable(&destination)?;
        }
        written.push(PathBuf::from(&file.path));
    }
    Ok(written)
}

/// Sets the execute bits that a copied script had.
#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mut permissions = std::fs::metadata(path)?.permissions();
    let mode = permissions.mode();
    if mode & 0o111 != 0o111 {
        permissions.set_mode(mode | ((mode & 0o444) >> 2));
        std::fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn make_executable(_path: &Path) -> std::io::Result<()> {
    Ok(())
}

/// Removes the files that the previous build wrote and this build does not
/// write. It also removes the directories that become empty. It examines
/// only the paths that the manifest records. Thus it never deletes a file
/// that the build did not write.
// piton: PluginBuild.manifest
pub fn clean_stale(previous: &BTreeSet<String>, plan: &BuildPlan, root: &Path) -> Vec<PathBuf> {
    let current: BTreeSet<String> = paths(plan).into_iter().collect();
    let mut removed = Vec::new();
    for path in previous {
        // The build never wrote a symbolic link. Thus it does not remove one
        // or a file behind one.
        if current.contains(path) || !is_safe(path) || symbolic_link_on(root, path).is_some() {
            continue;
        }
        let target = root.join(path);
        if target.is_file() && std::fs::remove_file(&target).is_ok() {
            prune_empty_parents(root, Path::new(path));
            removed.push(PathBuf::from(path));
        }
    }
    removed
}

fn prune_empty_parents(root: &Path, relative: &Path) {
    let mut current = relative.parent();
    while let Some(directory) = current {
        if directory.as_os_str().is_empty() {
            break;
        }
        if std::fs::remove_dir(root.join(directory)).is_err() {
            break;
        }
        current = directory.parent();
    }
}

/// The manifest for a plan, `{"generated": [paths], "targets": {id: label}}`.
/// The paths are in order.
// piton: PluginBuild.manifest
// piton: PluginBuild.determinism
pub fn manifest(plan: &BuildPlan) -> String {
    let quote = |text: &str| serde_json::Value::String(text.to_string()).to_string();
    let paths = paths(plan);
    let mut out = String::from("{\n  \"generated\": [\n");
    for (index, path) in paths.iter().enumerate() {
        out.push_str("    ");
        out.push_str(&quote(path));
        if index + 1 < paths.len() {
            out.push(',');
        }
        out.push('\n');
    }
    out.push_str("  ]");
    if !plan.targets.is_empty() {
        out.push_str(",\n  \"targets\": {\n");
        for (index, (id, label)) in plan.targets.iter().enumerate() {
            out.push_str("    ");
            out.push_str(&quote(id));
            out.push_str(": ");
            out.push_str(&quote(label));
            if index + 1 < plan.targets.len() {
                out.push(',');
            }
            out.push('\n');
        }
        out.push_str("  }");
    }
    out.push_str("\n}\n");
    out
}

/// The paths that a manifest document records.
pub fn manifest_paths(document: &str) -> BTreeSet<String> {
    serde_json::from_str::<serde_json::Value>(document)
        .ok()
        .and_then(|value| value.get("generated").cloned())
        .and_then(|generated| generated.as_array().cloned())
        .map(|items| {
            items
                .iter()
                .filter_map(|item| item.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// The records of the last build. It is empty when there is no manifest.
pub fn previous(root: &Path) -> BTreeSet<String> {
    std::fs::read_to_string(root.join(MANIFEST))
        .map(|text| manifest_paths(&text))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, owner: &str, data: &str) -> OutputFile {
        OutputFile {
            path: path.into(),
            data: data.as_bytes().to_vec(),
            executable: false,
            origin: "X".into(),
            owner: owner.into(),
            label: String::new(),
            group: None,
        }
    }

    fn globs(patterns: &[&str]) -> GlobSet {
        let mut builder = globset::GlobSetBuilder::new();
        for pattern in patterns {
            builder.add(globset::GlobBuilder::new(pattern).literal_separator(true).build().unwrap());
        }
        builder.build().unwrap()
    }

    #[test]
    fn a_plan_is_checked_whole() {
        let root = Path::new("/nonexistent-piton-output-test");
        let plan = BuildPlan {
            files: vec![
                file("../escape.md", "docs", "a"),
                file("notes/x.md", "docs", "a"),
                file("docs/a.md", "docs", "a"),
                file("docs/a.md", "docs", "a"),
                file("docs/b.md", "docs", "1"),
                file("docs/b.md", "docs", "2"),
                file("docs/c.md", "other", "c"),
                file("docs/c.md", "docs", "c"),
            ],
            targets: Vec::new(),
        };
        let outputs = |owner: &str| (owner == "docs").then(|| globs(&["docs/**"]));
        let problems = check(&plan, root, &BTreeSet::new(), &outputs);
        assert_eq!(problems.len(), 4, "{problems:#?}");
        assert!(problems[0].contains("outside the project"));
        assert!(problems[1].contains("not among the outputs"));
        assert!(problems[2].contains("twice, with different contents"));
        assert!(problems[3].contains("plugin `other` and plugin `docs` both plan"));
    }

    #[test]
    #[cfg(unix)]
    fn a_build_never_writes_or_removes_through_a_symbolic_link() {
        let base = std::env::temp_dir().join(format!("piton-output-links-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("project");
        let elsewhere = base.join("elsewhere");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&elsewhere).unwrap();
        std::fs::write(elsewhere.join("kept.md"), "theirs").unwrap();
        std::os::unix::fs::symlink(&elsewhere, root.join("out")).unwrap();
        std::os::unix::fs::symlink(elsewhere.join("missing.md"), root.join("dangling.md")).unwrap();

        let plan = BuildPlan {
            files: vec![file("out/a.md", "x", "A"), file("dangling.md", "x", "B")],
            targets: Vec::new(),
        };
        let problems = check(&plan, &root, &BTreeSet::new(), &|_: &str| None);
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(problems[0].contains("symbolic link `out`"), "{problems:#?}");
        assert!(problems[1].contains("symbolic link `dangling.md`"), "{problems:#?}");
        assert!(write(&plan, &root).is_err());
        assert!(!elsewhere.join("a.md").exists() && !elsewhere.join("missing.md").exists());

        // The manifest can name a path behind a link. Cleanup leaves it.
        let previous: BTreeSet<String> = ["out/kept.md", "dangling.md"].iter().map(|p| p.to_string()).collect();
        let empty = BuildPlan::default();
        assert!(clean_stale(&previous, &empty, &root).is_empty());
        assert!(elsewhere.join("kept.md").exists());
        assert!(std::fs::symlink_metadata(root.join("dangling.md")).is_ok());

        assert!(resolves_inside(&root, &root.join("new/file.md")));
        assert!(!resolves_inside(&root, &root.join("out/kept.md")));
        assert!(!resolves_inside(&root, &root.join("out/new/file.md")));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn manifests_round_trip_in_belays_format() {
        let plan = BuildPlan {
            files: vec![file("b.md", "x", ""), file("a.md", "x", ""), file("a.md", "x", "")],
            targets: vec![("claude-code".into(), "2026-09-21".into())],
        };
        let document = manifest(&plan);
        assert_eq!(
            document,
            "{\n  \"generated\": [\n    \"a.md\",\n    \"b.md\"\n  ],\n  \"targets\": {\n    \"claude-code\": \"2026-09-21\"\n  }\n}\n"
        );
        assert_eq!(manifest_paths(&document).into_iter().collect::<Vec<_>>(), ["a.md", "b.md"]);
    }

    #[test]
    fn writing_is_whole_and_cleanup_only_takes_what_was_written() {
        let root = std::env::temp_dir().join(format!("piton-output-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("keep")).unwrap();
        std::fs::write(root.join("keep/mine.md"), "user").unwrap();

        let first = BuildPlan {
            files: vec![file("out/a.md", "x", "A"), file("out/deep/b.md", "x", "B")],
            targets: Vec::new(),
        };
        write(&first, &root).unwrap();
        assert_eq!(std::fs::read_to_string(root.join("out/deep/b.md")).unwrap(), "B");

        let previous: BTreeSet<String> =
            ["out/a.md", "out/deep/b.md", "keep/mine.md", "../outside.md"].iter().map(|p| p.to_string()).collect();
        let second = BuildPlan { files: vec![file("out/a.md", "x", "A2")], targets: Vec::new() };
        write(&second, &root).unwrap();
        let mut removed = clean_stale(&previous, &second, &root);
        removed.sort();
        // The manifest says that the build owns keep/mine.md. Thus the build
        // removes it. The build never touches a path outside the project.
        assert_eq!(removed, [PathBuf::from("keep/mine.md"), PathBuf::from("out/deep/b.md")]);
        assert!(!root.join("out/deep").exists(), "empty directories are pruned");
        assert_eq!(std::fs::read_to_string(root.join("out/a.md")).unwrap(), "A2");
        let _ = std::fs::remove_dir_all(&root);
    }
}
