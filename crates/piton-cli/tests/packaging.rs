//! End-to-end tests for the four package commands.
//!
//! Each test builds a real git repository in a temporary directory. It
//! tethers the repository into a real project. These tests examine the part
//! that a fake cannot replace. That part is the clone, the un-git, the lock
//! file of the install, and the refusal to overwrite edited files.
//!
//! When the machine does not have git, the tests do not run. Without git,
//! there is no package source.

use std::path::{Path, PathBuf};
use std::process::Command;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_piton"))
}

fn git_available() -> bool {
    Command::new("git")
        .arg("--version")
        .output()
        .is_ok_and(|output| output.status.success())
}

struct Sandbox {
    dir: PathBuf,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        let dir = std::env::temp_dir().join(format!("piton-packaging-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        // The real path: a temporary directory can be behind a link, as on macOS.
        let dir = piton_compile::paths::canonicalize(&dir).expect("real path");
        Sandbox { dir }
    }

    fn repo(&self) -> PathBuf {
        self.dir.join("repo")
    }

    fn app(&self) -> PathBuf {
        self.dir.join("app")
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, contents).expect("write");
    }

    fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.dir.join(relative))
            .unwrap_or_else(|_| panic!("missing {relative}"))
    }

    fn exists(&self, relative: &str) -> bool {
        self.dir.join(relative).exists()
    }

    /// Runs `piton` in the consumer project.
    fn piton(&self, args: &[&str]) -> (String, String, i32) {
        let output = Command::new(binary())
            .args(args)
            .current_dir(self.app())
            .output()
            .expect("run piton");
        (
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
            output.status.code().unwrap_or(-1),
        )
    }

    fn git(&self, directory: &Path, args: &[&str]) {
        let output = Command::new("git")
            .args(args)
            .current_dir(directory)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }

    fn commit(&self, message: &str) {
        let repo = self.repo();
        self.git(&repo, &["add", "-A"]);
        self.git(
            &repo,
            &[
                "-c",
                "user.email=test@example.test",
                "-c",
                "user.name=Test",
                "commit",
                "-qm",
                message,
            ],
        );
    }

    /// The source path that the app declares for its dependency.
    fn source(&self) -> String {
        self.repo().to_string_lossy().to_string()
    }
}

/// A repository that publishes one package with the name `dep-lib`, and a
/// project that imports it.
fn fixture(name: &str) -> Option<Sandbox> {
    if !git_available() {
        eprintln!("skipped: git is not installed, so there is no package source to clone");
        return None;
    }
    let sandbox = Sandbox::new(name);

    sandbox.write(
        "repo/piton.config.pi",
        "use @piton/config
use @piton/packaging

export piton-config Dep:
    root: ./spec
    entry: ./spec/index.pi

    packages:
        - {DepPackage}

piton-package DepPackage:
    name: dep-lib
    root: ./spec
",
    );
    sandbox.write("repo/spec/index.pi", "from ./Anchors export Button\n");
    sandbox.write(
        "repo/spec/Anchors.pi",
        "export anchor Button as button:\n    label: Save\n",
    );
    // This file is outside the package root. The install must not copy it.
    sandbox.write("repo/README.md", "not part of the package\n");
    sandbox.git(&sandbox.repo(), &["init", "-q", "."]);
    sandbox.commit("one");

    sandbox.write(
        "app/piton.config.pi",
        &format!(
            "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi

    dependencies:
        - {}
",
            sandbox.source()
        ),
    );
    sandbox.write(
        "app/spec/index.pi",
        "use dep-lib

from dep-lib import Button

export anchor Screen:
    primary: {Button}

button Cancel:
    label: Cancel
",
    );
    Some(sandbox)
}

