//! `piton tether --reinstall` (also `piton update`) — reinstall packages from the
//! dependencies in the configuration.
//!
//! The update reads `piton.config.pi`, not the tethers directory. The
//! dependency list tells which packages the project uses. An installed package
//! that the project does not use now is for `piton remove`, not for this command.
//!
//! Before it replaces a package, the command checks that the files on disk
//! are the same as the installed files. An edited package contains work.
//! The only safe answer is to keep it and report it. With `--force`, the
//! command discards the work. Then it still reports the discarded work.
//!
//! `--diff` shows what each update changed, file by file.

use piton_compile::packages::Lock;

use anstream::println;

use crate::style::{self, paint};
use crate::commands::tether::{fail, report_config_errors};
use crate::packages::Installer;
use crate::{project, report, EXIT_ERRORS, EXIT_SUCCESS};

pub fn run(requested: &[String], force: bool, diff: bool) -> u8 {
    let (configured, diagnostics) = project::current();
    if report_config_errors(&configured, &diagnostics) {
        return EXIT_ERRORS;
    }

    if configured.config_path.is_none() {
        report::fail("no piton.config.pi, so there is no dependency list to update from");
        return EXIT_ERRORS;
    }

    let lock = Lock::load(&configured.root);

    // A name on the command line selects a package. The name is the installed
    // name, not the source repository. The user sees this name in `tethers/`.
    let wanted: Vec<_> = configured
        .dependencies
        .iter()
        .filter(|dependency| {
            if requested.is_empty() {
                return true;
            }
            requested.iter().any(|name| {
                *name == dependency.source
                    || *name == dependency.default_name()
                    || lock
                        .packages
                        .iter()
                        .any(|entry| entry.name == *name && entry.source == dependency.source)
            })
        })
        .cloned()
        .collect();

    if wanted.is_empty() {
        if configured.dependencies.is_empty() {
            println!("no dependencies are declared in piton.config.pi");
            return EXIT_SUCCESS;
        }
        report::fail(format!(
            "no declared dependency matches {}",
            requested.join(", ")
        ));
        report::help(format_args!("declared dependencies are {}", configured
                .dependencies
                .iter()
                .map(|dependency| dependency.source.clone())
                .collect::<Vec<_>>()
                .join(", ")));
        return EXIT_ERRORS;
    }

    let before = lock.clone();
    let mut installer = Installer::new(&configured.root, lock);
    installer.force = force;
    installer.diff = diff;
    for dependency in &wanted {
        if let Err(failure) = installer.add(dependency, None) {
            // When local edits stop an update, the update still shows them.
            for (name, edits) in &installer.edited {
                match edits {
                    Ok(changes) => {
                        let files = changes.len();
                        println!(
                            "{} {} {}",
                            paint(style::WARNING, "edited"),
                            paint(style::NAME, name),
                            paint(
                                style::DIM,
                                format!(
                                    "({files} {} changed since it was installed)",
                                    report::plural(files, "file", "files")
                                )
                            )
                        );
                        crate::diff::print(&format!("tethers/{name}"), changes);
                    }
                    Err(problem) => report::warn(format_args!(
                        "cannot show the local changes to `{name}`: {}",
                        problem.message
                    )),
                }
            }
            let _ = std::fs::remove_dir_all(&installer.scratch);
            if !installer.edited.is_empty() {
                report::stopped("nothing was updated");
            }
            return fail(failure);
        }
    }
    let (lock, placed, warnings) = match installer.finish() {
        Ok(result) => result,
        Err(failure) => return fail(failure),
    };

    if let Err(error) = lock.save(&configured.root) {
        report::fail(format!("cannot write the package lock file: {error}"));
        return EXIT_ERRORS;
    }

    for warning in &warnings {
        report::warn(format_args!("{warning}"));
    }

    let mut changed = 0usize;
    for package in &placed {
        let was = before.get(&package.name);
        // A plain directory has no commits. Thus it changed when its files
        // changed.
        let moved = was.is_none_or(|entry| {
            entry.commit != package.commit
                || (package.commit.is_none()
                    && lock.get(&package.name).map(|now| &now.files) != Some(&entry.files))
        });
        if moved && package.commit.is_none() {
            changed += 1;
            println!(
                "{} {} from {}",
                paint(style::SUCCESS, "updated"),
                paint(style::NAME, &package.name),
                package.source
            );
        } else if moved {
            changed += 1;
            let from = was
                .and_then(|entry| entry.commit.as_deref())
                .map(short)
                .unwrap_or_else(|| "nothing".to_string());
            println!(
                "{} {} from {from} to {}",
                paint(style::SUCCESS, "updated"),
                paint(style::NAME, &package.name),
                package.commit.as_deref().map(short).unwrap_or_else(|| "?".to_string())
            );
        } else if package.discarded.is_some() {
            changed += 1;
            let to = match package.commit {
                Some(_) => package.pin.to_string(),
                None => format!("what {} holds", package.source),
            };
            println!(
                "{} {} to {to}",
                paint(style::SUCCESS, "restored"),
                paint(style::NAME, &package.name)
            );
        } else {
            let state = match package.commit {
                Some(_) => format!("is already at {}", package.pin),
                None => format!("is already what {} holds", package.source),
            };
            println!("{} {}", paint(style::NAME, &package.name), paint(style::DIM, state));
        }
        if diff {
            // The command shows this also when there is no change. Thus an
            // empty diff is an answer. It does not look like a flag without
            // effect.
            let files = package.changes.len();
            println!(
                "  {}",
                paint(
                    style::DIM,
                    match files {
                        0 => "no files changed".to_string(),
                        _ => format!("{files} {} changed:", report::plural(files, "file", "files")),
                    }
                )
            );
            crate::diff::print(&format!("tethers/{}", package.name), &package.changes);
        }
        if let Some(discarded) = &package.discarded {
            report::warn(format_args!(
                "discarded the local changes to `{}` ({discarded})",
                package.name
            ));
        }
    }
    let outcome = format!(
        "{} of {} {} changed",
        changed,
        placed.len(),
        report::plural(placed.len(), "package", "packages")
    );
    println!("{}", paint(style::HEADING, outcome));

    EXIT_SUCCESS
}

/// A commit, shortened in the same way as git.
fn short(commit: &str) -> String {
    commit.chars().take(8).collect()
}
