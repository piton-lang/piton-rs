//! The migrate plugin, end to end. Before a command, the plugin finds a
//! project for an older Piton. `piton migrate` updates the project.
//!
//! These tests run in a pipe, where the CLI asks no questions. The CLI reports
//! the findings. Only `piton migrate` changes files.

use std::path::PathBuf;
use std::process::Command;

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_piton"))
}

struct Fixture {
    dir: PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

impl Fixture {
    fn new(name: &str, config: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("piton-migrate-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("spec")).expect("dirs");
        std::fs::write(dir.join("piton.config.pi"), config).expect("config");
        std::fs::write(dir.join("spec/index.pi"), "export anchor App:\n    name: app\n").expect("spec");
        Fixture { dir }
    }

    fn config(&self) -> String {
        std::fs::read_to_string(self.dir.join("piton.config.pi")).expect("config")
    }

    fn run(&self, args: &[&str]) -> (String, String, i32) {
        let output = Command::new(binary())
            .args(args)
            .current_dir(&self.dir)
            .env("NO_COLOR", "1")
            .output()
            .expect("run piton");
        (
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
            output.status.code().unwrap_or(-1),
        )
    }
}

const OLD: &str = "use @piton/belay
use @piton/config

from @piton/belay import ClaudeCodeAdapter

export piton-config App:
    root: ./spec

    frameworks:
        - {Belay}

belay-config Belay:
    codeRoot: ./src
    adapters:
        - {ClaudeCodeAdapter}
";

#[test]
fn an_old_project_is_noticed_before_any_command_and_left_alone() {
    let fixture = Fixture::new("noticed", OLD);
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("piton.config.pi lists frameworks, which is now plugins"), "{stderr}");
    assert!(stderr.contains("run `piton migrate` to update it"), "{stderr}");
    // In a pipe, the CLI asks no questions and changes no files.
    assert_eq!(fixture.config(), OLD);