#[test]
fn tethering_installs_the_published_package_without_its_repository() {
    let Some(sandbox) = fixture("tether") else {
        return;
    };
    let (stdout, stderr, code) = sandbox.piton(&["tether", &sandbox.source()]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("tethers/dep-lib"), "{stdout}");

    // The install copied the package root, not the full repository.
    assert!(sandbox.exists("app/tethers/dep-lib/index.pi"));
    assert!(sandbox.exists("app/tethers/dep-lib/Anchors.pi"));
    assert!(!sandbox.exists("app/tethers/dep-lib/README.md"));
    assert!(!sandbox.exists("app/tethers/dep-lib/.git"));
    assert!(!sandbox.exists("app/tethers/dep-lib/piton.config.pi"));

    let lock = sandbox.read("app/.piton/tether.lock");
    assert!(lock.contains("\"name\": \"dep-lib\""), "{lock}");
    assert!(lock.contains("\"index.pi\""), "{lock}");

    // Also, the project compiles with it, through the package name.
    let (stdout, stderr, code) = sandbox.piton(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"label\": \"Save\""), "{stdout}");
}

#[test]
fn updating_moves_a_package_to_the_newest_commit() {
    let Some(sandbox) = fixture("update") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);

    sandbox.write(
        "repo/spec/Anchors.pi",
        "export anchor Button as button:\n    label: Submit\n",
    );
    sandbox.commit("two");

    let (stdout, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("updated dep-lib"), "{stdout}");
    assert!(sandbox.read("app/tethers/dep-lib/Anchors.pi").contains("Submit"));

    // A second run reports no change. It does not write the tree again.
    let (stdout, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("0 of 1 package changed"), "{stdout}");
}

