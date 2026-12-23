//! End-to-end tests over a fixture project.
//!
//! The specification tests skills and references. This fixture adds
//! instructions, commands, agents, instruction maps, and all three adapters.
//! Thus the tests examine all output paths.

use std::path::{Path, PathBuf};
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
    fn new(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("piton-test-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        // The real path: a temporary directory can be behind a link, as on macOS.
        let dir = piton_compile::paths::canonicalize(&dir).expect("real path");
        Fixture { dir }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, contents).expect("write");
    }

    fn mkdir(&self, relative: &str) {
        std::fs::create_dir_all(self.dir.join(relative)).expect("dirs");
    }

    fn read(&self, relative: &str) -> String {
        std::fs::read_to_string(self.dir.join(relative))
            .unwrap_or_else(|_| panic!("missing {relative}"))
    }

    fn exists(&self, relative: &str) -> bool {
        self.dir.join(relative).exists()
    }

    fn run(&self, args: &[&str]) -> (String, String, i32) {
        self.run_in(".", args)
    }

    /// Runs piton from a directory in the fixture.
    fn run_in(&self, directory: &str, args: &[&str]) -> (String, String, i32) {
        let output = Command::new(binary())
            .args(args)
            .current_dir(self.dir.join(directory))
            .output()
            .expect("run piton");
        (
            String::from_utf8_lossy(&output.stdout).to_string(),
            String::from_utf8_lossy(&output.stderr).to_string(),
            output.status.code().unwrap_or(-1),
        )
    }
}

/// A project with one of each construct. It also has an instruction tree over real
/// source directories.
fn full_project(name: &str, adapters: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.mkdir("src/components/button");
    fixture.write(
        "src/components/button/Button.ts",
        "export const Button = 1;\n",
    );

    fixture.write(
        "piton.config.pi",
        &format!(
            "use @piton/config\nuse @piton/belay\n\nfrom @piton/belay import\n    ClaudeCodeAdapter,\n    CodexAdapter,\n    OpenCodeAdapter\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n\n    plugins:\n        - {{Belay}}\n\nbelay-config Belay:\n    codeRoot: ./src\n    instructionRoot: ./spec/instructions\n\n    adapters:\n{adapters}\n"
        ),
    );

    fixture.write(
        "spec/index.pi",
        "from ./Constructs export *\nfrom ./instructions/components/button/Button export *\n",
    );

    fixture.write(
        "spec/Reference.pi",
        "export anchor HouseStyle:\n    description: Every component keeps its props flat.\n",
    );

    fixture.write(
        "spec/Constructs.pi",
        r#"use @piton/belay

from ./Reference import HouseStyle

export skill ReviewComponents:
    description: Review a component against the house style
    useWhen: reviewing or writing a component
    prompt:
        Read @{HouseStyle} first, then review the component.

    checklist:
        - Props are flat.
        - Names are spelled out.

export command Release:
    description: Cut a release
    prompt: Run the release checklist end to end.

export agent Reviewer:
    description: Reviews changes for style
    role: careful reviewer
    prompt:
        Look for deviations from @{HouseStyle}.
    model: fast
"#,
    );

    fixture.write(
        "spec/instructions/components/button/Button.pi",
        r#"use @piton/belay

export instruction ButtonShape:
    description: How the button component is built
    prompt:
        The button takes a label and an onPress handler and nothing else.
"#,
    );

    fixture
}

#[test]
fn a_library_whose_entry_only_exports_still_builds() {
    let fixture = Fixture::new("entry-exports");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\nuse @piton/belay\n\nfrom @piton/belay import ClaudeCodeAdapter\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n\n    plugins:\n        - {Belay}\n\nbelay-config Belay:\n    codeRoot: ./src\n\n    adapters:\n        - {ClaudeCodeAdapter}\n",
    );
    fixture.write(
        "spec/lib/UiComponent.pi",
        "export abstract anchor UiComponent as ui-component:\n    description:: string\n",
    );
    fixture.write(
        "spec/components/Button/index.pi",
        "use ../../lib/UiComponent\n\nexport ui-component Button:\n    description: A button triggers an action.\n",
    );
    fixture.write(
        "spec/components/Checkbox/index.pi",
        "use ../../lib/UiComponent\n\nexport ui-component Checkbox:\n    description: A checkbox toggles a value.\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./components/Button export Button\nfrom ./components/Checkbox export Checkbox\n",
    );

    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        fixture.exists(".claude/reference/components/Button/index.md"),
        "an exported anchor nothing links to is still compiled: {stdout}{stderr}"
    );
    assert!(
        fixture.exists(".claude/reference/components/Checkbox/index.md"),
        "{stdout}{stderr}"
    );
    assert!(
        fixture
            .read(".claude/reference/components/Button/index.md")
            .contains("A button triggers an action."),
        "the reference carries the anchor's own content"
    );
    assert!(
        !fixture.exists(".claude/reference/lib/UiComponent.md"),
        "an abstract anchor declares a shape and has no document of its own"
    );
}

#[test]
fn a_full_project_builds_every_artifact() {
    let fixture = full_project("full", "        - {ClaudeCodeAdapter}");
    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "stdout: {stdout}\nstderr: {stderr}");

    // Skill.
    let skill = fixture.read(".claude/skills/review-components/SKILL.md");
    assert!(
        skill.starts_with("---\nname: review-components\n"),
        "{skill}"
    );
    assert!(
        // The discovery description is the description, then `Use when` and
        // useWhen. The text is the same as the source.
        skill.contains("description: Review a component against the house style Use when reviewing or writing a component"),
        "{skill}"
    );
    assert!(
        skill.contains("# Checklist"),
        "additional properties serialize after the prompt:\n{skill}"
    );
    assert!(skill.contains("- Props are flat."), "{skill}");

    // A reference in a prompt becomes a link to the header of the anchor. The
    // header is in the reference file of its module.
    assert!(
        skill.contains("[HouseStyle](../../reference/Reference.md#house-style)"),
        "{skill}"
    );
    assert!(fixture.exists(".claude/reference/Reference.md"));

    // Command. This is an x-prefixed skill without automatic invocation.
    let command = fixture.read(".claude/skills/x-release/SKILL.md");
    assert!(command.contains("name: x-release"), "{command}");
    assert!(
        command.contains("disable-model-invocation: true"),
        "{command}"
    );
    assert!(
        !fixture.exists(".claude/commands/x-release.md"),
        "one representation only"
    );

    // Agent. The role introduction comes first, then the prompt. It has only
    // the native options that the source states.
    let agent = fixture.read(".claude/agents/reviewer.md");
    assert!(agent.contains("name: reviewer"), "{agent}");
    assert!(agent.contains("model: fast"), "{agent}");
    assert!(agent.contains("You are a careful reviewer"), "{agent}");
    assert!(
        !agent.contains("tools:"),
        "absent options stay absent:\n{agent}"
    );

    // Instruction. The build puts it at the code scope that matches, not at the
    // path of its source.
    let instruction = fixture.read("src/components/button/CLAUDE.md");
    assert!(instruction.contains("# Button Shape"), "{instruction}");
    assert!(
        instruction.contains("label and an onPress handler"),
        "{instruction}"
    );
    // The compiled instruction tree also keeps it.
    assert!(fixture.exists(".claude/reference/instructions/components/button/Button.md"));
}

#[test]
fn an_instruction_falls_back_to_the_nearest_existing_scope() {
    let fixture = full_project("fallback", "        - {ClaudeCodeAdapter}");
    fixture.write(
        "spec/instructions/components/missing/Ghost.pi",
        "use @piton/belay\n\nexport instruction GhostShape:\n    description: For a component that does not exist yet\n    prompt: Keep it simple.\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./Constructs export *\nfrom ./instructions/components/button/Button export *\nfrom ./instructions/components/missing/Ghost export *\n",
    );
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");

    // `src/components/missing` does not exist. Thus the placement moves to the parent directory.
    assert!(!fixture.exists("src/components/missing/CLAUDE.md"));
    let combined = fixture.read("src/components/CLAUDE.md");
    assert!(combined.contains("# Ghost Shape"), "{combined}");
    // The compiled instruction tree keeps the original location.
    assert!(fixture.exists(".claude/reference/instructions/components/missing/Ghost.md"));
}

#[test]
fn every_adapter_emits_its_own_native_form() {
    let fixture = full_project(
        "adapters",
        "        - {ClaudeCodeAdapter}\n        - {CodexAdapter}\n        - {OpenCodeAdapter}\n\n    crossDiscovery: allow",
    );
    // OpenCode must have a provider-qualified model. It loads a nested AGENTS.md
    // only when its configuration lists it.
    let constructs = fixture.read("spec/Constructs.pi").replace("model: fast", "model: anthropic/fast");
    fixture.write("spec/Constructs.pi", &constructs);
    fixture.write(
        "opencode.json",
        "{\n  \"instructions\": [\"src/components/button/AGENTS.md\"]\n}\n",
    );
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");

    // Codex. A command is a skill and a policy file for direct invocation.
    assert!(fixture.exists(".agents/skills/x-release/SKILL.md"));
    let policy = fixture.read(".agents/skills/x-release/agents/openai.yaml");
    assert_eq!(policy, "policy:\n  allow_implicit_invocation: false\n");

    // Codex agents are TOML. They have the three identity and instruction
    // fields.
    let toml = fixture.read(".codex/agents/reviewer.toml");
    assert!(toml.contains("name = \"reviewer\""), "{toml}");
    assert!(toml.contains("description = "), "{toml}");
    assert!(toml.contains("developer_instructions = "), "{toml}");
    assert!(toml.contains("You are a careful reviewer"), "{toml}");
    // The docs of the standalone agent format do not give `model` as an
    // option. Thus the output must not add it.
    assert!(
        toml.contains("model = \"anthropic/fast\""),
        "model is supported: {toml}"
    );

    // OpenCode. Commands are native, and the file states the agent mode.
    let command = fixture.read(".opencode/commands/x-release.md");
    assert!(command.contains("description: Cut a release"), "{command}");
    assert!(
        !command.contains("name:"),
        "identity comes from the filename:\n{command}"
    );
    let agent = fixture.read(".opencode/agents/reviewer.md");
    assert!(agent.contains("mode: subagent"), "{agent}");

    // Codex and OpenCode use the same AGENTS.md. The build writes identical
    // guidance one time.
    assert!(fixture.exists("src/components/button/AGENTS.md"));

    // The build reports cross-target discovery. It does not accept it
    // without a report.
    assert!(
        stderr.contains("cross-target-discovery"),
        "expected a discovery warning:\n{stderr}"
    );
}

