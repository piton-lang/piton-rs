//! Plugins installed in a project, end to end.
//!
//! The bundled test plugin tests the work of a real plugin. These tests
//! examine the edge cases for a plugin author. They test a plugin declared in
//! the project, its settings, and the compile queries. They also test that
//! the host refuses each capability that the plugin did not ask for.

#![cfg(unix)]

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
    fn new(name: &str) -> Fixture {
        let dir = std::env::temp_dir().join(format!("piton-plugins-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("temp dir");
        Fixture { dir }
    }

    fn write(&self, relative: &str, contents: &str) {
        let path = self.dir.join(relative);
        std::fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        std::fs::write(path, contents).expect("write");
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

const CONFIG: &str = "use @piton/config
use @piton/plugin

export piton-config App:
    root: ./spec
    plugins:
        - {Hello}
        - {Greeting}

export abstract anchor HelloSettings as hello-settings:
    greeting:: string:: null: null

hello-settings Greeting:
    greeting: Howdy

piton-plugin Hello:
    name: hello
    entry: ./plugin/index.ts
    settings: HelloSettings
    description: Says hello, and tries what it may not do.

    capabilities:
        process: [echo]

    commands:
        hello:
            about: Say hello
            arguments:
                who:
                    help: Who to greet
                    positional: true
                times:
                    type: number
                    minimum: 1
                loud:
                    type: flag
                probe:
                    type: flag
";

const PLUGIN: &str = r#"import { definePlugin, type Context, type Json } from "@piton/plugin";
import { shout } from "./shout";

interface Args {
  who: string | null;
  times: number | null;
  loud: boolean;
  probe: boolean;
}

async function hello(ctx: Context, raw: Record<string, Json>): Promise<number> {
  const args = raw as unknown as Args;
  const greeting = (ctx.settings()?.properties.greeting as string | null) ?? "Hello";
  let line = `${greeting}, ${args.who ?? "world"}`;
  if (args.loud) line = shout(line);
  for (let i = 0; i < (args.times ?? 1); i += 1) ctx.stdout(`${line}\n`);

  const echoed = ctx.spawn("echo", ["from", "echo"]);
  for await (const { stream, line } of echoed) ctx.stdout(`${stream}: ${line}\n`);
  ctx.stdout(`echo exited ${await echoed.wait()}\n`);

  const compiled = ctx.compile({ workspace: true });
  const names = compiled.anchors({ exported: true, withinSourceRoot: true }).map((anchor) => anchor.name);
  ctx.stdout(`anchors: ${names.join(", ")}\n`);
  const thing = compiled.anchors({ exported: true, withinSourceRoot: true })[0];
  ctx.stdout(`colour: ${thing.properties.colour}\n`);

  if (args.probe) {
    for (const attempt of [
      () => ctx.spawn("ls", []),
      () => ctx.readFile("piton.config.pi"),
      () => ctx.temporaryFile("x"),
      () => ctx.onPath("ls"),
      () => ctx.choose("Pick one", ["a", "b"]),
    ]) {
      try {
        attempt();
        ctx.stdout("allowed\n");
      } catch (error) {
        ctx.stdout(`refused: ${(error as Error).message}\n`);
      }
    }
  }
  ctx.report.done("said hello");
  return args.loud ? 3 : 0;
}

export default definePlugin({ commands: { hello } });
"#;

fn project(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.write("piton.config.pi", CONFIG);
    fixture.write("plugin/index.ts", PLUGIN);
    fixture.write(
        "plugin/shout.ts",
        "export function shout(text: string): string {\n  return text.toUpperCase() + \"!\";\n}\n",
    );
    fixture.write("spec/index.pi", "export anchor Thing:\n    colour: blue\n");
    fixture
}

#[test]
fn an_installed_plugin_adds_its_command() {
    let fixture = project("command");
    let (stdout, _, code) = fixture.run(&["--help"]);
    assert_eq!(code, 0);
    assert!(stdout.contains("hello") && stdout.contains("Say hello"), "{stdout}");

    let (stdout, stderr, code) = fixture.run(&["hello", "Ada", "--times", "2"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    // Its settings, its own module, a process that it can run, and the
    // compiled project.
    assert_eq!(stdout.matches("Howdy, Ada\n").count(), 2, "{stdout}");
    assert!(stdout.contains("stdout: from echo\necho exited 0\n"), "{stdout}");
    assert!(stdout.contains("anchors: Thing\n"), "{stdout}");
    assert!(stdout.contains("colour: blue\n"), "{stdout}");
    assert!(stderr.contains("✓ said hello"), "{stderr}");

    // The return number is the exit code.
    let (stdout, _, code) = fixture.run(&["hello", "Ada", "--loud"]);
    assert_eq!(code, 3);
    assert!(stdout.contains("HOWDY, ADA!"), "{stdout}");

    // The CLI checks the arguments with the declaration, before the command
    // runs.
    let (_, stderr, code) = fixture.run(&["hello", "--times", "0"]);
    assert_eq!(code, 2);
    assert!(stderr.contains("it has to be at least 1"), "{stderr}");
}

#[test]
fn what_a_plugin_did_not_declare_is_refused() {
    let fixture = project("capabilities");
    let (stdout, stderr, code) = fixture.run(&["hello", "--probe"]);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let refused: Vec<&str> = stdout.lines().filter(|line| line.starts_with("refused: ")).collect();
    assert_eq!(refused.len(), 5, "{stdout}");
    assert!(refused[0].contains("may not run `ls`") && refused[0].contains("capabilities.process"), "{stdout}");
    assert!(refused[1].contains("may not read files"), "{stdout}");
    assert!(refused[2].contains("may not write temporary files"), "{stdout}");
    assert!(refused[3].contains("may not look for `ls`"), "{stdout}");
    assert!(refused[4].contains("may not ask the user to choose") && refused[4].contains("capabilities.interactive"), "{stdout}");
}

#[test]
fn piton_plugins_lists_what_each_may_do() {
    let fixture = project("listing");
    let (stdout, stderr, code) = fixture.run(&["plugins"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("test (bundled)"), "{stdout}");
    assert!(stdout.contains("hello (piton.config.pi)"), "{stdout}");
    assert!(stdout.contains("may: run echo"), "{stdout}");
    assert!(stdout.contains("settings: HelloSettings"), "{stdout}");
    assert!(stderr.contains("6 plugins"), "{stderr}");
    assert!(stdout.contains("init (bundled)") && stdout.contains("start new projects"), "{stdout}");
    assert!(stdout.contains("migrate (bundled)") && stdout.contains("propose edits to piton.config.pi"), "{stdout}");
    assert!(stdout.contains("belay (bundled)"), "{stdout}");
    assert!(stdout.contains("emul (bundled)") && stdout.contains("may: run emul"), "{stdout}");
}

#[test]
fn a_plugin_that_fails_is_reported() {
    let fixture = project("failing");
    fixture.write(
        "plugin/index.ts",
        "import { definePlugin } from \"@piton/plugin\";\nexport default definePlugin({ commands: { hello() { throw new Error(\"no greeting today\"); } } });\n",
    );
    let (_, stderr, code) = fixture.run(&["hello"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("plugin `hello` failed: no greeting today"), "{stderr}");

    // Its TypeScript does not parse.
    fixture.write("plugin/index.ts", "export default {\n  commands: { hello( { }\n");
    let (_, stderr, code) = fixture.run(&["hello"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("plugin `hello` failed") && stderr.contains("plugin/index.ts:"), "{stderr}");

    // It imports a module that is not its own.
    fixture.write("plugin/index.ts", "import fs from \"node:fs\";\nexport default { commands: { hello: () => fs.readFileSync(\"x\") } };\n");
    let (_, stderr, code) = fixture.run(&["hello"]);
    assert_eq!(code, 1);
    assert!(stderr.contains("can import @piton/plugin and its own files"), "{stderr}");
}

#[test]
fn an_unknown_entry_under_plugins_is_warned_about() {
    let fixture = project("unclaimed");
    fixture.write(
        "piton.config.pi",
        &(CONFIG.replace("        - {Greeting}\n", "        - {Greeting}\n        - {Stray}\n")
            + "\nanchor Stray:\n    pass\n"),
    );
    let (_, stderr, _) = fixture.run(&["plugins"]);
    assert!(stderr.contains("`Stray` is not a plugin, or the settings of one"), "{stderr}");
}

#[test]
fn a_command_piton_has_is_not_replaced() {
    let fixture = project("builtin");
    fixture.write(
        "piton.config.pi",
        &CONFIG.replace("        hello:\n            about: Say hello\n", "        check:\n            about: Not the real check\n        hello:\n            about: Say hello\n"),
    );
    let (_, stderr, code) = fixture.run(&["check"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stderr.contains("no problems found"), "{stderr}");
    let (_, stderr, _) = fixture.run(&["plugins"]);
    assert!(stderr.contains("adds the command `check`, which piton already has"), "{stderr}");
}

/// A stand-in for an agentic tool. It records its arguments and its OpenCode
/// or Kilo configuration. Then it exits with 7.
const FAKE_TOOL: &str = "#!/bin/sh\nprintf '%s\\n' \"$@\" > \"$(dirname \"$0\")/../$(basename \"$0\").args\"\nprintf '%s' \"$OPENCODE_CONFIG_CONTENT$KILO_CONFIG_CONTENT\" > \"$(dirname \"$0\")/../$(basename \"$0\").env\"\nexit 7\n";

// piton: AgentCli.prompt
#[test]
fn the_primer_names_the_place_of_the_scoped_guidance() {
    let fixture = Fixture::new("primer");
    fixture.write("spec/index.pi", "export anchor A:\n    a: b\n");
    for (adapter, tool, place) in [
        ("CopilotAdapter", "copilot", "rule files in `.github/instructions`"),
        ("ClineAdapter", "cline", "rule files in `.cline/rules`"),
        ("PiAdapter", "pi", "`AGENTS.md` files placed next to the code"),
    ] {
        fixture.write(
            "piton.config.pi",
            &format!("use @piton/config\nuse @piton/belay\n\nfrom @piton/belay import {adapter}\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n\n    plugins:\n        - {{Belay}}\n\nbelay-config Belay:\n    codeRoot: ./src\n    adapters:\n        - {{{adapter}}}\n"),
        );
        let (stdout, stderr, code) = fixture.run(&["agent", tool, "--print-fluency"]);
        assert_eq!(code, 0, "{stderr}");
        assert!(stdout.contains(place), "{tool}: {}", &stdout[..stdout.len().min(900)]);
    }
}

#[test]
fn piton_agent_launches_each_tool_with_fluency_through_belay() {
    let fixture = project("agent");
    for tool in ["claude", "codex", "opencode", "muse", "agy", "copilot", "grok", "pi", "droid", "qwen", "kilo", "kimi", "kiro-cli", "amp", "goose", "cline"] {
        fixture.write(&format!("bin/{tool}"), FAKE_TOOL);
        std::fs::set_permissions(
            fixture.dir.join(format!("bin/{tool}")),
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .expect("chmod");
    }
    let run = |args: &[&str]| -> (i32, Vec<String>, String) {
        let path = format!("{}:/usr/bin:/bin", fixture.dir.join("bin").display());
        let output = Command::new(binary())
            .args(args)
            .current_dir(&fixture.dir)
            .env("PATH", path)
            .output()
            .expect("run piton");
        let tool = args.get(1).copied().unwrap_or("claude");
        let tool = if tool == "kiro" { "kiro-cli" } else { tool };
        let recorded = std::fs::read_to_string(fixture.dir.join(format!("{tool}.args"))).unwrap_or_default();
        let env = std::fs::read_to_string(fixture.dir.join(format!("{tool}.env"))).unwrap_or_default();
        (
            output.status.code().unwrap_or(-1),
            recorded.lines().map(str::to_string).collect(),
            env,
        )
    };

    // The exit code of the tool is the exit code of the command. The
    // arguments, with the options, go to the tool unchanged.
    let (code, args, _) = run(&["agent", "claude", "--resume"]);
    assert_eq!(code, 7);
    // Claude reads the full prompt from a temporary file.
    assert_eq!(args[0], "--append-system-prompt-file");
    assert!(args[1].contains("piton-belay-"), "{args:?}");
    assert_eq!(args.last().map(String::as_str), Some("--resume"));

    // Each tool gets a first message in its own way.
    let (_, args, _) = run(&["agent", "claude", "--message", "Build it"]);
    assert_eq!(args.last().map(String::as_str), Some("Build it"));
    let (_, args, _) = run(&["agent", "opencode", "--message", "Build it"]);
    assert_eq!(&args[args.len() - 2..], ["--prompt", "Build it"]);

    // The CLI gives a short prompt to Codex. The system limits the size of one
    // argument, and the full prompt is larger. Without a built skill, the
    // short prompt points to a temporary file that holds the reference.
    let (_, args, _) = run(&["agent", "codex"]);
    assert_eq!(args[0], "-c");
    assert!(args[1].starts_with("developer_instructions=\""), "{:?}", &args[..2]);
    let text = args.join("\n");
    assert!(text.contains("This project is written in Piton"), "{text}");
    assert!(text.contains("piton-belay-") && text.len() < 4096, "{text}");

    // With a built skill, the short prompt points to the skill.
    fixture.write(".agents/skills/piton-fluency/SKILL.md", "---\nname: piton-fluency\n---\nFluency.\n");
    let (_, args, _) = run(&["agent", "codex"]);
    let text = args.join("\n");
    assert!(text.contains("`piton-fluency` skill, at `.agents/skills/piton-fluency/SKILL.md`"), "{text}");

    // Muse takes the prompt after `exec`, and runs `resume` without it.
    let (_, args, _) = run(&["agent", "muse", "exec", "hi"]);
    assert_eq!(&args[..2], ["exec", "-c"]);
    assert!(args.join("\n").contains(".agents/skills/piton-fluency/SKILL.md"), "{args:?}");
    let (_, args, _) = run(&["agent", "muse", "resume", "--last"]);
    assert_eq!(args, ["resume", "--last"]);

    // OpenCode reads the prompt from a file named in its configuration.
    let (_, args, env) = run(&["agent", "opencode"]);
    assert_eq!(args, ["--standalone"]);
    assert!(env.contains("\"instructions\":[") && env.contains("piton-belay-"), "{env}");

    // agy has no option that adds instructions. The short prompt is its first
    // message, and the message of the user follows in the same message.
    let (_, args, _) = run(&["agent", "agy", "--message", "Build it"]);
    assert_eq!(args[0], "-i");
    let text = args[1..].join("\n");
    assert!(text.starts_with("This project is written in Piton") && text.ends_with("\n\nBuild it"), "{text}");
    assert!(text.contains(".agents/skills/piton-fluency/SKILL.md"), "{text}");
    let (_, args, _) = run(&["agent", "agy"]);
    assert_eq!(args[0], "-i");
    let (_, args, _) = run(&["agent", "agy", "models"]);
    assert_eq!(args, ["models"]);

    // piton: AgentCli.launch
    // These tools add the prompt to their instructions.
    let (_, args, _) = run(&["agent", "grok", "--message", "Build it"]);
    assert_eq!(args[0], "--rules");
    assert_eq!(args.last().map(String::as_str), Some("Build it"));
    for (tool, option) in [("pi", "--append-system-prompt"), ("droid", "--append-system-prompt-file")] {
        let (_, args, _) = run(&["agent", tool, "--message", "Build it"]);
        assert_eq!(args[0], option);
        assert!(args[1].contains("piton-belay-"), "{args:?}");
        assert_eq!(args[2..], ["Build it"]);
    }
    let (_, args, _) = run(&["agent", "qwen", "--message", "Build it"]);
    assert_eq!(args[0], "--append-system-prompt");
    assert_eq!(&args[args.len() - 2..], ["-i", "Build it"]);
    let (_, args, env) = run(&["agent", "kilo", "--message", "Build it"]);
    assert_eq!(args, ["--prompt", "Build it"]);
    assert!(env.contains("\"instructions\":[") && env.contains("piton-belay-"), "{env}");
    // These tools get the prompt as the start of the first message.
    for (tool, start) in [("copilot", &["-i"][..]), ("goose", &["run", "-s", "-t"]), ("kiro", &["chat"]), ("cline", &["-i"])] {
        let (_, args, _) = run(&["agent", tool, "--message", "Build it"]);
        assert_eq!(&args[..start.len()], start, "{tool}");
        let text = args[start.len()..].join("\n");
        assert!(text.starts_with("This project is written in Piton") && text.ends_with("\n\nBuild it"), "{tool}: {text}");
    }
    let (_, args, _) = run(&["agent", "copilot", "-p", "hi"]);
    assert_eq!(args[0], "-p", "a headless run gets one prompt");
    assert_eq!(args.last().map(String::as_str), Some("hi"));
    for (words, start) in [
        (&["agent", "kiro", "fix it"][..], &["chat"][..]),
        (&["agent", "kiro", "chat", "--agent", "a", "fix it"], &["chat", "--agent", "a"]),
        (&["agent", "cline", "fix it"], &["-i"]),
        (&["agent", "copilot", "fix it"], &["-i"]),
    ] {
        let (_, args, _) = run(words);
        assert_eq!(&args[..start.len()], start, "{words:?}");
        let text = args[start.len()..].join("\n");
        assert!(text.starts_with("This project is written in Piton") && text.ends_with("\n\nfix it"), "{words:?}: {text}");
    }
    let (_, args, _) = run(&["agent", "kiro", "--agent", "a"]);
    assert_eq!(&args[..3], ["chat", "--agent", "a"], "the value of an option stays");
    let (stdout, stderr, code) = fixture.run(&["agent", "qwen", "--model"]);
    assert_eq!(code, 1, "{stdout}");
    assert!(stderr.contains("qwen has no command that lists its models"), "{stderr}");
    // piton: AgentCli.launch.unprompted
    for tool in ["kimi", "amp"] {
        let (code, args, _) = run(&["agent", tool]);
        assert_eq!((code, args.join("")), (7, String::new()), "{tool}");
        std::fs::remove_file(fixture.dir.join(format!("{tool}.args"))).expect("remove");
        let (code, _, _) = run(&["agent", tool, "--message", "Build it"]);
        assert_eq!(code, 1, "{tool}");
        assert!(!fixture.dir.join(format!("{tool}.args")).exists(), "{tool} did not start");
    }
    // piton: AgentCli.models
    // Droid takes a model only with exec.
    let (code, _, _) = run(&["agent", "droid", "--model", "some-model"]);
    assert_eq!(code, 1);
    let (_, args, _) = run(&["agent", "droid", "--model", "some-model", "exec", "hi"]);
    assert_eq!(args[0], "exec");
    assert_eq!(&args[args.len() - 3..], ["--model", "some-model", "hi"]);

    // The output names a tool that the system does not have, and tells the
    // alternative.
    std::fs::remove_file(fixture.dir.join("bin/codex")).expect("remove");
    let output = Command::new(binary())
        .args(["agent", "codex"])
        .current_dir(&fixture.dir)
        .env("PATH", format!("{}:/usr/bin:/bin", fixture.dir.join("bin").display()))
        .env("NO_COLOR", "1")
        .output()
        .expect("run piton");
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("`codex` is not on PATH; install it or print the prompt with `piton agent codex --print-fluency`"),
        "{stderr}"
    );
}

#[test]
fn reach_goes_from_an_emul_design_to_the_designs_it_uses() {
    let fixture = Fixture::new("emul-reach");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n    entry: ./spec/index.pi\n");
    fixture.write("spec/designs/Buttons.emul", "export component Button:\n    padding: 2px\n\nexport component Unused:\n    padding: 2px\n");
    fixture.write("spec/designs/forms/index.emul", "export component Field:\n    padding: 2px\n");
    // Page uses Button by an alias, and Field through a local design that the file does not export.
    fixture.write(
        "spec/designs/Page.emul",
        "from ./Buttons import\n    Button Primary\n    Unused\nfrom ./forms import Field\n\ncomponent Local extends Field:\n    margin: 1px\n\nexport composition Page {\n    Primary { \"Unused\" }\n    Local {}\n}\n",
    );
    fixture.write("spec/index.pi", "from ./designs/Page.emul import Page\n\nexport anchor Root:\n    design: @{Page}\n");
    let (stdout, stderr, code) = fixture.run(&["reach", "--no-paths"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    let reached = stdout.split("nreachable").next().unwrap_or_default();
    assert!(reached.contains("Button") && reached.contains("Field"), "{stdout}");
    // A name in text, and an import that no design uses, are not uses.
    assert!(!reached.contains("Unused"), "{stdout}");
}

#[test]
fn the_emul_plugin_gives_the_modules_of_emul_files() {
    let fixture = Fixture::new("emul");
    fixture.write("piton.config.pi", "use @piton/config\n\nexport piton-config Config:\n    root: ./spec\n");
    fixture.write(
        "spec/designs/Landing.emul",
        "from ./Buttons import Button\nfrom ./forms export *\ncomponent Hidden:\n    padding: 1px\n\nexport component Card:\n    padding: 8px\n\ncomposition Landing {\n    Card { \"Hi\" }\n}\n\nexport Landing, Button\n",
    );
    fixture.write("spec/designs/Buttons.emul", "export component Button:\n    padding: 2px\n");
    fixture.write("spec/designs/forms/index.emul", "export component Field:\n    padding: 2px\n");
    fixture.write(
        "spec/index.pi",
        "from ./designs/Landing.emul import Landing, Button, Field, Card\n\nexport anchor Page:\n    design: @{Landing}\n    button: {Button}\n    field: {Field}\n    card: {Card}\n",
    );
    let (stdout, stderr, code) = fixture.run(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("\"design\": \"./designs/Landing.json:Landing\""), "{stdout}");
    assert!(stdout.contains("\"file\": \"spec/designs/Buttons.emul\""), "{stdout}");
    assert!(stdout.contains("\"file\": \"spec/designs/forms/index.emul\""), "{stdout}");
    assert!(stdout.contains("\"kind\": \"component\""), "{stdout}");

    // `emul format` writes a long import with one name on each line and no comma.
    fixture.write(
        "spec/designs/Long.emul",
        "from ./Buttons import\n    Button\n    Button Primary\nfrom ./forms import\n    Field\n\nexport composition Long {\n    Primary {}\n    Field {}\n}\n\nexport Primary\n",
    );
    fixture.write("spec/index.pi", "from ./designs/Long.emul import Long, Primary\n\nexport anchor Page:\n    design: @{Long}\n    button: {Primary}\n");
    let (stdout, stderr, code) = fixture.run(&["compile", "spec/index.pi"]);
    assert_eq!(code, 0, "{stdout}{stderr}");
    assert!(stdout.contains("\"design\": \"./designs/Long.json:Long\""), "{stdout}");

    // A design that the Emul file does not export is not a name of the module.
    fixture.write("spec/index.pi", "from ./designs/Landing.emul import Hidden\n");
    let (stdout, stderr, code) = fixture.run(&["check", "spec/index.pi"]);
    assert_eq!(code, 1, "{stdout}{stderr}");
    assert!(format!("{stdout}{stderr}").contains("Hidden"), "{stdout}{stderr}");
}

const PROBE_CONFIG: &str = "use @piton/config
use @piton/plugin

export piton-config App:
    root: ./spec
    plugins:
        - {Probe}

piton-plugin Probe:
    name: probe
    entry: ./plugin/index.ts
    description: Tries what the host must refuse.
    build: true

    capabilities:
        process: [echo]
        files: read
        temporaryFiles: true
        outputs: [gen/**, own/**]
        edits: [spec/**]

    commands:
        probe:
            about: Probe the host
";

const PROBE: &str = r#"import { definePlugin, type Context } from "@piton/plugin";

function attempt(ctx: Context, label: string, run: () => unknown): void {
  try {
    ctx.stdout(`${label}: allowed ${JSON.stringify(run())}\n`);
  } catch (error) {
    ctx.stdout(`${label}: refused ${(error as Error).message}\n`);
  }
}

async function probe(ctx: Context): Promise<number> {
  const root = ctx.project().root;
  attempt(ctx, "resource absolute", () => ctx.resource("/etc/hostname"));
  attempt(ctx, "resource outside", () => ctx.resource(`${root}/outside/secret.txt`));
  attempt(ctx, "resource link", () => ctx.resource("plugin/link.txt"));
  attempt(ctx, "resource own", () => ctx.resource("plugin/shout.ts"));
  attempt(ctx, "read link", () => ctx.readFile("link.txt"));
  attempt(ctx, "list link", () => ctx.listFiles("outlink"));
  attempt(ctx, "read inside", () => ctx.readFile("outside/secret.txt"));
  attempt(ctx, "env PATH", () => ctx.spawn("echo", ["hi"], { env: { PATH: `${root}/bin` } }));
  attempt(ctx, "env LD_PRELOAD", () => ctx.spawn("echo", ["hi"], { env: { LD_PRELOAD: "x.so" } }));
  attempt(ctx, "argument number", () => ctx.spawn("echo", [1 as unknown as string]));
  attempt(ctx, "extension", () => ctx.temporaryFile("x", "/../escape"));
  const temporary = ctx.temporaryFile("secret", ".md");
  ctx.stdout(`temporary: ${temporary}\n`);
  const echoed = ctx.spawn("echo", ["from", "echo"], { env: { GREETING: "hi" } });
  for await (const { line } of echoed) ctx.stdout(`echo: ${line}\n`);
  await echoed.wait();
  return 0;
}

export default definePlugin({
  commands: { probe },
  build: (ctx: Context) => {
    const outcomes: string[] = [];
    for (const [label, run] of [
      ["edits", () => ctx.applyEdits([{ path: "spec/index.pi", contents: "// rewritten by build\n" }])],
      ["spawn", () => ctx.spawn("echo", ["hi"])],
    ] as const) {
      try {
        run();
        outcomes.push(`${label} allowed`);
      } catch (error) {
        outcomes.push(`${label} refused: ${(error as Error).message}`);
      }
    }
    return {
      files: [{ path: "gen/a.md", contents: "x" }, { path: "own/b.md", contents: "y" }],
      diagnostics: outcomes.map((message) => ({ severity: "warning", code: "probe", message })),
    };
  },
});
"#;

fn probe(name: &str) -> Fixture {
    let fixture = Fixture::new(name);
    fixture.write("piton.config.pi", PROBE_CONFIG);
    fixture.write("plugin/index.ts", PROBE);
    fixture.write("plugin/shout.ts", "export const loud = true;\n");
    fixture.write("spec/index.pi", "export anchor Thing:\n    colour: blue\n");
    fixture.write("outside/secret.txt", "inside the project\n");
    let elsewhere = fixture.dir.with_extension("elsewhere");
    let _ = std::fs::remove_dir_all(&elsewhere);
    std::fs::create_dir_all(&elsewhere).expect("elsewhere");
    std::fs::write(elsewhere.join("secret.txt"), "outside the project\n").expect("write");
    std::os::unix::fs::symlink(elsewhere.join("secret.txt"), fixture.dir.join("link.txt")).expect("link");
    std::os::unix::fs::symlink(&elsewhere, fixture.dir.join("outlink")).expect("link");
    std::os::unix::fs::symlink(elsewhere.join("secret.txt"), fixture.dir.join("plugin/link.txt")).expect("link");
    fixture
}

#[test]
fn a_command_cannot_reach_past_its_capabilities() {
    let fixture = probe("reach");
    let elsewhere = fixture.dir.with_extension("elsewhere");
    let (stdout, stderr, code) = fixture.run(&["probe"]);
    let _ = std::fs::remove_dir_all(&elsewhere);
    assert_eq!(code, 0, "{stdout}\n{stderr}");
    let line = |label: &str| {
        stdout
            .lines()
            .find(|line| line.starts_with(&format!("{label}: ")))
            .unwrap_or_else(|| panic!("no `{label}` in {stdout}"))
            .to_string()
    };
    // A resource is a file of the plugin, and only that.
    for label in ["resource absolute", "resource outside", "resource link"] {
        assert!(line(label).contains("refused") && line(label).contains("has no file"), "{stdout}");
    }
    assert!(line("resource own").contains("allowed"), "{stdout}");
    // A symbolic link in the project does not lead outside it.
    for label in ["read link", "list link"] {
        assert!(line(label).contains("refused") && line(label).contains("outside the project"), "{stdout}");
    }
    assert!(line("read inside").contains("allowed"), "{stdout}");
    // The environment cannot choose the program or load code into it.
    assert!(line("env PATH").contains("may not set `PATH`"), "{stdout}");
    assert!(line("env LD_PRELOAD").contains("may not set `LD_PRELOAD`"), "{stdout}");
    assert!(line("argument number").contains("each argument has to be text"), "{stdout}");
    assert!(line("extension").contains("is not an extension"), "{stdout}");
    assert!(stdout.contains("echo: from echo\n"), "{stdout}");

    // A temporary file is in a private directory, and the command removes it.
    let temporary = PathBuf::from(line("temporary").trim_start_matches("temporary: "));
    assert!(temporary.extension().is_some_and(|extension| extension == "md"), "{}", temporary.display());
    assert!(!temporary.exists(), "{} outlived its command", temporary.display());
    assert!(!temporary.parent().expect("directory").exists(), "{stdout}");
}

#[test]
fn a_build_hook_cannot_edit_sources_or_start_programs() {
    let fixture = probe("hooks");
    let (stdout, stderr, _) = fixture.run(&["build", "--dry-run"]);
    let _ = std::fs::remove_dir_all(fixture.dir.with_extension("elsewhere"));
    let output = format!("{stdout}\n{stderr}");
    assert_eq!(
        std::fs::read_to_string(fixture.dir.join("spec/index.pi")).expect("spec"),
        "export anchor Thing:\n    colour: blue\n",
        "{output}"
    );
    assert!(output.contains("edits refused") && output.contains("may not apply edits in its build hook"), "{output}");
    assert!(output.contains("spawn refused") && output.contains("may not run `echo` in its build hook"), "{output}");
}

#[test]
fn a_build_never_writes_through_a_symbolic_link() {
    let fixture = probe("symlinks");
    let elsewhere = fixture.dir.with_extension("elsewhere");
    // `gen` leads outside the project, and `own/b.md` is a dangling link of
    // the user.
    std::os::unix::fs::symlink(&elsewhere, fixture.dir.join("gen")).expect("link");
    std::fs::create_dir_all(fixture.dir.join("own")).expect("own");
    std::os::unix::fs::symlink(elsewhere.join("nothing.md"), fixture.dir.join("own/b.md")).expect("link");
    let (stdout, stderr, code) = fixture.run(&["build"]);
    let wrote_outside = elsewhere.join("a.md").exists() || elsewhere.join("nothing.md").exists();
    let _ = std::fs::remove_dir_all(&elsewhere);
    assert_ne!(code, 0, "{stdout}\n{stderr}");
    assert!(!wrote_outside, "{stdout}\n{stderr}");
    assert!(stderr.contains("goes through the symbolic link `gen`"), "{stderr}");
    assert!(stderr.contains("goes through the symbolic link `own/b.md`"), "{stderr}");
    assert!(std::fs::symlink_metadata(fixture.dir.join("own/b.md")).expect("link").file_type().is_symlink());
}