#[test]
fn an_edited_package_is_not_overwritten() {
    let Some(sandbox) = fixture("edited") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);

    let edited = "export anchor Button as button:\n    label: Edited locally\n";
    sandbox.write("app/tethers/dep-lib/Anchors.pi", edited);

    sandbox.write(
        "repo/spec/Anchors.pi",
        "export anchor Button as button:\n    label: Submit\n",
    );
    sandbox.commit("two");

    let (_, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 1, "an edited package must not be replaced");
    assert!(stderr.contains("has been modified"), "{stderr}");
    assert!(stderr.contains("untether"), "{stderr}");
    assert_eq!(sandbox.read("app/tethers/dep-lib/Anchors.pi"), edited);

    // With a diff, the refusal still shows the edit. It compares the installed
    // file with the current file on disk.
    let (stdout, stderr, code) = sandbox.piton(&["update", "--diff"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("has been modified"), "{stderr}");
    assert!(stdout.contains("edited dep-lib (1 file changed since it was installed)"), "{stdout}");
    assert!(stdout.contains("2   │-    label: Save"), "{stdout}");
    assert!(stdout.contains("  2 │+    label: Edited locally"), "{stdout}");
    assert_eq!(sandbox.read("app/tethers/dep-lib/Anchors.pi"), edited);

    // The removal fails for the same reason.
    let (_, stderr, code) = sandbox.piton(&["remove", "dep-lib"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(sandbox.exists("app/tethers/dep-lib/Anchors.pi"));
}

#[test]
fn a_forced_update_discards_the_edits_and_shows_the_diff() {
    let Some(sandbox) = fixture("forced") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);
    sandbox.write(
        "app/tethers/dep-lib/Anchors.pi",
        "export anchor Button as button:\n    label: Edited locally\n",
    );
    sandbox.write(
        "repo/spec/Anchors.pi",
        "export anchor Button as button:\n    label: Submit\n",
    );
    sandbox.commit("two");

    let (stdout, stderr, code) = sandbox.piton(&["update", "--force", "--diff"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(sandbox.read("app/tethers/dep-lib/Anchors.pi").contains("Submit"));
    // The command reports the discarded edits...
    assert!(stderr.contains("discarded the local changes to `dep-lib`"), "{stderr}");
    assert!(stderr.contains("Anchors.pi"), "{stderr}");
    // ...and the diff goes from the old file on disk to the new file.
    assert!(stdout.contains("1 file changed:"), "{stdout}");
    assert!(stdout.contains("\ntethers/dep-lib/Anchors.pi\n"), "{stdout}");
    // Each line shows its old and new line number. Context shows the two
    // numbers. A removed line shows only the old. An added line shows only the
    // new.
    assert!(stdout.contains("1 1 │ export anchor Button as button:"), "{stdout}");
    assert!(stdout.contains("2   │-    label: Edited locally"), "{stdout}");
    assert!(stdout.contains("  2 │+    label: Submit"), "{stdout}");

    // When there are no edits and no new files, a diff shows nothing.
    let (stdout, stderr, code) = sandbox.piton(&["update", "--diff"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stdout.contains("│"), "{stdout}");
    assert!(stdout.contains("no files changed"), "{stdout}");
}

#[test]
fn untethering_moves_the_package_and_rewrites_what_named_it() {
    let Some(sandbox) = fixture("untether") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);
    sandbox.write(
        "app/spec/index.pi",
        "use dep-lib

from dep-lib import Button
from dep-lib/Anchors import Button ButtonAgain

export anchor Screen:
    primary: {Button}
    again: {ButtonAgain}

button Cancel:
    label: Cancel
",
    );

    let (stdout, stderr, code) = sandbox.piton(&["untether", "dep-lib"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("spec/untethered/dep-lib"), "{stdout}");
    assert!(!sandbox.exists("app/tethers"), "the tethers directory was pruned");
    assert!(sandbox.exists("app/spec/untethered/dep-lib/Anchors.pi"));

    let rewritten = sandbox.read("app/spec/index.pi");
    assert!(rewritten.contains("use /untethered/dep-lib\n"), "{rewritten}");
    assert!(
        rewritten.contains("from /untethered/dep-lib import Button\n"),
        "{rewritten}"
    );
    // The deeper path keeps all the text after the package name.
    assert!(
        rewritten.contains("from /untethered/dep-lib/Anchors import Button ButtonAgain"),
        "{rewritten}"
    );
    assert!(!rewritten.contains("dep-lib\n") || !rewritten.contains("use dep-lib"));

    assert!(sandbox
        .read("app/.piton/tether.lock")
        .contains("\"packages\": []"));

    let (stdout, stderr, code) = sandbox.piton(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"label\": \"Save\""), "{stdout}");
}

#[test]
fn untethering_can_rename_and_can_leave_imports_alone() {
    let Some(sandbox) = fixture("untether-as") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);

    let before = sandbox.read("app/spec/index.pi");
    let (stdout, stderr, code) =
        sandbox.piton(&["untether", "dep-lib", "--as", "vendor/buttons", "--no-rewrite"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("spec/untethered/vendor/buttons"), "{stdout}");
    assert!(sandbox.exists("app/spec/untethered/vendor/buttons/index.pi"));
    // The command changed no file. It lists the imports that still name it.
    assert_eq!(sandbox.read("app/spec/index.pi"), before);
    assert!(stdout.contains("still name"), "{stdout}");
}

#[test]
fn removing_refuses_while_something_still_imports_it() {
    let Some(sandbox) = fixture("remove") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);

    let (_, stderr, code) = sandbox.piton(&["remove", "dep-lib"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("still imported"), "{stderr}");
    assert!(sandbox.exists("app/tethers/dep-lib/index.pi"));

    sandbox.write("app/spec/index.pi", "export anchor Screen:\n    primary: none\n");
    let (stdout, stderr, code) = sandbox.piton(&["remove", "dep-lib"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("removed dep-lib"), "{stdout}");
    assert!(!sandbox.exists("app/tethers"));
    // Also, it is not in the configuration now. Thus no update installs it
    // again.
    assert!(stdout.contains("dropped"), "{stdout}");
}

#[test]
fn a_repository_without_configuration_installs_whole() {
    if !git_available() {
        eprintln!("skipped: git is not installed");
        return;
    }
    let sandbox = Sandbox::new("bare");
    sandbox.write("repo/index.pi", "from ./Thing export Thing\n");
    sandbox.write("repo/Thing.pi", "export anchor Thing:\n    kind: bare\n");
    sandbox.git(&sandbox.repo(), &["init", "-q", "."]);
    sandbox.commit("one");

    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi
",
    );
    sandbox.write(
        "app/spec/index.pi",
        "from repo import Thing\n\nexport anchor Uses:\n    it: {Thing}\n",
    );

    let (stdout, stderr, code) = sandbox.piton(&["tether", &sandbox.source()]);
    assert_eq!(code, 0, "{stderr}");
    // The name comes from the repository, because no other source gave a name.
    assert!(stdout.contains("tethers/repo"), "{stdout}");
    assert!(sandbox.exists("app/tethers/repo/index.pi"));

    let (stdout, stderr, code) = sandbox.piton(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"kind\": \"bare\""), "{stdout}");
}

/// Commits all files in `directory` with a fixed date. Thus the newest of two
/// commits does not change with the speed of the test.
fn commit_at(directory: &Path, message: &str, date: &str) {
    for args in [
        &["add", "-A"][..],
        &[
            "-c",
            "user.email=t@example.test",
            "-c",
            "user.name=T",
            "commit",
            "-qm",
            message,
        ],
    ] {
        let output = Command::new("git")
            .args(args)
            .current_dir(directory)
            .env("GIT_AUTHOR_DATE", date)
            .env("GIT_COMMITTER_DATE", date)
            .output()
            .expect("run git");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn a_package_dependency_is_installed_flat_and_project_dependencies_are_not() {
    if !git_available() {
        eprintln!("skipped: git is not installed");
        return;
    }
    let sandbox = Sandbox::new("transitive");

    // The dependencies of the published package.
    let base = sandbox.dir.join("base");
    sandbox.write("base/index.pi", "export anchor Base:\n    depth: 1\n");
    sandbox.git(&base, &["init", "-q", "."]);
    commit_at(&base, "one", "2026-01-01T00:00:00Z");

    // The dependencies for work on the repository. Its users do not use them.
    let tooling = sandbox.dir.join("tooling");
    sandbox.write("tooling/index.pi", "export anchor Tooling:\n    depth: 1\n");
    sandbox.git(&tooling, &["init", "-q", "."]);
    commit_at(&tooling, "one", "2026-01-01T00:00:00Z");

    sandbox.write(
        "repo/piton.config.pi",
        &format!(
            "use @piton/config
use @piton/packaging

export piton-config Repo:
    root: ./spec

    packages:
        - {{Middle}}

    dependencies:
        - {}

piton-package Middle:
    name: middle
    root: ./spec

    dependencies:
        - {}
",
            tooling.to_string_lossy(),
            base.to_string_lossy()
        ),
    );
    sandbox.write("repo/spec/index.pi", "export anchor Middle:\n    depth: 2\n");
    sandbox.git(&sandbox.repo(), &["init", "-q", "."]);
    sandbox.commit("one");

    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
",
    );
    sandbox.write("app/spec/index.pi", "export anchor App:\n    depth: 3\n");

    let (stdout, stderr, code) = sandbox.piton(&["tether", &sandbox.source()]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("tethers/middle"), "{stdout}");
    assert!(stdout.contains("tethers/base"), "{stdout}");
    // Flat. The dependency of the package is next to the package, not in it.
    assert!(sandbox.exists("app/tethers/base/index.pi"));
    assert!(!sandbox.exists("app/tethers/middle/tethers"));
    // Also, the project dependency of the repository stayed in its location.
    assert!(!sandbox.exists("app/tethers/tooling"), "{stdout}");
}

#[test]
fn two_packages_asking_for_different_versions_get_the_newest_and_a_warning() {
    if !git_available() {
        eprintln!("skipped: git is not installed");
        return;
    }
    let sandbox = Sandbox::new("conflict");

    // A shared repository with two commits, the first one tagged.
    let shared = sandbox.dir.join("shared");
    sandbox.write("shared/index.pi", "export anchor Shared:\n    version: one\n");
    sandbox.git(&shared, &["init", "-q", "."]);
    commit_at(&shared, "one", "2026-01-01T00:00:00Z");
    sandbox.git(&shared, &["tag", "v1"]);
    sandbox.write("shared/index.pi", "export anchor Shared:\n    version: two\n");
    commit_at(&shared, "two", "2026-02-01T00:00:00Z");

    // The package that the project tethers pins the tag. The project does not
    // pin it. Thus the two declarations do not agree.
    sandbox.write(
        "repo/piton.config.pi",
        &format!(
            "use @piton/config
use @piton/packaging

export piton-config Repo:
    root: ./spec

    packages:
        - {{Middle}}

piton-package Middle:
    name: middle
    root: ./spec

    dependencies:
        - {}
            tag: v1
",
            shared.to_string_lossy()
        ),
    );
    sandbox.write("repo/spec/index.pi", "export anchor Middle:\n    depth: 2\n");
    sandbox.git(&sandbox.repo(), &["init", "-q", "."]);
    sandbox.commit("one");

    sandbox.write(
        "app/piton.config.pi",
        &format!(
            "use @piton/config

export piton-config App:
    root: ./spec

    dependencies:
        - {}
        - {}
",
            sandbox.source(),
            shared.to_string_lossy()
        ),
    );
    sandbox.write("app/spec/index.pi", "export anchor App:\n    depth: 3\n");

    let (_, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stderr.contains("is required at") && stderr.contains("newest commit"),
        "the disagreement was not reported: {stderr}"
    );

    // The install has one copy, from the newest commit. That is `two` on the
    // default branch, not the older tagged `one`.
    assert!(
        sandbox.read("app/tethers/shared/index.pi").contains("version: two"),
        "the older commit won: {}",
        sandbox.read("app/tethers/shared/index.pi")
    );
}

#[test]
fn tethering_a_new_source_adds_it_to_the_configuration() {
    let Some(sandbox) = fixture("tether-adds") else {
        return;
    };
    // A configuration that does not list the repository at this time.
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi // the entry
",
    );
    let (stdout, stderr, code) = sandbox.piton(&["tether", &sandbox.source()]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("added"), "{stdout}");
    assert_eq!(
        sandbox.read("app/piton.config.pi"),
        format!(
            "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi // the entry

    dependencies:
        - {}
",
            sandbox.source()
        )
    );
    assert!(sandbox.exists("app/tethers/dep-lib/index.pi"));

    // A second tether does not list it two times.
    let before = sandbox.read("app/piton.config.pi");
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);
    assert_eq!(sandbox.read("app/piton.config.pi"), before);

    // Also, the removal removes it from the list again.
    sandbox.write("app/spec/index.pi", "export anchor Screen:\n    primary: none\n");
    let (stdout, stderr, code) = sandbox.piton(&["remove", "dep-lib"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("dropped"), "{stdout}");
    assert!(
        !sandbox.read("app/piton.config.pi").contains("dependencies"),
        "{}",
        sandbox.read("app/piton.config.pi")
    );
}

#[test]
fn tethering_with_no_source_installs_every_dependency() {
    let Some(sandbox) = fixture("tether-all") else {
        return;
    };
    let config = sandbox.read("app/piton.config.pi");
    let (stdout, stderr, code) = sandbox.piton(&["tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("tethers/dep-lib"), "{stdout}");
    assert!(sandbox.exists("app/tethers/dep-lib/index.pi"));
    assert!(sandbox.exists("app/.piton/tether.lock"));
    assert_eq!(sandbox.read("app/piton.config.pi"), config, "nothing to add");
}

#[test]
fn a_pin_is_the_text_it_was_written_with() {
    let Some(sandbox) = fixture("pin-text") else {
        return;
    };
    sandbox.git(&sandbox.repo(), &["tag", "1.0"]);
    sandbox.write(
        "app/piton.config.pi",
        &format!(
            "use @piton/config

export piton-config App:
    root: ./spec

    dependencies:
        - {}
            tag: 1.0
",
            sandbox.source()
        ),
    );
    let (stdout, stderr, code) = sandbox.piton(&["tether"]);
    assert_eq!(code, 0, "`tag: 1.0` is the tag `1.0`, not the number 1: {stderr}");
    assert!(stdout.contains("tag 1.0"), "{stdout}");
    assert!(!stderr.contains("unquoted-pin"), "{stderr}");
}

#[test]
fn two_pins_on_one_dependency_stop_the_install() {
    let Some(sandbox) = fixture("two-pins") else {
        return;
    };
    sandbox.write(
        "app/piton.config.pi",
        &format!(
            "use @piton/config

export piton-config App:
    root: ./spec

    dependencies:
        - {}
            tag: v1
            branch: main
",
            sandbox.source()
        ),
    );
    let (_, stderr, code) = sandbox.piton(&["tether"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("multiple-pins"), "{stderr}");
    assert!(!sandbox.exists("app/tethers"));
}

#[test]
fn a_package_without_an_index_is_imported_through_its_files() {
    let Some(sandbox) = fixture("no-index") else {
        return;
    };
    // The package publishes a directory with no index.pi.
    sandbox.write(
        "repo/piton.config.pi",
        "use @piton/config
use @piton/packaging

export piton-config Dep:
    root: ./spec

    packages:
        - {DepPackage}

piton-package DepPackage:
    name: dep-lib
    root: ./lib
",
    );
    sandbox.write(
        "repo/lib/Anchors.pi",
        "export anchor Button as button:\n    label: Plain\n",
    );
    sandbox.commit("no index");

    sandbox.write(
        "app/spec/index.pi",
        "use dep-lib/Anchors

from dep-lib/Anchors import Button

export anchor Screen:
    primary: {Button}

button Cancel:
    label: Cancel
",
    );
    let (_, stderr, code) = sandbox.piton(&["tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!sandbox.exists("app/tethers/dep-lib/index.pi"));

    let (stdout, stderr, code) = sandbox.piton(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Plain"), "{stdout}");
}

#[test]
fn a_relative_path_to_a_local_repository_is_read_from_the_configuration() {
    let Some(sandbox) = fixture("relative-repo") else {
        return;
    };
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi
",
    );
    // The tether does not include work without a commit.
    sandbox.write("repo/spec/Draft.pi", "draft: 1\n");

    let (stdout, stderr, code) = sandbox.piton(&["tether", "../repo"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("tethers/dep-lib"), "{stdout}");
    assert!(stderr.contains("uncommitted changes"), "{stderr}");
    assert!(sandbox.exists("app/tethers/dep-lib/Anchors.pi"));
    assert!(!sandbox.exists("app/tethers/dep-lib/Draft.pi"));
    assert!(sandbox.read("app/piton.config.pi").contains("- ../repo\n"));
    assert!(sandbox.read("app/.piton/tether.lock").contains("\"commit\": \""));
    assert_eq!(sandbox.piton(&["check"]).2, 0);
}

#[test]
fn a_plain_directory_is_copied_as_it_stands() {
    let sandbox = Sandbox::new("plain-dir");
    sandbox.write("shared-kit/index.pi", "from ./Thing export Thing\n");
    sandbox.write("shared-kit/Thing.pi", "export anchor Thing:\n    kind: plain\n");
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi
",
    );
    sandbox.write(
        "app/spec/index.pi",
        "from shared-kit import Thing\n\nexport anchor Uses:\n    it: {Thing}\n",
    );

    let (stdout, stderr, code) = sandbox.piton(&["tether", "../shared-kit"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("plain directory"), "{stdout}");
    assert!(sandbox.exists("app/tethers/shared-kit/Thing.pi"));
    let (stdout, stderr, code) = sandbox.piton(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"kind\": \"plain\""), "{stdout}");

    // There are no commits to compare. But an update sees that the files
    // changed.
    let (stdout, _, _) = sandbox.piton(&["update"]);
    assert!(stdout.contains("0 of 1"), "{stdout}");
    sandbox.write("shared-kit/More.pi", "more: 1\n");
    let (stdout, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("updated shared-kit"), "{stdout}");
    assert!(sandbox.exists("app/tethers/shared-kit/More.pi"));

    // A directory without history has no versions to pin.
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
    entry: ./spec/index.pi

    dependencies:
        - ../shared-kit
            tag: v1
",
    );
    let (_, stderr, code) = sandbox.piton(&["tether"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("plain directory"), "{stderr}");
}

#[test]
fn a_directory_holding_the_project_is_not_tethered_into_it() {
    let sandbox = Sandbox::new("self-tether");
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config

export piton-config App:
    root: ./spec
",
    );
    sandbox.write("app/spec/index.pi", "x: 1\n");
    let (_, stderr, code) = sandbox.piton(&["tether", "."]);
    assert_eq!(code, 1);
    assert!(stderr.contains("into itself"), "{stderr}");
    assert!(!sandbox.exists("app/tethers"));
}

/// A second repository at `name`. It publishes one package with the name
/// `package`. That package requires `requires`, if the caller gives it.
fn other_repository(sandbox: &Sandbox, name: &str, package: &str, requires: Option<&str>) -> String {
    let dependencies = requires
        .map(|source| format!("    dependencies:\n        - {source}\n"))
        .unwrap_or_default();
    sandbox.write(
        &format!("{name}/piton.config.pi"),
        &format!(
            "use @piton/config
use @piton/packaging

export piton-config Other:
    root: ./spec
    entry: ./spec/index.pi

    packages:
        - {{OtherPackage}}

piton-package OtherPackage:
    name: {package}
    root: ./spec
{dependencies}"
        ),
    );
    sandbox.write(
        &format!("{name}/spec/index.pi"),
        "export anchor Button:\n    label: Other\n",
    );
    let directory = sandbox.dir.join(name);
    sandbox.git(&directory, &["init", "-q", "."]);
    sandbox.git(&directory, &["add", "-A"]);
    sandbox.git(
        &directory,
        &["-c", "user.email=test@example.test", "-c", "user.name=Test", "commit", "-qm", "one"],
    );
    directory.to_string_lossy().to_string()
}

#[test]
fn tethering_a_source_whose_package_name_is_taken_changes_nothing() {
    let Some(sandbox) = fixture("tether-conflict") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether"]).2, 0);
    let config = sandbox.read("app/piton.config.pi");
    let lock = sandbox.read("app/.piton/tether.lock");

    let other = other_repository(&sandbox, "other", "dep-lib", None);
    let (_, stderr, code) = sandbox.piton(&["tether", &other]);
    assert_ne!(code, 0, "{stderr}");
    assert!(stderr.contains("already tethered from"), "{stderr}");
    assert_eq!(sandbox.read("app/piton.config.pi"), config, "the source was recorded");
    assert_eq!(sandbox.read("app/.piton/tether.lock"), lock);
    assert!(
        sandbox.read("app/tethers/dep-lib/Anchors.pi").contains("Save"),
        "the installed package was replaced"
    );

    // With a different name, there is no conflict, and the lock records it.
    let (_, stderr, code) = sandbox.piton(&["tether", &other, "--as", "other-lib"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(sandbox.exists("app/tethers/other-lib/index.pi"));
    assert!(sandbox.read("app/piton.config.pi").contains(&other));
}

#[test]
fn tethering_a_source_that_fails_is_not_recorded() {
    let Some(sandbox) = fixture("tether-fails") else {
        return;
    };
    let config = sandbox.read("app/piton.config.pi");
    let missing = sandbox.dir.join("nowhere").to_string_lossy().to_string();
    let (_, stderr, code) = sandbox.piton(&["tether", &missing]);
    assert_ne!(code, 0, "{stderr}");
    assert!(stderr.contains("was not added"), "{stderr}");
    assert_eq!(sandbox.read("app/piton.config.pi"), config);

    // When the fetch of a dependency of a package fails, the install puts no
    // files in place.
    let other = other_repository(&sandbox, "other", "other-lib", Some(&missing));
    let (_, stderr, code) = sandbox.piton(&["tether", &other]);
    assert_ne!(code, 0, "{stderr}");
    assert_eq!(sandbox.read("app/piton.config.pi"), config);
    assert!(!sandbox.exists("app/tethers/other-lib"), "a partial install was left behind");
    assert!(!sandbox.exists("app/.piton/tether.lock"));
}

#[test]
fn untethering_never_moves_a_directory_outside_its_places() {
    // A package that a person committed by hand needs no git.
    let sandbox = Sandbox::new("untether-paths");
    sandbox.write(
        "app/piton.config.pi",
        "use @piton/config\n\nexport piton-config App:\n    root: ./spec\n    entry: ./spec/index.pi\n",
    );
    sandbox.write("app/spec/index.pi", "export anchor Screen:\n    primary: none\n");
    sandbox.write("app/tethers/dep-lib/index.pi", "export anchor Lib:\n    kind: lib\n");

    for args in [
        &["untether", "../spec", "--as", "moved"][..],
        &["untether", "dep-lib", "--as", "../../../escaped"],
        &["untether", "dep-lib", "--as", "vendor/../../escaped"],
        &["untether", "dep-lib", "--as", "/absolute"],
        &["untether", "dep-lib", "--as", "vendor//buttons"],
        &["untether", "dep-lib", "--as", "C:escaped"],
        &["untether", "C:dep-lib"],
    ] {
        let (_, stderr, code) = sandbox.piton(args);
        assert_eq!(code, 1, "{args:?}: {stderr}");
    }
    assert!(sandbox.exists("app/spec/index.pi"), "the source root stayed");
    assert!(sandbox.exists("app/tethers/dep-lib/index.pi"), "the package stayed");
    assert!(!sandbox.exists("escaped") && !sandbox.exists("app/escaped"));

    let (_, stderr, code) = sandbox.piton(&["untether", "dep-lib", "--as", "vendor/lib"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(sandbox.exists("app/spec/untethered/vendor/lib/index.pi"));
}

// piton: Tether.namedArguments
/// `piton tether --reinstall` is the new spelling of `piton update`. It moves a
/// package to the newest commit, takes package names, and `--force` and
/// `--diff` need it.
#[test]
fn tether_reinstall_moves_a_package_as_update_does() {
    let Some(sandbox) = fixture("reinstall") else {
        return;
    };
    assert_eq!(sandbox.piton(&["tether", &sandbox.source()]).2, 0);
    sandbox.write(
        "repo/spec/Anchors.pi",
        "export anchor Button as button:\n    label: Submit\n",
    );
    sandbox.commit("two");

    let (stdout, stderr, code) = sandbox.piton(&["tether", "--reinstall", "dep-lib", "--diff"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("updated dep-lib"), "{stdout}");
    assert!(stdout.contains("1 file changed:"), "{stdout}");
    assert!(sandbox.read("app/tethers/dep-lib/Anchors.pi").contains("Submit"));

    // The old spelling gives the same answer as the new spelling.
    let (old, stderr, code) = sandbox.piton(&["update"]);
    assert_eq!(code, 0, "{stderr}");
    let (new, stderr, code) = sandbox.piton(&["tether", "--reinstall"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(old, new);
    assert!(new.contains("0 of 1 package changed"), "{new}");

    let (_, stderr, code) = sandbox.piton(&["tether", "--force"]);
    assert_eq!(code, 2, "--force needs --reinstall: {stderr}");
    let (_, stderr, code) = sandbox.piton(&["tether", "--reinstall", "--as", "other"]);
    assert_eq!(code, 2, "--reinstall takes no --as: {stderr}");
}