#[test]
fn check_reports_problems_and_exits_non_zero() {
    let fixture = Fixture::new("check");
    fixture.write(
        "broken.pi",
        "export anchor Thing:\n    value: {NotDefined}\n",
    );
    let (_, stderr, code) = fixture.run(&["check", "broken.pi"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("`NotDefined` is not in scope"), "{stderr}");
    assert!(stderr.contains("unresolved-symbol"), "{stderr}");
}

// piton: Associations.landmarks
#[test]
fn check_warns_about_a_landmark_that_names_no_declaration() {
    let fixture = Fixture::new("landmarks");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config App:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "export anchor Board:\n    cells: 9\n");
    fixture.write("src/board.rs", "// piton: Board.cells\n// piton: Board.cels\nconst S: &str = \"// piton: Refund\";\n");
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("src/board.rs:2:11: landmark `Board.cels` names no property [invalid-landmark]"), "{stderr}");
    assert!(stderr.contains("nearest: Board.cells"), "{stderr}");
    assert!(!stderr.contains("Refund"), "{stderr}");
    assert!(stderr.contains("1 warning"), "{stderr}");

    let (stdout, stderr, code) = fixture.run(&["associations", "--landmarks", "--format", "json"]);
    assert_eq!(code, 0, "{stderr}");
    let report: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    assert_eq!(report["landmarks"], 2, "{stdout}");
    assert_eq!(report["directories"][0]["directory"], "src", "{stdout}");
    assert_eq!(report["problems"][0]["line"], 2, "{stdout}");
}

// piton: Associations.problems
#[test]
fn check_warns_about_an_association_that_names_no_file() {
    let fixture = Fixture::new("associations");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config App:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "export anchor Board:\n    cells: 9\n    implementation:\n        - src/board.rs\n        - src/gone.rs\n");
    fixture.write("src/board.rs", "pub struct Board;\n");
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("spec/index.pi:3") && stderr.contains("src/gone.rs") && stderr.contains("[invalid-association]"), "{stderr}");
    assert!(stderr.contains("1 warning"), "{stderr}");
}