    let (_, stderr, code) = fixture.run(&["migrate", "--check"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("the project needs a migration"), "{stderr}");
    assert_eq!(fixture.config(), OLD);
}

#[test]
fn piton_migrate_brings_the_project_up_to_date() {
    let fixture = Fixture::new("migrated", OLD);
    let (stdout, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, "piton.config.pi\n");
    assert!(stderr.contains("updated 1 file"), "{stderr}");
    assert_eq!(fixture.config(), OLD.replace("    frameworks:\n", "    plugins:\n"));

    // The project is up to date. The CLI reports nothing, and the check passes.
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("frameworks"), "{stderr}");
    let (_, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0);
    assert!(stderr.contains("the project is up to date"), "{stderr}");
}

#[test]
fn frameworks_move_to_the_end_of_existing_plugins() {
    let both = OLD.replace(
        "    frameworks:\n        - {Belay}\n",
        "    plugins:\n        - {Tests}\n\n    frameworks:\n        - {Belay}\n",
    ) + "\nuse @piton/test\n\ntest-config Tests:\n    agent: codex\n";
    let fixture = Fixture::new("merged", &both);
    let (_, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0, "{stderr}");
    let config = fixture.config();
    assert!(config.contains("    plugins:\n        - {Tests}\n        - {Belay}\n"), "{config}");
    assert!(!config.contains("frameworks"), "{config}");
}

#[test]
fn inline_lists_move_too() {
    let both = OLD.replace(
        "    frameworks:\n        - {Belay}\n",
        "    plugins: [{Tests}]\n    frameworks: [{Belay}]\n",
    ) + "\nuse @piton/test\n\ntest-config Tests:\n    agent: codex\n";
    let fixture = Fixture::new("inline", &both);
    let (_, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("by hand"), "{stderr}");
    let config = fixture.config();
    assert!(config.contains("    plugins:\n        - {Tests}\n        - {Belay}\n"), "{config}");
    assert!(!config.contains("frameworks"), "{config}");
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn vendored_skills_and_agents_get_the_vendored_keywords() {
    let config = OLD.replace("    frameworks:\n", "    entry: ./spec/index.pi\n\n    plugins:\n");
    let fixture = Fixture::new("vendored", &config);
    let write = |path: &str, text: &str| {
        let path = fixture.dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).expect("dir");
        std::fs::write(path, text).expect("write");
    };
    write("src/.keep", "");
    write("spec/whole/SKILL.md", "---\nname: whole\ndescription: Whole.\n---\n");
    write("spec/tools/check.sh", "echo ok\n");
    write("spec/agents/reviewer.md", "---\nname: reviewer\ndescription: Reviews.\n---\n");
    // A tethered package belongs to its own project. The migration leaves it.
    write("spec/tethers/pkg/Old.pi", "use @piton/belay\n\nexport skill Old:\n    files: ./x\n");
    let spec = "use @piton/belay\n\nexport skill Whole:\n    files:\n        claude-code: ./whole\n\nexport skill Tools:\n    useWhen: asked\n    files: ./tools\n\nexport agent Reviewer:\n    file: ./agents/reviewer.md\n";
    write("spec/index.pi", spec);

    let (stdout, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, "spec/index.pi\n", "{stderr}");
    let migrated = std::fs::read_to_string(fixture.dir.join("spec/index.pi")).expect("spec");
    assert_eq!(
        migrated,
        spec.replace("export skill Whole", "export vendored-skill Whole")
            .replace("export agent Reviewer", "export vendored-agent Reviewer"),
        "a skill whose folder has no SKILL.md stays a skill"
    );
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn shape_names_become_instruction_names() {
    let config = OLD
        .replace("    frameworks:\n", "    entry: ./spec/index.pi\n\n    plugins:\n")
        .replace("    codeRoot: ./src\n", "    codeRoot: ./src\n    shapeRoot: ./spec/shape\n");
    let fixture = Fixture::new("shape", &config);
    let write = |path: &str, text: &str| {
        let path = fixture.dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).expect("dir");
        std::fs::write(path, text).expect("write");
    };
    write("src/.keep", "");
    write(
        "spec/shape/Source.pi",
        "use @piton/belay\n\nexport instruction Source:\n    prompt: Keep it tidy.\n",
    );
    write("spec/shape/index.pi", "from ./Source export *\n");
    // The skill binds one old name, and gives the other an alias. Prose that
    // names an old name outside braces stays.
    let skill = "use @piton/belay\n\nfrom @piton/belay import\n    BELAY_COMPILED_SHAPE Compiled,\n    BELAY_SHAPE_ROOT\n\nexport skill Tidy:\n    useWhen: asked\n    prompt: See ${Compiled} and ${BELAY_SHAPE_ROOT}, not BELAY_SHAPE_ROOT.\n";
    write("spec/Tidy.pi", skill);
    write("spec/index.pi", "from ./Tidy export *\nfrom ./shape export *\n");

    let (_, stderr, code) = fixture.run(&["check"]);
    assert!(stderr.contains("`shapeRoot` is now `instructionRoot`"), "{stderr}");
    assert_ne!(code, 0, "{stderr}");

    let (stdout, stderr, code) = fixture.run(&["migrate"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(stdout, "piton.config.pi\nspec/Tidy.pi\n", "{stderr}");
    assert_eq!(fixture.config(), config.replace("shapeRoot:", "instructionRoot:"));
    let migrated = std::fs::read_to_string(fixture.dir.join("spec/Tidy.pi")).expect("skill");
    assert_eq!(
        migrated,
        "use @piton/belay\n\nfrom @piton/belay import\n    BELAY_COMPILED_INSTRUCTIONS Compiled,\n    BELAY_INSTRUCTION_ROOT\n\nexport skill Tidy:\n    useWhen: asked\n    prompt: See ${Compiled} and ${BELAY_INSTRUCTION_ROOT}, not BELAY_SHAPE_ROOT.\n"
    );
    let (_, stderr, code) = fixture.run(&["migrate", "--check"]);
    assert_eq!(code, 0, "{stderr}");
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
}