#[test]
fn check_passes_on_a_clean_file() {
    let fixture = Fixture::new("clean");
    fixture.write("ok.pi", "export anchor Thing:\n    value: 42\n");
    let (_, stderr, code) = fixture.run(&["check", "ok.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("no problems found"), "{stderr}");
}

#[test]
fn compile_renders_each_adapter() {
    let fixture = Fixture::new("compile");
    fixture.write(
        "data.pi",
        "export anchor Thing:\n    name: Widget\n    count: 3\n    ready: true\n    missing: null\n    tags: [a, b]\n",
    );

    let (json, stderr, code) = fixture.run(&["compile", "data.pi", "--renderer", "json"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(json.contains("\"count\": 3"), "{json}");
    assert!(json.contains("\"ready\": true"), "{json}");
    assert!(json.contains("\"missing\": null"), "{json}");
    assert!(json.contains("\"tags\": [\n"), "{json}");

    let (yaml, _, code) = fixture.run(&["compile", "data.pi", "--renderer", "yaml"]);
    assert_eq!(code, 0);
    assert!(yaml.contains("name: Widget"), "{yaml}");
    assert!(yaml.contains("count: 3"), "{yaml}");

    let (markdown, _, code) = fixture.run(&["compile", "data.pi", "--renderer", "markdown"]);
    assert_eq!(code, 0);
    assert!(markdown.contains("# Thing"), "{markdown}");
    assert!(markdown.contains("## Name"), "{markdown}");
    assert!(markdown.contains("## Count"), "{markdown}");
}

#[test]
fn compile_includes_what_the_file_exports_without_declaring() {
    let fixture = Fixture::new("compile-reexport");
    fixture.write("One.pi", "export anchor One:\n    value: 1\n");
    fixture.write("Two.pi", "export anchor Two:\n    value: 2\n");
    fixture.write(
        "index.pi",
        "from ./One export *\nfrom ./Two export Two Renamed\n",
    );

    let (json, stderr, code) = fixture.run(&["compile", "index.pi", "--renderer", "json"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        json.contains("\"One\""),
        "an index that only forwards still compiles to what it forwards: {json}"
    );
    assert!(
        json.contains("\"Renamed\""),
        "an export is compiled under the name it leaves by: {json}"
    );
}

#[test]
fn compile_writes_next_to_the_input_when_asked() {
    let fixture = Fixture::new("compile-write");
    fixture.write("data.pi", "export anchor Thing:\n    name: Widget\n");
    let (_, stderr, code) = fixture.run(&["compile", "data.pi", "--renderer", "yaml", "--write"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.read("data.yaml").contains("name: Widget"));
}

#[cfg(unix)]
#[test]
fn a_parent_after_a_symlink_goes_where_the_file_system_goes() {
    let fixture = Fixture::new("compile-link-parent");
    fixture.write("spec/design.pi", "export anchor Thing:\n    name: Widget\n");
    fixture.mkdir("elsewhere/inner");
    std::os::unix::fs::symlink(fixture.dir.join("elsewhere/inner"), fixture.dir.join("spec/link"))
        .expect("symlink");
    // The file system resolves `link/..` to `elsewhere`, not to `spec`.
    fixture.write("elsewhere/design.pi", "export anchor Other:\n    name: Gadget\n");
    let (json, stderr, code) = fixture.run(&["compile", "spec/link/../design.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(json.contains("Gadget"), "{json}");
    let absolute = fixture.dir.join("spec/link/../design.pi");
    let (json, stderr, code) = fixture.run(&["compile", &absolute.to_string_lossy()]);
    assert_eq!(code, 0, "{stderr}");
    assert!(json.contains("Gadget"), "{json}");
}

#[cfg(unix)]
#[test]
fn a_directory_walk_does_not_follow_symlinked_directories() {
    let fixture = Fixture::new("walk-loop");
    fixture.write("a/index.pi", "export anchor A:\n    x: 1\n");
    fixture.write("b/index.pi", "export anchor B:\n    x: 2\n");
    std::os::unix::fs::symlink("..", fixture.dir.join("a/loop")).expect("symlink");
    std::os::unix::fs::symlink("../b", fixture.dir.join("a/alias")).expect("symlink");
    std::os::unix::fs::symlink("../b/index.pi", fixture.dir.join("a/linked.pi")).expect("symlink");
    let (stdout, stderr, code) = fixture.run(&["loc", "a"]);
    assert_eq!(code, 0, "{stderr}");
    // The walk reads a/index.pi and the linked file, and nothing through a loop or an alias.
    assert!(stdout.contains("a/index.pi") && stdout.contains("a/linked.pi"), "{stdout}");
    assert!(!stdout.contains("a/loop") && !stdout.contains("a/alias"), "{stdout}");
    let (_, stderr, code) = fixture.run(&["format", "a"]);
    assert_eq!(code, 0, "{stderr}");
}

#[test]
fn compile_write_never_replaces_a_file_it_did_not_write() {
    let fixture = Fixture::new("compile-write-guard");
    fixture.write("README.pi", "export anchor A:\n    x: 1\n");
    fixture.write("README.md", "# Hand written\n");
    let (_, stderr, code) = fixture.run(&["compile", "README.pi", "--renderer", "markdown", "--write"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("README.md"), "{stderr}");
    assert_eq!(fixture.read("README.md"), "# Hand written\n");

    // A file that an earlier compile wrote is replaced.
    std::fs::remove_file(fixture.dir.join("README.md")).expect("remove");
    let (_, stderr, code) = fixture.run(&["compile", "README.pi", "--renderer", "markdown", "--write"]);
    assert_eq!(code, 0, "{stderr}");
    fixture.write("README.pi", "export anchor A:\n    x: 2\n");
    let (_, stderr, code) = fixture.run(&["compile", "README.pi", "--renderer", "markdown", "--write"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.read("README.md").contains('2'));
}

#[test]
fn query_options_with_unknown_values_are_errors() {
    let fixture = Fixture::new("query-options");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config C:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "export anchor Thing:\n    value: 1\n");
    for args in [
        &["dependents", "Thing", "--relation", "bogus"][..],
        &["context", "Thing", "--detail", "bogus"],
        &["search", "Thing", "--limit", "0"],
        &["guidance", "preview", "a task", "--role", "bogus"],
    ] {
        let (_, stderr, code) = fixture.run(args);
        assert_eq!(code, 1, "{args:?}: {stderr}");
        assert!(stderr.contains("bogus") || stderr.contains("limit"), "{args:?}: {stderr}");
    }
}

#[test]
fn a_glob_without_write_is_refused() {
    let fixture = Fixture::new("glob");
    fixture.write("a.pi", "export anchor A:\n    x: 1\n");
    fixture.write("b.pi", "export anchor B:\n    x: 2\n");
    let (_, stderr, code) = fixture.run(&["compile", "*.pi", "--renderer", "json"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("needs --write"), "{stderr}");

    let (_, stderr, code) = fixture.run(&["compile", "*.pi", "--renderer", "json", "--write"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.exists("a.json") && fixture.exists("b.json"));
}

#[test]
fn format_removes_unused_imports_in_a_project() {
    let fixture = Fixture::new("format-imports");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config C:\n    root: ./spec\n");
    fixture.write("spec/lib.pi", "export anchor A:\n    a: 1\nexport anchor B:\n    b: 2\n");
    fixture.write(
        "spec/index.pi",
        "use ./lib\nuse ./lib\nfrom ./lib import B, A\nexport anchor Main:\n    v: {B.b}\n",
    );
    // A file with an error keeps its imports, because an import that does
    // not resolve can have a cause that the formatter cannot see.
    let broken = "use ./lib\nfrom ./lib import A, B\nfrom ./missing import Z\n\nexport anchor M:\n    m: {A.a}\n";
    fixture.write("spec/broken.pi", broken);

    let (_, stderr, code) = fixture.run(&["format", "--check"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("spec/index.pi"), "{stderr}");

    let (_, stderr, code) = fixture.run(&["format"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(
        fixture.read("spec/index.pi"),
        "from ./lib import B\n\nexport anchor Main:\n    v: {B.b}\n"
    );
    assert_eq!(fixture.read("spec/broken.pi"), broken);
}

#[test]
fn format_normalizes_and_check_reports() {
    let fixture = Fixture::new("format");
    fixture.write(
        "messy.pi",
        "from ./x import C, A, B\nanchor A:\n\tvalue: 1 //tight\n",
    );
    fixture.write(
        "x.pi",
        "export anchor A:\n    v: 1\nexport anchor B:\n    v: 2\nexport anchor C:\n    v: 3\n",
    );

    let (_, stderr, code) = fixture.run(&["format", "messy.pi", "--check"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("unformatted"), "{stderr}");

    let (_, _, code) = fixture.run(&["format", "messy.pi"]);
    assert_eq!(code, 0);
    let formatted = fixture.read("messy.pi");
    assert_eq!(
        formatted,
        "from ./x import\n    A,\n    B,\n    C\n\nanchor A:\n    value: 1 //tight\n"
    );

    let (_, _, code) = fixture.run(&["format", "messy.pi", "--check"]);
    assert_eq!(code, 0, "formatting is idempotent");
}

#[test]
fn loc_counts_by_category() {
    let fixture = Fixture::new("loc");
    fixture.write(
        "counted.pi",
        "// a comment\n\nexport anchor A:\n    value: 1 // trailing\n",
    );
    let (stdout, _, code) = fixture.run(&["loc", "counted.pi"]);
    assert_eq!(code, 0);
    assert!(stdout.contains("total"), "{stdout}");
    let summary = stdout.lines().last().unwrap_or_default();
    // total 4, code 2, comments 1, blank 1
    assert!(summary.contains(" 4 "), "{stdout}");
}

#[test]
fn reach_separates_reachable_from_unreachable() {
    let fixture = full_project("reach", "        - {ClaudeCodeAdapter}");
    fixture.write(
        "spec/Orphan.pi",
        "export anchor NobodyImportsThis:\n    value: 1\n",
    );
    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("reachable"), "{stdout}");
    assert!(stdout.contains("ReviewComponents"), "{stdout}");
    // No file imports the orphan. Thus the loader does not load it.
    assert!(!stdout.contains("NobodyImportsThis"), "{stdout}");
    let (stdout, _, code) = fixture.run(&["reach", "--format", "json"]);
    let found: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(code, 0);
    assert_eq!(found["neverImported"], serde_json::json!([{"file": "spec/Orphan.pi", "anchors": 1}]), "{stdout}");
}

// piton: Reach.namedArguments
/// `--json` is the old spelling of `--format json`. It gives the same output,
/// and the help does not list it.
#[test]
fn reach_json_is_an_alias_of_format_json() {
    let fixture = full_project("reach-json", "        - {ClaudeCodeAdapter}");
    fixture.write("spec/Orphan.pi", "export anchor NobodyImportsThis:\n    value: 1\n");
    let old = fixture.run(&["reach", "--json"]);
    let new = fixture.run(&["reach", "--format", "json"]);
    assert_eq!(old, new);
    assert_eq!(fixture.run(&["reach", "--format", "text"]), fixture.run(&["reach"]));
    assert_eq!(fixture.run(&["reach", "--json", "--format", "text"]).2, 2, "the two forms conflict");
    let (help, _, _) = fixture.run(&["reach", "--help"]);
    assert!(help.contains("--format") && !help.contains("--json"), "{help}");
}

#[test]
fn reach_does_not_call_an_index_dead_for_declaring_nothing() {
    // A module with only re-exports declares no anchor. A reachability walk
    // that counts only declarations finds no anchor in it. Thus that walk
    // calls it unreachable. But the full import chain includes it.
    let fixture = full_project("reach-index", "        - {ClaudeCodeAdapter}");
    fixture.write(
        "spec/index.pi",
        "from ./barrel export *\nfrom ./instructions/components/button/Button export *\n",
    );
    fixture.write("spec/barrel/index.pi", "from ./Constructs export *\n");
    fixture.write(
        "spec/barrel/Constructs.pi",
        "use @piton/belay\n\nexport command Release:\n    description: Cut a release\n    prompt: Run the release checklist end to end.\n",
    );

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Release"), "{stdout}");

    let unreachable = stdout.split("\nunreachable").nth(1).unwrap_or_default();
    assert!(
        !unreachable.contains("barrel/index.pi"),
        "an index that carries a reachable anchor is not dead: {stdout}"
    );
}

#[test]
fn reach_follows_variables_and_property_reads() {
    // The evaluation puts `{PURPOSE}` and `${Names.title}` into the value. A
    // walk over only values loses their source modules. Thus that walk calls
    // the modules unused. But the entry contains their values.
    let fixture = Fixture::new("reach-reads");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: .\n    entry: ./index.pi\n",
    );
    fixture.write("index.pi", "from ./Doc export *\n");
    fixture.write(
        "Doc.pi",
        "from ./Names import Names\nfrom ./Overview import PURPOSE\n\nexport anchor Doc:\n    purpose: {PURPOSE}\n    title: ${Names.title}\n",
    );
    fixture.write("Overview.pi", "export PURPOSE: Track builds\n");
    fixture.write("Names.pi", "export anchor Names:\n    title: Dashboard\n");

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    let (reachable, unreachable) = stdout.split_once("\nunreachable").unwrap();
    assert!(reachable.contains("Names  depth 1  via composition"), "{stdout}");
    assert!(!unreachable.contains("Overview.pi"), "{stdout}");
    // The CLI reads the configuration. No file imports it.
    assert!(!unreachable.contains("piton.config.pi"), "{stdout}");
    assert!(unreachable.contains("nothing"), "{stdout}");
}

#[test]
fn reach_counts_every_line_it_prints() {
    let fixture = full_project("reach-counts", "        - {ClaudeCodeAdapter}");
    // The loader loads it, because an unreachable file imports it. No
    // reachable part uses its declarations. Thus it is an unused anchor in a
    // file that no reachable part uses.
    fixture.write(
        "spec/Dead.pi",
        "export anchor NothingUsesThis:\n    value: 1\n",
    );
    fixture.write("spec/Keywords.pi", "from ./Dead import NothingUsesThis\n");
    fixture.write(
        "spec/index.pi",
        "use ./Keywords\n\nfrom ./Constructs export *\nfrom ./instructions/components/button/Button export *\n",
    );

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");

    let unreachable = stdout.split("\nunreachable").nth(1).unwrap_or_default();
    assert!(unreachable.contains("NothingUsesThis"), "{stdout}");

    // The summary must agree with the list. Before, the anchor count did not
    // include the module lines under the same header. Thus the report was
    // not reliable.
    let anchors = unreachable.matches("NothingUsesThis").count();
    assert_eq!(anchors, 1, "{stdout}");
    assert!(
        stdout.contains("1 unreachable"),
        "one dead anchor, counted once: {stdout}"
    );
    assert!(
        stdout.contains("2 carrying nothing reachable"),
        "and the file it is in and the file importing it, counted separately: {stdout}"
    );
}

#[test]
fn reach_counts_what_plugins_reach_as_roots() {
    // No file imports the test, but the test plugin runs it. Thus it is a
    // root. Its reads are reachable through it.
    let fixture = Fixture::new("reach-plugin-roots");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: .\n    entry: ./index.pi\n",
    );
    fixture.write("index.pi", "export anchor Root:\n    v: 1\n");
    fixture.write("Helper.pi", "export anchor Helper:\n    v: 1\n");
    fixture.write(
        "tests/App.pi",
        "use @piton/test\nfrom ../Helper import Helper\n\nexport test SaveWorks:\n    expects: Saving works, per @{Helper}\n",
    );
    fixture.write("Orphan.pi", "export anchor Orphan:\n    v: 1\n");

    let (stdout, stderr, code) = fixture.run(&["reach", "--no-paths"]);
    assert_eq!(code, 0, "{stderr}");
    let (reachable, unreachable) = stdout.split_once("\nunreachable").unwrap_or_else(|| panic!("{stdout}"));
    assert!(reachable.contains("SaveWorks"), "{stdout}");
    assert!(reachable.contains("Helper"), "{stdout}");
    assert!(!unreachable.contains("App.pi"), "{stdout}");
    // Files without imports that no plugin reaches stay "never imported".
    assert!(unreachable.contains("Orphan.pi  (never imported, 1 anchor)"), "{stdout}");

    // Named targets ask for their visible parts. Plugins add no roots to them.
    let (stdout, _, _) = fixture.run(&["reach", "index.pi", "--no-paths"]);
    let reachable = stdout.split("\nunreachable").next().unwrap_or_default();
    assert!(!reachable.contains("SaveWorks"), "{stdout}");
}

#[test]
fn reach_counts_the_anchors_of_never_imported_files() {
    // The list shows a file without imports as unreachable. Thus a headline
    // with "0 unreachable" is incorrect. It tells that there are no unreachable
    // parts. But the list shows an unreachable part.
    let fixture = Fixture::new("reach-never-imported");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: .\n    entry: ./index.pi\n",
    );
    fixture.write("index.pi", "export anchor Root:\n    v: 1\n");
    fixture.write(
        "Orphan.pi",
        "export anchor First:\n    v: 1\nanchor Second:\n    v: 2\n",
    );
    fixture.write("Constants.pi", "export LIMIT: 3\n");

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    let unreachable = stdout.split("\nunreachable").nth(1).unwrap_or_default();
    assert!(
        unreachable.contains("Orphan.pi  (never imported, 2 anchors)"),
        "{stdout}"
    );
    assert!(
        unreachable.contains("Constants.pi  (never imported, 0 anchors)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 anchor reachable, 2 unreachable (2 in 2 never-imported files)"),
        "{stdout}"
    );
    assert!(
        stdout.contains("1 module loaded, 0 carrying nothing reachable, 2 never imported"),
        "{stdout}"
    );
}

#[test]
fn reach_and_compile_keep_both_anchors_of_overlapping_globs() {
    let fixture = Fixture::new("reach-overlapping-globs");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: .\n    entry: ./index.pi\n",
    );
    fixture.write("index.pi", "from ./cruxible export *\nfrom ./strataglyph export *\n");
    fixture.write("cruxible.pi", "export anchor Roles:\n    v: 1\n");
    fixture.write("strataglyph.pi", "export anchor Roles:\n    v: 2\n");

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("cruxible.pi"), "{stdout}");
    assert!(stdout.contains("strataglyph.pi"), "{stdout}");
    assert!(stdout.contains("2 anchors reachable, 0 unreachable\n"), "{stdout}");

    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("duplicate-export"), "{stderr}");

    let (stdout, stderr, code) = fixture.run(&["compile", "index.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"cruxible.Roles\""), "{stdout}");
    assert!(stdout.contains("\"strataglyph.Roles\""), "{stdout}");
}

#[test]
fn reach_follows_imports_and_reports_paths_by_default() {
    let fixture = full_project("reach-imports", "        - {ClaudeCodeAdapter}");
    fixture.write(
        "spec/Imported.pi",
        "export anchor OnlyImported:\n    value: 1\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./Constructs export *\nfrom ./instructions/components/button/Button export *\nfrom ./Imported import OnlyImported\n",
    );

    let (stdout, stderr, code) = fixture.run(&["reach"]);
    assert_eq!(code, 0, "{stderr}");
    // The entry imports it, and no part uses it. The import reaches it.
    assert!(
        stdout.contains("OnlyImported  depth 1  via imports  [index.pi -> OnlyImported]"),
        "{stdout}"
    );
    // The output shows paths and the unreachable half by default.
    assert!(stdout.contains(" -> "), "{stdout}");
    assert!(stdout.contains("\nunreachable"), "{stdout}");

    let (stdout, _, code) = fixture.run(&["reach", "--no-paths", "--no-unreachable"]);
    assert_eq!(code, 0);
    assert!(!stdout.contains(" -> "), "{stdout}");
    assert!(!stdout.contains("\nunreachable\n"), "{stdout}");
    assert!(stdout.contains("OnlyImported  depth 1  via imports\n"), "{stdout}");
}

#[test]
fn reach_accepts_a_glob() {
    let fixture = full_project("reach-glob", "        - {ClaudeCodeAdapter}");
    let (stdout, stderr, code) = fixture.run(&["reach", "spec/Ref*.pi"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("HouseStyle  depth 0  root"), "{stdout}");
}

#[test]
fn build_without_a_framework_writes_the_renderer_output() {
    let fixture = Fixture::new("build-plain");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./components/Button import Button\n\nexport anchor Screen:\n    primary: {Button}\n",
    );
    fixture.write(
        "spec/components/Button.pi",
        "export anchor Button:\n    label: Save\n",
    );
    fixture.write(
        "spec/Unused.pi",
        "export anchor Unused:\n    label: nobody\n",
    );

    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(fixture.exists("dist/index.json"), "{stdout}");
    assert!(
        fixture.exists("dist/components/Button.json"),
        "a file the entry's exports reference is written: {stdout}"
    );
    assert!(fixture.read("dist/components/Button.json").contains("Save"));
    assert!(!fixture.exists("dist/Unused.json"), "nothing references it");

    let manifest = fixture.read(".piton/manifest.json");
    assert!(manifest.contains("\"dist/index.json\""), "{manifest}");
    assert!(manifest.contains("\"dist/components/Button.json\""), "{manifest}");
}

#[test]
fn a_build_that_stops_part_way_owns_its_files_the_next_time() {
    let fixture = Fixture::new("build-interrupted");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./components/Button import Button\n\nexport anchor Screen:\n    primary: {Button}\n",
    );
    fixture.write("spec/components/Button.pi", "export anchor Button:\n    label: Save\n");
    // A file where the build needs a directory stops the write part way.
    fixture.write("dist/components", "in the way\n");

    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 1, "{stdout}{stderr}");
    let manifest = fixture.read(".piton/manifest.json");
    assert!(manifest.contains("\"dist/index.json\""), "{manifest}");
    assert!(manifest.contains("\"dist/components/Button.json\""), "{manifest}");

    std::fs::remove_file(fixture.dir.join("dist/components")).expect("remove");
    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(fixture.read("dist/components/Button.json").contains("Save"));
}

#[test]
fn build_uses_the_configured_output_and_renderer() {
    let fixture = Fixture::new("build-yaml");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    output: ./out\n    renderer: yaml\n",
    );
    fixture.write("spec/index.pi", "export anchor Screen:\n    label: Hi\n");
    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(fixture.read("out/index.yaml").contains("label: Hi"));
    assert!(!fixture.exists("dist"));
}

#[test]
fn a_framework_replaces_the_renderer_output() {
    let fixture = full_project("build-framework", "        - {ClaudeCodeAdapter}");
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.exists(".claude/skills/review-components/SKILL.md"));
    assert!(!fixture.exists("dist"), "only the adapter's output is written");
    let manifest = fixture.read(".piton/manifest.json");
    assert!(!manifest.contains("dist/"), "{manifest}");
}

#[test]
fn naming_the_renderer_output_writes_it_alongside_a_framework() {
    for (name, setting) in [("build-both-output", "output: ./dist"), ("build-both-renderer", "renderer: yaml")] {
        let fixture = full_project(name, "        - {ClaudeCodeAdapter}");
        let config = fixture
            .read("piton.config.pi")
            .replace("    entry: ./spec/index.pi\n", &format!("    entry: ./spec/index.pi\n    {setting}\n"));
        fixture.write("piton.config.pi", &config);

        let (_, stderr, code) = fixture.run(&["build"]);
        assert_eq!(code, 0, "{stderr}");
        let extension = if setting.starts_with("renderer") { "yaml" } else { "json" };
        assert!(fixture.exists(&format!("dist/index.{extension}")), "{setting}");
        assert!(fixture.exists(".claude/skills/review-components/SKILL.md"));
        let manifest = fixture.read(".piton/manifest.json");
        assert!(manifest.contains(&format!("\"dist/index.{extension}\"")), "{manifest}");

        // When the user removes the option, the build removes the files from it.
        let without = config.replace(&format!("    {setting}\n"), "");
        fixture.write("piton.config.pi", &without);
        let (stdout, stderr, code) = fixture.run(&["build"]);
        assert_eq!(code, 0, "{stderr}");
        assert!(!fixture.exists(&format!("dist/index.{extension}")), "{stdout}");
    }
}

#[test]
fn an_unknown_config_key_is_a_warning() {
    let fixture = Fixture::new("config-typo");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    rendrer: yaml\n",
    );
    fixture.write("spec/index.pi", "export anchor A:\n    x: 1\n");
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "a warning, not an error: {stderr}");
    assert!(stderr.contains("unknown-config-key"), "{stderr}");
    assert!(stderr.contains("rendrer"), "{stderr}");
}

#[test]
fn check_without_a_config_checks_everything_under_the_working_directory() {
    let fixture = Fixture::new("check-all");
    fixture.write("ok.pi", "export anchor Fine:\n    value: 1\n");
    fixture.write(
        "nested/broken.pi",
        "export anchor Thing:\n    value: {NotDefined}\n",
    );
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 1, "{stderr}");
    assert!(stderr.contains("`NotDefined` is not in scope"), "{stderr}");
}

#[test]
fn format_reads_stdin_when_given_a_dash() {
    let mut child = Command::new(binary())
        .args(["format", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin");
        stdin
            .write_all(b"from ./x.pi import B, A\nanchor A:\n  value: 1 //tight\n")
            .expect("write");
    }
    let output = child.wait_with_output().expect("wait");
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "from ./x import A, B\n\nanchor A:\n    value: 1 //tight\n"
    );

    let mut child = Command::new(binary())
        .args(["format", "-"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("spawn");
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().expect("stdin");
        stdin.write_all(b"from import\n").expect("write");
    }
    let output = child.wait_with_output().expect("wait");
    assert!(!output.status.success(), "a broken source fails");
    assert!(output.stdout.is_empty(), "and writes nothing to stdout");
}

#[test]
fn agent_prints_its_fluency_without_a_project() {
    let fixture = Fixture::new("fluency-bare");
    let (stdout, stderr, code) = fixture.run(&["agent", "--print-fluency"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("# Piton Fluency"), "{stdout}");

    // A project has its own FLUENCY_PROMPT.md.
    fixture.write("FLUENCY_PROMPT.md", "# Project Fluency\n\nlocal words\n");
    let (stdout, stderr, code) = fixture.run(&["agent", "--print-fluency"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("local words"), "{stdout}");
    assert!(!stdout.contains("# Piton Fluency"), "{stdout}");
}

#[test]
fn reach_marks_a_root_as_a_root() {
    let fixture = full_project("reach-root", "        - {ClaudeCodeAdapter}");
    let (stdout, stderr, code) = fixture.run(&["reach", "ReviewComponents"]);
    assert_eq!(code, 0, "{stderr}");
    // No path reached a root. Thus an edge to the root does not exist, and
    // the report must not name one.
    assert!(
        stdout.contains("ReviewComponents  depth 0  root"),
        "{stdout}"
    );
    assert!(
        !stdout.contains("depth 0  via"),
        "nothing arrives at depth 0: {stdout}"
    );
}

#[test]
fn build_cleans_up_only_what_it_generated() {
    let fixture = full_project("cleanup", "        - {ClaudeCodeAdapter}");
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.exists(".claude/skills/x-release/SKILL.md"));

    // A file that the user wrote in an output directory must stay.
    fixture.write(
        ".claude/skills/mine/SKILL.md",
        "---\nname: mine\n---\n\nhand written\n",
    );

    // Remove the command from the source and rebuild.
    let source = fixture.read("spec/Constructs.pi");
    let trimmed = source.replace(
        "export command Release:\n    description: Cut a release\n    prompt: Run the release checklist end to end.\n\n",
        "",
    );
    assert_ne!(trimmed, source, "the command block should have been found");
    fixture.write("spec/Constructs.pi", &trimmed);

    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("removed"), "{stdout}");
    assert!(!fixture.exists(".claude/skills/x-release/SKILL.md"));
    assert!(
        fixture.exists(".claude/skills/mine/SKILL.md"),
        "cleanup must never touch a file Belay did not write"
    );
}

#[test]
fn a_dry_run_writes_nothing() {
    let fixture = full_project("dry", "        - {ClaudeCodeAdapter}");
    let (stdout, stderr, code) = fixture.run(&["build", "--dry-run"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains(".claude/skills/review-components/SKILL.md"),
        "{stdout}"
    );
    assert!(!fixture.exists(".claude/skills/review-components/SKILL.md"));
}

#[test]
fn an_unknown_adapter_is_rejected() {
    let fixture = Fixture::new("badadapter");
    fixture.write("a.pi", "export anchor A:\n    x: 1\n");
    let (_, stderr, code) = fixture.run(&["compile", "a.pi", "--renderer", "toml"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("unknown renderer `toml`"), "{stderr}");
}

#[test]
fn a_relative_file_argument_resolves() {
    // The keys of the module graph are absolute paths. Thus a relative
    // argument must resolve before it can match a key.
    let fixture = Fixture::new("relative-target");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./Design import Design\n\nexport anchor Root:\n    uses: {Design}\n",
    );
    fixture.write(
        "spec/Design.pi",
        "export anchor Design:\n    palette: blue\n",
    );

    for target in ["spec/Design.pi", "./spec/Design.pi"] {
        let (stdout, stderr, code) = fixture.run(&["reach", target]);
        assert_eq!(code, 0, "`{target}` should be found:\n{stderr}");
        assert!(stdout.contains("Design"), "`{target}`:\n{stdout}");
    }
}

#[test]
fn help_lists_every_documented_command() {
    let output = Command::new(binary()).arg("--help").output().expect("help");
    let text = String::from_utf8_lossy(&output.stdout);
    for command in [
        "agent", "build", "check", "compile", "format", "init", "loc", "lsp", "reach", "slice",
    ] {
        assert!(
            text.contains(command),
            "`{command}` missing from help:\n{text}"
        );
    }
    let _ = Path::new(".");
}

/// Two files. In them, a button reads and refers to a document. There is also
/// an unrelated property at the same level.
fn slice_project(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.write(
        "spec/Document.pi",
        "export anchor Document:\n    name: Untitled\n    save: Writes it to disk.\n",
    );
    fixture.write(
        "spec/ui.pi",
        "from ./Document import Document\n\n\
         export anchor SaveButton:\n    \
         color: blue\n    \
         click: Saves ${Document.name} with @{Document.save}.\n",
    );
    fixture
}

#[test]
fn slice_prints_what_a_target_depends_on() {
    let fixture = slice_project("slice");

    let (stdout, stderr, code) = fixture.run(&["slice", "spec/ui.pi#SaveButton.click"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.starts_with("# SaveButton.click\n"), "{stdout}");
    assert!(
        stdout.contains("### SaveButton.click\n\nReads `Document.name`.\n\nSaves Untitled with Document.save.\n"),
        "{stdout}"
    );
    assert!(stdout.contains("### Document.save\n"), "{stdout}");
    assert!(!stdout.contains("SaveButton.color"), "{stdout}");

    // A property without dependencies is a slice with one item.
    let (stdout, _, code) = fixture.run(&["slice", "spec/ui.pi#SaveButton.color"]);
    assert_eq!(code, 0);
    assert!(!stdout.contains("Document"), "{stdout}");

    // The command finds a bare name in the project. It gives the same bytes.
    let (bare, stderr, code) = fixture.run(&["slice", "SaveButton.color"]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(bare, stdout);
}

#[test]
fn slice_reports_targets_it_cannot_resolve() {
    let fixture = slice_project("slice-errors");
    fixture.write("spec/other.pi", "export anchor SaveButton:\n    color: red\n");

    let cases: [(&[&str], &str); 5] = [
        (&["slice", "spec/missing.pi#SaveButton"], "does not exist"),
        (&["slice", "spec/ui.pi#SaveButon"], "[unresolved-symbol]"),
        (&["slice", "spec/ui.pi#SaveButton.colour"], "did you mean `color`?"),
        (&["slice", "SaveButton"], "[ambiguous-target]"),
        (&["slice", "spec/ui.pi"], "write `spec/ui.pi#Name`"),
    ];
    for (args, expected) in cases {
        let (stdout, stderr, code) = fixture.run(args);
        assert_eq!(code, 1, "{args:?} should fail");
        assert!(stdout.is_empty(), "{args:?}: {stdout}");
        assert!(stderr.contains(expected), "{args:?}:\n{stderr}");
    }
}

/// A Belay project. Its build compiles a skill and the reference that the
/// skill cites. It has an anchor that reads an anchor that the build never
/// writes. It also has a file that no file imports.
fn slice_adapter_project(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.write(
        "piton.config.pi",
        "use @piton/config\nuse @piton/belay\n\nfrom @piton/belay import ClaudeCodeAdapter\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n\n    plugins:\n        - {Belay}\n\nbelay-config Belay:\n    codeRoot: ./src\n\n    adapters:\n        - {ClaudeCodeAdapter}\n",
    );
    fixture.write(
        "spec/Reference.pi",
        "export anchor HouseStyle:\n    description: Every component keeps its props flat.\n    naming: Spell names out.\n",
    );
    fixture.write(
        "spec/Orphan.pi",
        "export anchor Orphan:\n    note: Nothing the build emits cites this.\n",
    );
    fixture.write(
        "spec/Constructs.pi",
        "use @piton/belay\n\nfrom ./Reference import HouseStyle\nfrom ./Orphan import Orphan\n\n\
         export skill ReviewComponents:\n    \
         description: Review a component\n    \
         useWhen: reviewing a component\n    \
         prompt: Read @{HouseStyle.naming} first, then review.\n\n\
         export anchor Uses:\n    \
         note: See ${Orphan.note}\n",
    );
    fixture.write("spec/Loose.pi", "export anchor Loose:\n    note: Unimported.\n");
    fixture.write("spec/index.pi", "from ./Constructs export ReviewComponents, Uses\n");
    fixture
}

#[test]
fn slice_with_an_adapter_cites_what_the_build_writes() {
    let fixture = slice_adapter_project("slice-adapter");

    let (stdout, stderr, code) = fixture.run(&[
        "belay",
            "slice",
        "spec/Constructs.pi#ReviewComponents.prompt",
        "--adapter",
        "claude-code",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("Anchor in `.claude/skills/review-components/SKILL.md`"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Read [HouseStyle.naming](.claude/reference/Reference.md#naming) first"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Anchor in `.claude/reference/Reference.md#house-style`"),
        "{stdout}"
    );
    // An abstract base has no document. Its declarations compile into the
    // anchors that extend it. The slice does not cite the source.
    assert!(
        stdout.contains("Abstract anchor, compiled into the anchors that extend it."),
        "{stdout}"
    );
    assert!(!stdout.contains("spec/"), "{stdout}");
    assert!(!stdout.contains("@piton/"), "{stdout}");

    // The slice also does not cite it for an anchor that others only read. Its
    // value compiles into the document of the reader.
    let (uses, stderr, code) =
        fixture.run(&["belay", "slice", "spec/Constructs.pi#Uses", "--adapter", "claude-code"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(uses.contains("Anchor in `.claude/reference/Constructs.md#uses`"), "{uses}");
    assert!(uses.contains("## Orphan\n\nAnchor with no compiled document of its own.\n"), "{uses}");
    assert!(!uses.contains(".pi"), "{uses}");

    // The build writes each cited location.
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.exists(".claude/skills/review-components/SKILL.md"));
    assert!(fixture
        .read(".claude/reference/Reference.md")
        .contains("## Naming"));

    // A bare name gives the same bytes.
    let (bare, stderr, code) = fixture.run(&[
        "belay",
            "slice",
        "ReviewComponents.prompt",
        "--adapter",
        "claude-code",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert_eq!(bare, stdout);
}

#[test]
fn slice_with_an_adapter_finds_an_anchor_embedded_upstream() {
    // `Leaf` has no document. The build inlines it into `Group.items`. The
    // build inlines `Group.items` into `Index.group`. The dependencies of
    // the slice of `Leaf` do not show this. The anchor that embeds it is upstream.
    let fixture = slice_adapter_project("slice-adapter-embedded");
    fixture.write(
        "spec/Group.pi",
        "export anchor Leaf:\n    note: Only ever embedded.\n\n\
         export anchor Group:\n    \
         intro: A group of leaves.\n    \
         items:\n        - {Leaf}\n",
    );
    fixture.write(
        "spec/index.pi",
        "from ./Constructs export ReviewComponents\nfrom ./Group import Group\n\n\
         export anchor Index:\n    group: {Group}\n",
    );

    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    let index = fixture.read(".claude/reference/index.md");
    assert!(index.contains("### Items\n"), "{index}");
    assert!(index.contains("Only ever embedded."), "{index}");

    let (stdout, stderr, code) = fixture.run(&[
        "belay",
            "slice",
        "spec/Group.pi#Leaf",
        "--adapter",
        "claude-code",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("Anchor embedded in `.claude/reference/index.md#items`"),
        "{stdout}"
    );
    assert!(
        stdout.contains(
            "The entry reaches it through [`Index.group`](.claude/reference/index.md#group) and [`Group.items`](.claude/reference/index.md#items), which are included too."
        ),
        "{stdout}"
    );

    // When the slice cites the source, the chain still starts at the entry of
    // the project. It does not start at the file of the target.
    let (source, stderr, code) = fixture.run(&["slice", "spec/Group.pi#Leaf"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(
        source.contains("The entry reaches it through `Index.group` and `Group.items`"),
        "{source}"
    );
    assert!(source.contains("## Index\n\nAnchor in `spec/index.pi`."), "{source}");
    assert!(!source.contains("A group of leaves."), "{source}");
}

#[test]
fn slice_writes_every_path_relative_to_where_it_runs() {
    // Run from spec/, below the configuration. Slice finds the configuration
    // above it.
    let fixture = slice_adapter_project("slice-here");

    let (stdout, stderr, code) = fixture.run_in(
        "spec",
        &["belay", "slice", "Constructs.pi#ReviewComponents.prompt", "--adapter", "claude-code"],
    );
    assert_eq!(code, 0, "{stderr}");
    assert!(
        stdout.contains("Anchor in `../.claude/skills/review-components/SKILL.md`"),
        "{stdout}"
    );
    assert!(
        stdout.contains("Read [HouseStyle.naming](../.claude/reference/Reference.md#naming) first"),
        "{stdout}"
    );

    let (stdout, stderr, code) = fixture.run_in("spec", &["slice", "Constructs.pi#Uses"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Anchor in `Constructs.pi`"), "{stdout}");
    assert!(stdout.contains("## Orphan\n\nAnchor in `Orphan.pi`"), "{stdout}");

    fixture.mkdir("src/deep");
    let (stdout, stderr, code) = fixture.run_in("src/deep", &["slice", "Uses"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Anchor in `../../spec/Constructs.pi`"), "{stdout}");
}

#[test]
fn slice_with_an_adapter_needs_a_target_the_build_writes() {
    let fixture = slice_adapter_project("slice-adapter-errors");

    let cases: [(&[&str], &[&str]); 4] = [
        (
            &["belay", "slice", "spec/Orphan.pi#Orphan.note", "--adapter", "claude-code"],
            &["`Orphan` is never compiled"],
        ),
        (
            &["belay", "slice", "spec/Loose.pi#Loose", "--adapter", "claude-code"],
            &["is not part of what the build compiles"],
        ),
        (
            &["belay", "slice", "Loose", "--adapter", "claude-code"],
            &["[unresolved-symbol]", "only what the build compiles is searched"],
        ),
        (
            &["belay", "slice", "Loose", "--adapter", "codex"],
            &["`codex` is not a target this project builds; it builds `claude-code`"],
        ),
    ];
    for (args, expected) in cases {
        let (stdout, stderr, code) = fixture.run(args);
        assert_eq!(code, 1, "{args:?} should fail");
        assert!(stdout.is_empty(), "{args:?}: {stdout}");
        for text in expected {
            assert!(stderr.contains(text), "{args:?}:\n{stderr}");
        }
    }

    // Without an adapter, the same targets slice from the source.
    let (_, stderr, code) = fixture.run(&["slice", "spec/Loose.pi#Loose"]);
    assert_eq!(code, 0, "{stderr}");

    // A project without Belay has no compiled location to cite.
    let plain = slice_project("slice-adapter-plain");
    let (_, stderr, code) = plain.run(&["belay", "slice", "SaveButton", "--adapter", "claude-code"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("no Belay configuration"), "{stderr}");
}

/// The projects `piton init` starts, each a directory and the arguments that
/// answer its questions. Between them they take every part.
const INIT_PROJECTS: &[(&str, &[&str])] = &[
    ("basic-json", &["--type", "basic"]),
    ("basic-yaml", &["--type", "basic", "--renderer", "yaml"]),
    ("basic-markdown", &["--type", "basic", "-r", "markdown"]),
    ("plain-application", &["--type", "application", "--no-belay", "--no-testing"]),
    ("tested-application", &["--type", "application", "--no-belay"]),
    ("belay-application", &["--type", "application", "--no-crux"]),
    ("crux-application", &["--type", "application"]),
    ("rooted-application", &["--type", "application", "--no-crux", "--code-root", ".", "--instruction-root", "spec/guide"]),
    ("library", &["--type", "tether", "--no-testing"]),
    ("tested-library", &["--type", "tether", "--testing"]),
];

#[test]
fn every_kind_of_project_starts_one_that_checks_and_builds() {
    let fixture = Fixture::new("init-projects");
    stub_crux(&fixture);

    for (name, answers) in INIT_PROJECTS {
        // The tests do not connect to GitHub. Thus they do not tether. They
        // tether the dependencies of a project from a stand-in.
        let mut args = vec!["init", name, "--no-tether"];
        args.extend_from_slice(answers);
        let (stdout, stderr, code) = fixture.run(&args);
        assert_eq!(code, 0, "{name}: {stderr}");
        assert!(stdout.contains(&format!("{name}/piton.config.pi")), "{name}: {stdout}");
        tether_stub_crux(&fixture, name);

        let (stdout, stderr, code) = fixture.run_in(name, &["check"]);
        assert_eq!(code, 0, "{name}: {stdout}{stderr}");
        assert!(!stderr.contains("warning"), "{name}: {stderr}");
        let (stdout, stderr, code) = fixture.run_in(name, &["format", "--check"]);
        assert_eq!(code, 0, "{name} is not canonically formatted: {stdout}{stderr}");
        let (stdout, stderr, code) = fixture.run_in(name, &["build"]);
        assert_eq!(code, 0, "{name}: {stdout}{stderr}");
    }

    assert!(fixture.exists("basic-json/dist/index.json"));
    assert!(fixture.exists("basic-yaml/dist/index.yaml"));
    assert!(fixture.read("basic-yaml/piton.config.pi").contains("renderer: yaml"));
    assert!(fixture.read("basic-json/spec/index.pi").contains("What basic-json is"), "the name fills the part in");
    assert!(fixture.exists("plain-application/dist/index.json"));
    assert!(!fixture.read("plain-application/piton.config.pi").contains("belay"));
    assert!(fixture.exists("belay-application/.claude/skills/review-change/SKILL.md"));
    assert!(fixture.exists("belay-application/src/CLAUDE.md"));
    assert!(!fixture.read("belay-application/piton.config.pi").contains("dependencies"));
    assert!(fixture.exists("crux-application/.claude/skills/crux-stand-in/SKILL.md"));
    assert!(fixture.exists("crux-application/.claude/skills/review-change/SKILL.md"));
    assert!(fixture.exists("rooted-application/spec/guide/Source.pi"));
    assert!(fixture.exists("rooted-application/CLAUDE.md"), "the code root is the project");
    assert!(!fixture.exists("rooted-application/README.md"), "the code root's own files stay out of the project root");
    let library = fixture.read("library/piton.config.pi");
    assert!(library.contains("piton-package Library:\n    name: library\n"), "{library}");
    assert!(!library.contains("belay"), "{library}");
    assert!(fixture.read("library/spec/index.pi").contains("export ReviewComponent"), "the example skill is exported");
}

#[test]
fn a_tether_ships_its_example_skill_to_the_projects_that_tether_it() {
    let fixture = Fixture::new("init-tether-skill");
    let (_, stderr, code) = fixture.run(&["init", "lib", "--type", "tether"]);
    assert_eq!(code, 0, "{stderr}");
    let (_, stderr, code) = fixture.run(&["init", "app", "--type", "application", "--no-crux", "--no-testing"]);
    assert_eq!(code, 0, "{stderr}");
    let config = fixture.read("app/piton.config.pi");
    fixture.write(
        "app/piton.config.pi",
        &config.replace("    plugins:", "    dependencies:\n        - ../lib\n\n    plugins:"),
    );
    let index = fixture.read("app/spec/index.pi");
    fixture.write("app/spec/index.pi", &format!("{index}from lib export ReviewComponent\n"));

    let (stdout, stderr, code) = fixture.run_in("app", &["tether"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    let (stdout, stderr, code) = fixture.run_in("app", &["check"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    let (stdout, stderr, code) = fixture.run_in("app", &["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(fixture.exists("app/.claude/skills/review-component/SKILL.md"));
}

#[test]
fn init_sets_up_piton_test_against_what_each_type_has() {
    let fixture = Fixture::new("init-testing");
    let (_, stderr, code) = fixture.run(&["init", "specbase", "--type", "tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.read("specbase/piton.config.pi").contains("test-config Tests:\n    against: spec\n"));

    // The list does not use an agent. It shows the example test.
    let (stdout, stderr, code) = fixture.run_in("specbase", &["test", "--list"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("AnchorsAreDescribed"), "{stdout}");
    assert!(stdout.contains("against spec"), "{stdout}");
    assert!(stderr.contains("1 test in 1 file"), "{stderr}");

    let (_, stderr, code) = fixture.run(&["init", "app", "--type", "application", "--no-crux"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("with Belay for claude-code and piton test"), "{stderr}");
    let (stdout, stderr, code) = fixture.run_in("app", &["test", "--list"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("against both"), "{stdout}");

    // Testing is the default; --no-testing leaves it out.
    let (_, stderr, code) = fixture.run(&["init", "untested", "--type", "tether", "--no-testing"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!fixture.read("untested/piton.config.pi").contains("test-config"));
    assert!(!fixture.exists("untested/spec/tests"));
}

/// The crux package as `stub-crux/`. It has one skill, with the name `crux`.
fn stub_crux(fixture: &Fixture) {
    fixture.write(
        "stub-crux/piton.config.pi",
        "use @piton/config\nuse @piton/packaging\n\nexport piton-config Stub:\n    root: ./spec\n\n    packages:\n        - {Crux}\n\npiton-package Crux:\n    name: crux\n    root: ./spec\n",
    );
    fixture.write(
        "stub-crux/spec/index.pi",
        "use @piton/belay\n\nexport skill CruxStandIn:\n    description: Stands in for crux.\n    useWhen: testing\n",
    );
}

/// When the project in `name` requires crux, this function changes it to use
/// the stand-in crux. Then it tethers it.
fn tether_stub_crux(fixture: &Fixture, name: &str) {
    let config = format!("{name}/piton.config.pi");
    let text = fixture.read(&config);
    const CRUX: &str = "https://github.com/piton-lang/crux.git";
    if !text.contains(CRUX) {
        return;
    }
    let depth = name.split('/').count();
    let stub = format!("{}stub-crux", "../".repeat(depth));
    fixture.write(&config, &text.replace(CRUX, &stub));
    let (stdout, stderr, code) = fixture.run_in(name, &["tether"]);
    assert_eq!(code, 0, "{name}: {stdout}{stderr}");
    assert!(fixture.exists(&format!("{name}/tethers/crux/index.pi")), "{name}");
}

#[test]
fn init_leaves_tethering_to_later_when_asked() {
    let fixture = Fixture::new("init-no-tether");
    // Without a terminal, an application takes Belay and the crux skills.
    let (stdout, stderr, code) = fixture.run(&["init", "app", "--type", "application", "--no-tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stdout.contains("tethered"), "{stdout}");
    assert!(!fixture.exists("app/tethers"));
    assert!(stderr.contains("piton tether"), "the next steps say to tether: {stderr}");
    let config = fixture.read("app/piton.config.pi");
    assert!(config.contains("- https://github.com/piton-lang/crux.git"), "{config}");
    let index = fixture.read("app/spec/index.pi");
    assert!(index.contains("from ./agent export *\nfrom ./instructions export *\n"), "{index}");
    assert!(index.contains("\nfrom crux export *\n"), "{index}");

    // A project without dependencies has no package to tether.
    let (_, stderr, code) = fixture.run(&["init", "plain", "--type", "basic"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(!stderr.contains("piton tether"), "{stderr}");
}

#[test]
fn init_builds_a_belay_project_for_the_adapters_chosen() {
    let fixture = Fixture::new("init-adapters");
    for adapter in ["claude-code", "codex", "opencode", "copilot", "kilo", "cline"] {
        let (_, stderr, code) =
            fixture.run(&["init", adapter, "--type", "application", "--no-crux", "--adapter", adapter]);
        assert_eq!(code, 0, "{adapter}: {stderr}");
        let (stdout, stderr, code) = fixture.run_in(adapter, &["format", "--check"]);
        assert_eq!(code, 0, "{adapter}: {stdout}{stderr}");
        let (stdout, stderr, code) = fixture.run_in(adapter, &["build"]);
        assert_eq!(code, 0, "{adapter}: {stdout}{stderr}");
    }
    assert!(fixture.exists("codex/.agents/skills/review-change/SKILL.md"));
    assert!(
        !fixture.exists("codex/.claude"),
        "only the chosen adapter is built"
    );
    assert!(fixture.exists("opencode/.opencode/skills/review-change/SKILL.md"));
    assert!(
        fixture.read("opencode/opencode.json").contains(r#""instructions": ["src/**/AGENTS.md"]"#),
        "OpenCode is told to load the instructions in the code root"
    );
    assert!(!fixture.exists("codex/opencode.json"), "only the chosen adapter's files are written");
    assert!(!fixture.exists("codex/.adapters"));
    assert!(fixture.exists("kilo/kilo.json"), "Kilo is told to hide the command skills of other tools");
    let (_, stderr, code) =
        fixture.run(&["init", "pair", "--type", "application", "--no-crux", "--adapter", "claude-code", "--adapter", "kilo"]);
    assert_eq!(code, 0, "{stderr}");
    let (stdout, stderr, code) = fixture.run_in("pair", &["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");

    let (_, stderr, code) = fixture.run(&[
        "init",
        "several",
        "--type",
        "application",
        "--no-crux",
        "--adapter",
        "codex,claude-code",
        "-a",
        "codex",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("for claude-code, codex"), "{stderr}");
    let config = fixture.read("several/piton.config.pi");
    assert!(
        config.contains("import ClaudeCodeAdapter, CodexAdapter"),
        "{config}"
    );
    assert!(
        config.contains("- {ClaudeCodeAdapter}\n        - {CodexAdapter}\n"),
        "{config}"
    );
    let (stdout, stderr, code) = fixture.run_in("several", &["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");

    let (_, stderr, code) =
        fixture.run(&["init", "bad", "--type", "application", "--adapter", "cursor"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("`cursor` is not an adapter"), "{stderr}");
    assert!(!fixture.exists("bad"), "nothing is written on an error");
}

#[test]
fn init_names_the_project_after_its_directory() {
    let fixture = Fixture::new("init-name");
    fixture.write("shared-ui/.keep", "");
    let (stdout, stderr, code) = fixture.run_in("shared-ui", &["init", ".", "--type", "tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.lines().any(|line| line == "piton.config.pi"), "{stdout}");
    let config = fixture.read("shared-ui/piton.config.pi");
    assert!(config.contains("    name: shared-ui\n"), "{config}");
    assert!(!stderr.contains("cd ."), "{stderr}");

    let (_, stderr, code) = fixture.run(&["init", "nested/widgets", "--type", "tether"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(fixture.read("nested/widgets/piton.config.pi").contains("    name: widgets\n"));
}

#[test]
fn init_never_overwrites_a_file() {
    let fixture = Fixture::new("init-existing");
    fixture.write("piton.config.pi", "// mine\n");

    let (stdout, stderr, code) = fixture.run(&["init", "--type", "basic"]);
    assert_eq!(code, 1);
    assert!(stdout.is_empty(), "{stdout}");
    assert!(stderr.contains("nothing was written"), "{stderr}");
    assert!(stderr.contains("note: piton.config.pi"), "{stderr}");
    assert_eq!(fixture.read("piton.config.pi"), "// mine\n");
    assert!(!fixture.exists("spec"), "no file is written when any would be overwritten");
}

#[test]
fn init_refuses_answers_the_project_does_not_take() {
    let fixture = Fixture::new("init-refuse");

    // Without a terminal for questions, the user must name the type.
    let (_, stderr, code) = fixture.run(&["init"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("pick the type of project with --type"), "{stderr}");

    for (args, message) in [
        (&["--type", "nope"][..], "`nope` is not a type of project; the types are"),
        (&["--type", "basic", "--renderer", "toml"], "`toml` is not a renderer"),
        (&["--type", "application", "--renderer", "yaml"], "--renderer is only for a basic project"),
        (&["--type", "basic", "--testing"], "--testing is only for an application or a tether"),
        (&["--type", "tether", "--belay"], "--belay is only for an application"),
        (&["--type", "tether", "--crux"], "--crux is only for an application"),
        (&["--type", "application", "--no-belay", "--crux"], "--crux is only for an application that uses Belay"),
        (&["--type", "application", "--no-belay", "-a", "codex"], "--adapter is only for an application that uses Belay"),
        (&["--type", "application", "--instruction-root", "./instructions"], "the instruction root has to be beneath ./spec"),
        (&["--type", "application", "--instruction-root", "./spec"], "the instruction root has to be beneath ./spec"),
        (&["--type", "application", "--code-root", "../elsewhere"], "has to be a path inside the project"),
    ] {
        let mut all = vec!["init", "refused"];
        all.extend_from_slice(args);
        let (_, stderr, code) = fixture.run(&all);
        assert_eq!(code, 1, "{args:?}");
        assert!(stderr.contains(message), "{args:?}: {stderr}");
    }
    assert!(!fixture.exists("refused"), "nothing is written on an error");
    assert!(!fixture.exists("piton.config.pi"));
}

#[test]
fn a_markdown_link_an_author_writes_is_passed_through() {
    // Piton has no link syntax. Thus a Markdown link or image in prose is
    // text. Belay checks the links that it makes from references. It never
    // checks these links.
    let fixture = slice_adapter_project("authored-links");
    fixture.write(
        "spec/Reference.pi",
        "export anchor HouseStyle:\n    \
         description: Every component keeps its props flat.\n    \
         naming: Spell names out.\n    \
         syntax:\n        \\\\\\\n        \
         ![A diagram of the parser](./images/parser.png)\n        \\\\\\\n    \
         guide: See [the guide](../docs/guide.md#start) before changing it.\n",
    );

    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    let reference = fixture.read(".claude/reference/Reference.md");
    assert!(reference.contains("![A diagram of the parser](./images/parser.png)"), "{reference}");
    assert!(reference.contains("[the guide](../docs/guide.md#start)"), "{reference}");
}

#[test]
fn rebuilding_produces_identical_bytes() {
    let fixture = full_project(
        "determinism",
        "        - {ClaudeCodeAdapter}\n        - {CodexAdapter}",
    );
    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");

    let paths = [
        ".claude/skills/review-components/SKILL.md",
        ".claude/agents/reviewer.md",
        ".codex/agents/reviewer.toml",
        "src/components/button/CLAUDE.md",
        "src/components/button/AGENTS.md",
    ];
    let before: Vec<String> = paths.iter().map(|p| fixture.read(p)).collect();

    let (_, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stderr}");
    let after: Vec<String> = paths.iter().map(|p| fixture.read(p)).collect();
    assert_eq!(before, after, "a second build must produce the same bytes");
}

#[test]
fn compile_can_report_what_it_read() {
    let fixture = Fixture::new("compile-dependencies");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n",
    );
    fixture.write("spec/base.pi", "export anchor Base:\n    kind: base\n");
    fixture.write(
        "spec/index.pi",
        "from ./base import Base\n\nexport anchor Thing:\n    uses: {Base}\n",
    );

    let (stdout, stderr, code) = fixture.run(&[
        "compile",
        "--renderer",
        "json",
        "--dependencies",
        "spec/index.pi",
    ]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("\"value\""), "{stdout}");
    // The imported file is a dependency, but the caller did not name it. All
    // paths are absolute, but the argument was relative.
    let base = fixture.dir.join("spec/base.pi");
    let index = fixture.dir.join("spec/index.pi");
    let answer: serde_json::Value = serde_json::from_str(&stdout).expect("json");
    let read: Vec<PathBuf> = answer["dependencies"].as_array().expect("a list").iter().map(|path| path.as_str().expect("a path").into()).collect();
    assert!(read.contains(&base) && read.contains(&index), "{stdout}");
    // A bundled package is in the binary. A tool cannot watch it.
    assert!(!stdout.contains("\"@piton"), "{stdout}");
}

#[test]
fn agent_prints_its_fluency_without_building_or_launching() {
    let fixture = full_project("print-fluency", "        - {CodexAdapter}\n");
    for args in [
        &["agent", "--print-fluency"][..],
        &["agent", "claude", "--print-fluency"],
    ] {
        let (stdout, stderr, code) = fixture.run(args);
        assert_eq!(code, 0, "{stderr}");
        assert!(
            stdout.contains("This project is written in Piton"),
            "{stdout}"
        );
        assert!(
            stdout.contains("AGENTS.md"),
            "follows the configured adapter:\n{stdout}"
        );
        assert!(
            stdout.contains("# Piton Fluency"),
            "carries the language reference:\n{stdout}"
        );
    }
    assert!(
        !fixture.exists("AGENTS.md"),
        "printing the prompt builds nothing"
    );
}

#[test]
fn build_output_references_point_into_the_output_tree() {
    let fixture = Fixture::new("dist-references");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n",
    );
    fixture.write("spec/components/Button.pi", "export anchor Button:\n    color: blue\n");
    fixture.write(
        "spec/index.pi",
        "use @piton/belay\n\nfrom @piton/belay import BELAY_PROJECT_ROOT\nfrom ./components/Button import Button\n\nexport anchor Index:\n    link: @{Button.color}\n    root: ${BELAY_PROJECT_ROOT}\n",
    );
    let (stdout, stderr, code) = fixture.run(&["build"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    let index = fixture.read("dist/index.json");
    assert!(index.contains("\"link\": \"./components/Button.json:Button.color\""), "{index}");
    assert!(!index.contains('\u{e000}'), "internal markers must not leak: {index}");
    assert!(index.contains("\"root\": \"..\""), "{index}");
    assert!(fixture.exists("dist/components/Button.json"));
}

#[test]
fn the_language_server_accepts_the_stdio_flag() {
    // Many language clients of editors start a server with `--stdio`. VS Code
    // is one example. If the server refuses the flag, it stops before output.
    use std::io::{Read, Write};
    let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_piton"))
        .args(["lsp", "--stdio"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("piton lsp --stdio");
    let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"processId":null,"rootUri":null,"capabilities":{}}}"#;
    let mut stdin = child.stdin.take().expect("stdin");
    write!(stdin, "Content-Length: {}\r\n\r\n{body}", body.len()).expect("write");
    stdin.flush().expect("flush");
    let mut stdout = child.stdout.take().expect("stdout");
    let mut header = Vec::new();
    let mut byte = [0u8; 1];
    while !header.ends_with(b"\r\n\r\n") {
        let read = stdout.read(&mut byte).expect("read");
        assert!(read > 0, "the server exited without answering");
        header.push(byte[0]);
    }
    let header = String::from_utf8_lossy(&header);
    let length: usize = header
        .lines()
        .find_map(|line| line.strip_prefix("Content-Length: "))
        .and_then(|value| value.trim().parse().ok())
        .expect("a content length");
    let mut response = vec![0u8; length];
    stdout.read_exact(&mut response).expect("response");
    let _ = child.kill();
    let response = String::from_utf8_lossy(&response);
    assert!(response.contains("\"capabilities\""), "{response}");
    // Hover and code lenses show compiled outputs. Before, they were document
    // links over full anchor bodies. Thus an editor underlined the body as a
    // link. Also, each hover showed one tooltip for each adapter.
    assert!(!response.contains("documentLinkProvider"), "{response}");
}

#[test]
fn reach_leaves_out_tethers_unless_asked() {
    let fixture = Fixture::new("reach-tethers");
    fixture.write(
        "piton.config.pi",
        "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n",
    );
    fixture.write(
        "spec/index.pi",
        "from kit import Used\n\nexport anchor Main:\n    value: {Used}\n",
    );
    fixture.write(
        "tethers/kit/index.pi",
        "export anchor Used:\n    value: 1\n\nexport anchor Spare:\n    value: 2\n",
    );
    fixture.write("tethers/kit/Loose.pi", "export anchor LooseThing:\n    value: 3\n");

    let (stdout, stderr, code) = fixture.run(&["reach", "--no-paths"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Main"), "{stdout}");
    assert!(!stdout.contains("tethers"), "{stdout}");
    assert!(!stdout.contains("Spare"), "{stdout}");
    assert!(stdout.contains("1 anchor reachable, 0 unreachable"), "{stdout}");
    assert!(stdout.contains("1 module loaded"), "{stdout}");

    let (stdout, stderr, code) = fixture.run(&["reach", "--no-paths", "--include-tethers"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Used"), "{stdout}");
    assert!(stdout.contains("Spare"), "{stdout}");
    assert!(stdout.contains("Loose.pi"), "{stdout}");
    assert!(
        stdout.contains("2 anchors reachable, 2 unreachable (1 in 1 never-imported file)"),
        "{stdout}"
    );
}

// piton: Baseline.status
/// An error anywhere in the specification stops each acknowledgement, and
/// the status says so to a person and to a program.
#[test]
fn an_error_of_the_specification_stops_acknowledgement() {
    let fixture = Fixture::new("ack-errors");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "from ./app export *\n");
    fixture.write("spec/app.pi", "export anchor Export:\n    description: The export.\n");
    let (out, err, code) = fixture.run(&["baseline", "init"]);
    assert_eq!(code, 0, "{out}{err}");
    let state = fixture.read(".piton/baseline.json");
    assert!(!state.contains("#Export"), "a new baseline acknowledges nothing");

    fixture.write("spec/index.pi", "from ./app export *\nfrom ./gone import Gone\n");
    assert_ne!(fixture.run(&["check"]).2, 0);
    for args in [vec!["acknowledge", "--all"], vec!["acknowledge", "Export"], vec!["baseline", "init", "--acknowledge-all"]] {
        let (out, err, code) = fixture.run(&args);
        assert_ne!(code, 0, "{args:?}: {out}{err}");
    }
    assert_eq!(fixture.read(".piton/baseline.json"), state);
    for command in ["status", "outstanding"] {
        let (out, err, code) = fixture.run(&[command]);
        assert!(code != 0 && format!("{out}{err}").contains("gone"), "{command} {code}: {out}{err}");
        let (out, _, code) = fixture.run(&[command, "--format", "json"]);
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert!(code != 0 && !value["errors"].as_array().unwrap().is_empty(), "{command}: {out}");
    }

    fixture.write("spec/index.pi", "from ./app export *\n");
    assert_eq!(fixture.run(&["acknowledge", "--all"]).2, 0);
    let (out, _, code) = fixture.run(&["status"]);
    assert!(code == 0 && out.contains("0 outstanding"), "{out}");
}

/// A declaration that the entry point no longer reaches leaves the compiled
/// output. The status says so. A root that nothing ever reached is legal.
#[test]
fn a_lost_declaration_of_the_output_shows_in_the_status() {
    let fixture = Fixture::new("ack-reach");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "from ./app export *\nfrom ./extra export *\n");
    fixture.write("spec/app.pi", "export anchor Export:\n    description: The export.\n");
    fixture.write("spec/extra.pi", "export anchor History:\n    description: The undo history.\n");
    fixture.write("spec/notes.pi", "export anchor Notes:\n    description: An independent root.\n");
    assert_eq!(fixture.run(&["baseline", "init", "--acknowledge-all"]).2, 0);
    let (out, _, _) = fixture.run(&["status", "--format", "json"]);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&out).unwrap()["unreached"], serde_json::json!([]), "{out}");

    fixture.write("spec/index.pi", "from ./app export *\n");
    let (out, _, code) = fixture.run(&["status", "--format", "json"]);
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    let lost = value["unreached"].to_string();
    assert!(lost.contains("History") && !lost.contains("Notes"), "{out}");
    assert_eq!(code, 0, "it is a report, not an error");
    assert!(fixture.run(&["status"]).0.contains("History"));
    assert_eq!(fixture.run(&["check"]).2, 0);
}

/// A damaged baseline stops the commands that depend on it, and stays.
#[test]
fn a_damaged_baseline_stops_the_commands() {
    let fixture = Fixture::new("ack-damage");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "export anchor Export:\n    description: The export.\n");
    fixture.write(".piton/baseline.json", "{\"version\":1,");
    for args in [vec!["status"], vec!["outstanding"], vec!["acknowledge", "--all"], vec!["baseline", "init"]] {
        let (out, err, code) = fixture.run(&args);
        assert!(code != 0 && err.contains("baseline.json"), "{args:?} {code}: {out}{err}");
    }
    assert_eq!(fixture.read(".piton/baseline.json"), "{\"version\":1,");
    // The tools that need no state still work.
    assert_eq!(fixture.run(&["query", "Export"]).2, 0);
}

/// A project whose entry file is gone is broken. Each command names the file
/// and the repair, and none creates it.
// piton: Build.entry
#[test]
fn a_missing_entry_gives_an_actionable_diagnostic() {
    let fixture = Fixture::new("no-entry");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n");
    for other in [false, true] {
        if other {
            fixture.write("spec/other.pi", "export anchor Other:\n    description: A file that stays.\n");
        } else {
            fixture.mkdir("spec");
        }
        for args in [&["check"][..], &["build"], &["reach"], &["status"], &["list"]] {
            let (out, err, code) = fixture.run(args);
            let text = format!("{out}{err}");
            assert!(!text.contains("panicked") && code != 101, "{args:?}: {text}");
            if ["check", "build", "reach"].contains(&args[0]) {
                assert!(code != 0 && text.contains("index.pi") && text.contains("set `entry` in piton.config.pi"), "{args:?}: {text}");
            }
            assert!(!fixture.exists("spec/index.pi"), "{args:?} made the entry");
        }
    }
    assert_eq!(fixture.read("spec/other.pi"), "export anchor Other:\n    description: A file that stays.\n");
    // The repair that the message gives works.
    fixture.write("spec/index.pi", "from ./other import Other\n\nexport anchor App:\n    uses: @{Other}\n");
    let (out, err, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{out}{err}");
}

/// A small project for the commands of the baseline.
fn baseline_project(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "from ./app export *\n");
    fixture.write("spec/app.pi", "export anchor Export:\n    description: The export.\n\nexport anchor Other:\n    description: The other.\n");
    assert_eq!(fixture.run(&["baseline", "init"]).2, 0);
    fixture
}

// piton: Baseline.description
/// `piton status` is the old spelling of `piton baseline status`.
#[test]
fn status_is_an_alias_of_baseline_status() {
    let fixture = baseline_project("alias-status");
    for format in [None, Some("json")] {
        let mut old = vec!["status"];
        let mut new = vec!["baseline", "status"];
        if let Some(format) = format {
            old.extend(["--format", format]);
            new.extend(["--format", format]);
        }
        let (out, err, code) = fixture.run(&new);
        assert_eq!(code, 0, "{out}{err}");
        assert!(out.contains("outstanding"), "{out}");
        assert_eq!(fixture.run(&old), (out, err, code));
    }
    // A damaged baseline gives the same error and exit status in both forms.
    fixture.write(".piton/baseline.json", "{\"version\":1,");
    let new = fixture.run(&["baseline", "status"]);
    assert_eq!(new.2, 1, "{new:?}");
    assert_eq!(fixture.run(&["status"]), new);
}

/// `piton outstanding` is the old spelling of `piton baseline outstanding`.
#[test]
fn outstanding_is_an_alias_of_baseline_outstanding() {
    let fixture = baseline_project("alias-outstanding");
    let new = fixture.run(&["baseline", "outstanding"]);
    assert_eq!(new.2, 0, "{new:?}");
    assert!(new.0.contains("Export"), "{new:?}");
    assert_eq!(fixture.run(&["outstanding"]), new);
    let new = fixture.run(&["baseline", "outstanding", "Export", "--format", "json"]);
    assert_eq!(fixture.run(&["outstanding", "Export", "--format", "json"]), new);
}

/// `piton acknowledge` is the old spelling of `piton baseline acknowledge`.
#[test]
fn acknowledge_is_an_alias_of_baseline_acknowledge() {
    let fixture = baseline_project("alias-acknowledge");
    let (out, err, code) = fixture.run(&["acknowledge", "Export"]);
    assert_eq!(code, 0, "{out}{err}");
    let (out, err, code) = fixture.run(&["baseline", "acknowledge", "Other"]);
    assert_eq!(code, 0, "{out}{err}");
    let (out, _, _) = fixture.run(&["baseline", "status"]);
    assert!(out.contains("0 outstanding"), "{out}");
    // A refusal has the same exit status in both forms.
    let old = fixture.run(&["acknowledge", "Export", "--expect", "nothing"]);
    let new = fixture.run(&["baseline", "acknowledge", "Export", "--expect", "nothing"]);
    assert!(old.2 != 0 && old == new, "{old:?} {new:?}");
}

/// The help lists the commands of the baseline below `piton baseline`, and
/// does not list the old spellings.
#[test]
fn the_help_lists_only_the_new_command_forms() {
    let fixture = Fixture::new("help-forms");
    let (help, _, code) = fixture.run(&["--help"]);
    assert_eq!(code, 0);
    let listed: Vec<&str> = help
        .lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    for hidden in ["status", "outstanding", "acknowledge", "update"] {
        assert!(!listed.contains(&hidden), "{hidden} is listed: {help}");
    }
    for shown in ["baseline", "source", "tether", "references"] {
        assert!(listed.contains(&shown), "{shown} is missing: {help}");
    }
    let (help, _, _) = fixture.run(&["baseline", "--help"]);
    for command in ["init", "status", "outstanding", "acknowledge"] {
        assert!(help.contains(&format!("  {command} ")), "{command}: {help}");
    }
    let (help, _, _) = fixture.run(&["source", "--help"]);
    for command in ["outline", "symbol", "find", "refs", "tests", "search"] {
        assert!(help.contains(&format!("  {command} ")), "{command}: {help}");
    }
    let (help, _, code) = fixture.run(&["source", "symbol", "--help"]);
    assert!(code == 0 && help.contains("<FILE> <NAME>"), "{help}");
    let (help, _, _) = fixture.run(&["tether", "--help"]);
    assert!(help.contains("--reinstall") && help.contains("--force") && help.contains("--diff"), "{help}");
    let (help, _, _) = fixture.run(&["references", "--help"]);
    assert!(help.contains("piton dependents --depth 1"), "{help}");
    let (help, _, _) = fixture.run(&["check", "--help"]);
    assert!(help.contains("--format"), "{help}");
}

// piton: Source.subcommands
/// Each action of `piton source` is a subcommand. The command line keeps its
/// old spelling, and `--limit` goes before or after the action.
#[test]
fn source_actions_are_subcommands_with_the_old_spelling() {
    let fixture = Fixture::new("source-actions");
    fixture.write("lib.rs", "pub fn alpha() {}\n\npub fn beta() {\n    alpha();\n}\n\n#[test]\nfn alpha_works() {\n    alpha();\n}\n");
    let (out, err, code) = fixture.run(&["source", "outline", "lib.rs"]);
    assert!(code == 0 && out.contains("alpha") && out.contains("beta"), "{out}{err}");
    let (out, err, code) = fixture.run(&["source", "symbol", "lib.rs", "beta"]);
    assert_eq!((out.as_str(), code), ("3  pub fn beta() {\n4      alpha();\n5  }\n", 0), "{err}");
    let (out, err, code) = fixture.run(&["source", "find", "beta"]);
    assert!(code == 0 && out.contains("lib.rs:3"), "{out}{err}");
    let (out, err, code) = fixture.run(&["source", "refs", "alpha"]);
    assert!(code == 0 && out.contains("lib.rs:4"), "{out}{err}");
    let (out, err, code) = fixture.run(&["source", "tests", "alpha"]);
    assert!(code == 0 && out.contains("alpha_works"), "{out}{err}");
    let (out, err, code) = fixture.run(&["source", "search", "alpha();"]);
    assert!(code == 0 && out.lines().count() == 2, "{out}{err}");
    let before = fixture.run(&["source", "--limit", "1", "search", "alpha();"]);
    let after = fixture.run(&["source", "search", "alpha();", "--limit", "1"]);
    assert_eq!(before, after);
    assert!(before.0.contains("raise --limit"), "{before:?}");
    // A missing argument is a usage error of clap.
    assert_eq!(fixture.run(&["source", "symbol", "lib.rs"]).2, 2);
    assert_eq!(fixture.run(&["source", "unknown"]).2, 2);
}

// piton: Query.family
/// `piton references` is `piton dependents --depth 1`.
#[test]
fn references_is_dependents_at_depth_one() {
    let fixture = Fixture::new("references");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "export anchor Base:\n    description: The base.\n\nexport anchor Middle extends Base:\n    note: x\n\nexport anchor Top extends Middle:\n    note: y\n");
    for format in ["text", "json"] {
        let references = fixture.run(&["references", "Base", "--format", format]);
        let dependents = fixture.run(&["dependents", "Base", "--depth", "1", "--format", format]);
        assert_eq!(references.2, 0, "{references:?}");
        assert_eq!(references, dependents);
        assert!(references.0.contains("Middle"), "{references:?}");
    }
}

// piton: Check.namedArguments
/// `piton check --format json` prints each diagnostic as data, with the same
/// exit status as the text form.
#[test]
fn check_prints_diagnostics_as_json() {
    let fixture = Fixture::new("check-json");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Test:\n    root: ./spec\n");
    fixture.write("spec/index.pi", "from ./gone import Gone\n\nexport anchor A:\n    description: The a.\n");
    let (out, err, code) = fixture.run(&["check", "--format", "json"]);
    assert_eq!(code, 1, "{out}{err}");
    assert_eq!(fixture.run(&["check"]).2, 1);
    let value: serde_json::Value = serde_json::from_str(&out).unwrap_or_else(|e| panic!("{e}: {out}"));
    let first = &value["diagnostics"][0];
    assert_eq!(first["file"], "spec/index.pi", "{out}");
    assert_eq!(first["line"], 1, "{out}");
    assert!(first["column"].as_u64().unwrap() >= 1, "{out}");
    assert_eq!(first["severity"], "error", "{out}");
    assert!(first["code"].as_str().is_some_and(|code| !code.is_empty()), "{out}");
    assert!(first["message"].as_str().is_some_and(|m| m.contains("gone")), "{out}");
    assert!(first.get("help").is_some(), "{out}");
    assert!(value["errors"].as_u64().unwrap() >= 1, "{out}");

    fixture.write("spec/index.pi", "export anchor A:\n    description: The a.\n");
    let (out, err, code) = fixture.run(&["check", "--format", "json"]);
    assert_eq!(code, 0, "{out}{err}");
    let value: serde_json::Value = serde_json::from_str(&out).unwrap();
    assert_eq!(value, serde_json::json!({"diagnostics": [], "errors": 0, "warnings": 0}));
}
