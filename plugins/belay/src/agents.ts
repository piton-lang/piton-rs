// This module knows the agentic tools that Belay has an adapter for.
//
// Each tool gets a fluency prompt. The prompt is a short primer about the
// project, then the Piton fluency reference. The reference is the
// FLUENCY_PROMPT.md file of the project. If the project has no such file, the
// plugin uses the copy that it ships with.
//
// `piton agent` starts a tool with the prompt. Other plugins, like the test
// plugin, use the tools and the prompt through the exports of this plugin.

import type { Context, Json } from "@piton/plugin";
import { ADAPTERS, adapterFor, type Adapter } from "./adapters";
import { FLUENCY_SKILL, builtSkill, reference } from "./fluency";

/** An agentic tool that Belay can start. */
export interface Tool {
  /** The name on the command line. */
  name: string;
  /** The program that runs. */
  program: string;
  /** The Belay target whose files the tool reads. */
  target: string;
  /** Subcommands that refuse the options that carry the prompt. They run as
   * given, without the prompt. */
  plainSubcommands: string[];
  /** The one subcommand that takes the prompt options after its name. */
  promptedSubcommand: string | null;
  /** How the tool lists its models: a command whose output names them, or a
   * fixed list when the tool has no such command. */
  models: { command: string[]; parse: (output: string) => string[] } | { fixed: string[] };
  /** True if the tool reads the full prompt from a file. */
  promptFile?: boolean;
  /** The options that hold the first message, when the tool gets the prompt in
   * that message. The first one starts a session. */
  messageOptions?: string[];
  /** The subcommand that starts a session, when the program alone does not. */
  startSubcommand?: string;
  /** The one subcommand that takes a model, when a session takes none. */
  modelSubcommand?: string;
  /** True if an interactive session takes neither the prompt nor a message. */
  unprompted?: boolean;
}

/** The slugs of the Codex model catalog that Codex shows in its own list. */
function codexModels(output: string): string[] {
  try {
    const catalog = JSON.parse(output);
    return (Array.isArray(catalog?.models) ? catalog.models : [])
      .filter((model: any) => model?.visibility === "list" && typeof model?.slug === "string")
      .map((model: any) => model.slug as string);
  } catch {
    return [];
  }
}

/** The first column of each line that has a tab, like `id\tName`. */
function modelColumns(output: string): string[] {
  return output
    .split("\n")
    .filter((line) => line.includes("\t"))
    .map((line) => line.split("\t")[0].trim())
    .filter((id) => id !== "");
}

/** One model on each line, like `provider/model`. */
function modelLines(output: string): string[] {
  return output
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => /^[^\s]+\/[^\s]+$/.test(line));
}

/** The ids that the help of Copilot lists below its `model` setting. */
function copilotModels(output: string): string[] {
  const all = output.split("\n");
  const start = all.findIndex((line) => line.trimStart().startsWith("`model`:"));
  const out: string[] = [];
  for (const line of start < 0 ? [] : all.slice(start + 1)) {
    const id = /^\s*- "([^"]+)"\s*$/.exec(line);
    if (id === null) break;
    out.push(id[1]);
  }
  return out;
}

/** The first word of each item of a list with `-` or `*` marks. */
function bulletedModels(output: string): string[] {
  return output.split("\n").flatMap((line) => /^\s+[-*]\s+(\S+)/.exec(line)?.[1] ?? []);
}

/** The first two columns of a table, `provider` and `model`, as
 * `provider/model`. The output has no such header when there are no models. */
function modelTable(output: string): string[] {
  const rows = output.split("\n").map((line) => line.trim().split(/\s+/));
  const header = rows.findIndex(([provider, model]) => provider === "provider" && model === "model");
  return header < 0 ? [] : rows.slice(header + 1).flatMap(([provider, model]) => (model === undefined ? [] : `${provider}/${model}`));
}

// piton: AgentCli.models.sources
export const TOOLS: Tool[] = [
  {
    name: "claude",
    program: "claude",
    target: "claude-code",
    plainSubcommands: [],
    promptedSubcommand: null,
    // Claude has no command that lists models. These are the aliases that its
    // --model takes for the latest model of each family.
    models: { fixed: ["fable", "opus", "sonnet", "haiku"] },
    promptFile: true,
  },
  {
    name: "codex",
    program: "codex",
    target: "codex",
    plainSubcommands: [],
    promptedSubcommand: null,
    models: { command: ["debug", "models"], parse: codexModels },
  },
  {
    name: "opencode",
    program: "opencode",
    target: "opencode",
    plainSubcommands: [
      "upgrade", "update", "uninstall", "acp", "api", "debug", "auth", "mcp", "plugin",
      "models", "stats", "mini", "session", "service",
    ],
    promptedSubcommand: "run",
    models: { command: ["models"], parse: modelLines },
    promptFile: true,
  },
  {
    name: "muse",
    program: "muse",
    target: "muse",
    plainSubcommands: [
      "resume", "config", "export", "trace", "model-profile", "skills", "voice", "plugins",
      "sandbox", "schema", "serve", "session-message", "mcp", "auth", "login", "logout",
      "init",
    ],
    promptedSubcommand: "exec",
    // Muse has no command that lists its catalog. Its help names this one.
    models: { fixed: ["muse-spark-1.3"] },
  },
  {
    name: "agy",
    program: "agy",
    target: "antigravity",
    plainSubcommands: [
      "acp", "agent", "agents", "agentview", "changelog", "conversations", "help", "install", "login",
      "logout", "mic-serve", "mcp", "models", "plugin", "plugins", "remote-control", "server", "update",
      "usage",
    ],
    promptedSubcommand: null,
    models: { command: ["models"], parse: modelColumns },
    messageOptions: ["-i"],
  },
  {
    name: "copilot",
    program: "copilot",
    target: "copilot",
    plainSubcommands: [
      "app", "login", "help", "init", "config", "update", "version", "workflow", "sessions", "memories",
      "plugin", "mcp", "skill", "instruction", "lsp", "sandbox", "completion",
    ],
    promptedSubcommand: null,
    models: { command: ["help", "config"], parse: copilotModels },
    messageOptions: ["-i", "--interactive", "-p", "--prompt"],
  },
  {
    name: "grok",
    program: "grok",
    target: "grok",
    plainSubcommands: [
      "agent", "clone", "completions", "dashboard", "doctor", "du", "export", "help", "inspect", "leader",
      "login", "logout", "mcp", "memory", "models", "plugin", "sessions", "import", "worktree", "wrap",
      "update", "version", "setup",
    ],
    promptedSubcommand: null,
    models: { command: ["models"], parse: bulletedModels },
  },
  {
    name: "pi",
    program: "pi",
    target: "pi",
    plainSubcommands: [
      "install", "remove", "uninstall", "update", "list", "config", "auth", "mcp",
    ],
    promptedSubcommand: null,
    models: { command: ["--list-models"], parse: modelTable },
    promptFile: true,
  },
  {
    name: "droid",
    program: "droid",
    target: "droid",
    plainSubcommands: [
      "resume", "acp", "daemon", "search", "find", "update", "mcp", "plugin", "computer", "doctor",
      "analytics", "help",
    ],
    promptedSubcommand: "exec",
    models: { fixed: [] },
    promptFile: true,
    modelSubcommand: "exec",
  },
  {
    name: "qwen",
    program: "qwen",
    target: "qwen",
    plainSubcommands: [
      "mcp", "extensions", "auth", "hooks", "channel", "review", "serve", "sessions",
    ],
    promptedSubcommand: null,
    models: { fixed: [] },
  },
  {
    name: "kilo",
    program: "kilo",
    target: "kilo",
    plainSubcommands: [
      "completion", "acp", "mcp", "attach", "debug", "auth", "providers", "agent", "upgrade", "uninstall",
      "serve", "models", "stats", "export", "import", "github", "pr", "session", "plugin", "plug", "db",
      "account", "console", "cloud", "roll-call", "profile", "auto", "remote", "daemon", "config",
      "worktree", "help",
    ],
    promptedSubcommand: "run",
    models: { command: ["models"], parse: modelLines },
    promptFile: true,
  },
  {
    name: "kimi",
    program: "kimi",
    target: "kimi",
    plainSubcommands: [
      "export", "fork", "provider", "session", "acp", "web", "rc", "remote", "login", "doctor", "vis",
      "install-desktop", "app", "migrate", "import-sessions", "upgrade", "update",
    ],
    promptedSubcommand: null,
    models: { fixed: [] },
    unprompted: true,
  },
  {
    name: "kiro",
    program: "kiro-cli",
    target: "kiro",
    plainSubcommands: [
      "crew", "agent", "acp", "update", "integrations", "login", "logout", "whoami", "settings",
      "diagnostic", "issue", "version", "mcp",
    ],
    promptedSubcommand: "chat",
    models: { fixed: [] },
    startSubcommand: "chat",
  },
  {
    name: "amp",
    program: "amp",
    target: "amp",
    plainSubcommands: [],
    promptedSubcommand: null,
    models: { fixed: [] },
    unprompted: true,
  },
  {
    name: "goose",
    program: "goose",
    target: "goose",
    plainSubcommands: [
      "configure", "info", "mcp", "acp", "session", "project", "projects", "recipe", "schedule", "update",
      "bench", "web", "completion", "doctor", "help",
    ],
    promptedSubcommand: "run",
    models: { fixed: [] },
    messageOptions: ["-t", "--text"],
    startSubcommand: "run",
  },
  {
    name: "cline",
    program: "cline",
    target: "cline",
    plainSubcommands: [
      "auth", "config", "plugin", "skill", "connect", "mcp", "doctor", "history", "h", "local", "hook",
      "schedule", "hub", "update", "version", "kanban",
    ],
    promptedSubcommand: null,
    models: { fixed: [] },
  },
];

/** The tool with this name, or null. */
export function tool(name: string): Tool | null {
  return TOOLS.find((candidate) => candidate.name === name) ?? null;
}

/** The models that a tool offers. A tool that lists its models is asked; when
 * it cannot answer, the list is empty. */
export async function models(ctx: Context, chosen: Tool): Promise<string[]> {
  if ("fixed" in chosen.models) return chosen.models.fixed;
  if (!ctx.onPath(chosen.program)) return [];
  let output = "";
  try {
    const process = ctx.spawn(chosen.program, chosen.models.command);
    for await (const { stream, line } of process) if (stream === "stdout") output += `${line}\n`;
    if ((await process.wait()) !== 0) return [];
  } catch {
    return [];
  }
  return chosen.models.parse(output);
}

/** The item of the model menu that keeps the tool's own default. */
export const DEFAULT_MODEL = "Default model";

/** Picks a model when none was given. On a terminal the models are a menu,
 * with the tool's default first. Elsewhere they are listed in a note, and the
 * tool uses its default. Gives null for the default, or undefined when the
 * user cancelled the menu. */
// piton: AgentCli.models.listing
export async function pickModel(ctx: Context, chosen: Tool): Promise<string | null | undefined> {
  const offered = await models(ctx, chosen);
  if (ctx.terminal.stdin && ctx.terminal.stdout && offered.length > 0) {
    const picked = ctx.choose(`Which model should ${chosen.name} use?`, [DEFAULT_MODEL, ...offered]);
    if (picked === null) return undefined;
    return picked === 0 ? null : offered[picked - 1];
  }
  noteModels(ctx, chosen, offered);
  return null;
}

/** Tells the user that the tool uses its default model, and lists the models. */
export function noteModels(ctx: Context, chosen: Tool, offered: string[]): void {
  ctx.report.note(
    offered.length > 0
      ? `${chosen.name} uses its default model; its models are ${offered.join(", ")}; choose one with --model`
      : `${chosen.name} uses its default model; it listed no models; choose one with --model`,
  );
}

/** The models of `offered` that contain `search`, ignoring case. */
// piton: AgentCli.models.search
export function searchModels(offered: string[], search: string): string[] {
  const needle = search.toLowerCase();
  return offered.filter((model) => model.toLowerCase().includes(needle));
}

/** Reads a `--model` value. No value gives no model. A value that names one
 * of the tool's models, or any value when the tool lists no models, is the
 * model. Otherwise the value is a search: the models that contain it are
 * printed, one on each line, or every model when none contain it, and
 * nothing starts. An empty value prints every model. A tool that lists no
 * models when a list was asked for is an error. */
// piton: AgentCli.models.listOnly
export async function modelFlag(ctx: Context, chosen: Tool, value: Json | undefined): Promise<{ model: string | null } | { exit: number }> {
  if (typeof value !== "string") return { model: null };
  const search = value.trim();
  const offered = await models(ctx, chosen);
  if (search.length > 0 && (offered.length === 0 || offered.includes(search))) return { model: search };
  if (offered.length === 0) {
    const listing = "command" in chosen.models;
    ctx.report.error(listing ? `${chosen.name} listed no models` : `${chosen.name} has no command that lists its models`, {
      help: listing
        ? `check that \`${chosen.program}\` is on PATH and can list its models`
        : "give the name of a model that you know, as in `--model <model>`",
    });
    return { exit: 1 };
  }
  const found = search.length > 0 ? searchModels(offered, search) : offered;
  const shown = found.length > 0 ? found : offered;
  for (const model of shown) ctx.stdout(`${model}\n`);
  const count = (n: number) => `${n} ${n === 1 ? "model" : "models"}`;
  if (search.length === 0) ctx.report.done(`${chosen.name} offers ${count(offered.length)}`);
  else if (found.length > 0) ctx.report.done(`${count(found.length)} of ${chosen.name} ${found.length === 1 ? "matches" : "match"} \`${search}\`; choose one with --model`);
  else ctx.report.done(`no model of ${chosen.name} matches \`${search}\`, so all ${count(offered.length)} are listed`);
  return { exit: 0 };
}

/** What the agent is told about the project before it starts. */
function primer(sourceRoot: string, referenceRoot: string, scoped: string): string {
  return (
    "This project is written in Piton, a declarative language for agent guidance.\n" +
    "\n" +
    `- Source of truth: the \`.pi\` files under \`${sourceRoot}\`. Compiled Markdown is derived output.\n` +
    "- Make lasting changes in the Piton source, then run `piton build`; never hand-edit " +
    "generated artifacts.\n" +
    `- Compiled reference documents live under \`${referenceRoot}\`. Links between them are ` +
    "lazy: follow one when the work touches what it describes.\n" +
    `- Scoped guidance is written to ${scoped}.\n` +
    "- `piton check` validates the specbase; `piton reach` shows what the entrypoints can see; " +
    "`piton slice file.pi#Anchor.property` prints just the spec one thing depends on."
  );
}

/** The adapters that the project configures, in their order, by target id. */
function configured(ctx: Context): Adapter[] {
  const settings = ctx.settings();
  if (settings === null) return [];
  const listed = settings.properties.adapters;
  const out: Adapter[] = [];
  for (const item of Array.isArray(listed) ? listed : []) {
    const name = item !== null && typeof item === "object" && !Array.isArray(item) ? item.$anchor : null;
    if (typeof name !== "string") continue;
    const id: Json | undefined = settings.anchors[name]?.targetId;
    const adapter = typeof id === "string" ? adapterFor(id.trim()) : null;
    if (adapter !== null) out.push(adapter);
  }
  return out;
}

/** Where a tool finds the compiled guidance of the project: the reference
 * root, and the scoped instruction file or the directory of its rules.
 *
 * When the project builds for the tool, the instruction file is the file of
 * the tool. The reference root is the root of the tool when a build wrote it.
 * In a shared project only the first adapter writes a reference tree, and
 * all tools link into that tree. */
// piton: AgentCli.prompt
export function layout(ctx: Context, chosen: Tool): { referenceRoot: string; instructionFile: string; ruleRoot: string | null } {
  const own = adapterFor(chosen.target) ?? ADAPTERS[0];
  const adapters = configured(ctx);
  const first = adapters[0] ?? null;
  const enabled = adapters.some((adapter) => adapter.targetId === chosen.target);
  const { instructionFile, ruleRoot } = first !== null && !enabled ? first : own;
  let referenceRoot: string;
  if (first === null) {
    referenceRoot = own.referenceRoot;
  } else if (enabled && ctx.stat(own.referenceRoot)?.kind === "directory") {
    referenceRoot = own.referenceRoot;
  } else {
    referenceRoot = first.referenceRoot;
  }
  return { referenceRoot, instructionFile, ruleRoot };
}

/** The primer of the project for a tool. */
function projectPrimer(ctx: Context, chosen: Tool): string {
  const { referenceRoot, instructionFile, ruleRoot } = layout(ctx, chosen);
  const scoped =
    ruleRoot === null
      ? `\`${instructionFile}\` files placed next to the code they describe`
      : `rule files in \`${ruleRoot}\`, each named for the code that it describes`;
  return primer(ctx.project().sourceRoot, referenceRoot, scoped);
}

/** The full fluency prompt for a tool: the primer, then the reference. */
// piton: AgentCli.prompt
export function fluency(ctx: Context, chosen: Tool): string {
  return `${projectPrimer(ctx, chosen)}\n\n${reference(ctx).trimEnd()}`;
}

/** The short prompt for a tool that cannot take the full prompt as an
 * argument: the primer, then a pointer to the reference.
 *
 * The pointer names the `piton-fluency` skill that the build wrote. When no
 * build wrote the skill, the pointer names a temporary file that holds the
 * reference. */
// piton: AgentCli.shortPrompt
export function pointer(ctx: Context, chosen: Tool): string {
  const skill = builtSkill(ctx, adapterFor(chosen.target));
  const path = skill ?? ctx.temporaryFile(reference(ctx), ".md");
  const what = skill === null ? "the file" : `the \`${FLUENCY_SKILL}\` skill, at`;
  return (
    `${projectPrimer(ctx, chosen)}\n\n` +
    `Before any work, read the Piton fluency reference in full: ${what} \`${path}\`. ` +
    "It tells how Piton, Belay and the piton CLI work."
  );
}

/** The text that a tool gets as its prompt, and the file that holds it when
 * the tool reads its prompt from a file.
 *
 * The other tools take the prompt as an argument, and the operating system
 * limits the size of one argument. Thus they get the short prompt. */
// piton: AgentCli.shortPrompt
export function prompt(ctx: Context, chosen: Tool): { text: string; file: string | null } {
  if (chosen.promptFile !== true) return { text: pointer(ctx, chosen), file: null };
  const text = fluency(ctx, chosen);
  return { text, file: ctx.temporaryFile(text, ".md") };
}

/** True when `args` start a subcommand that takes no prompt. */
function runsPlain(chosen: Tool, args: string[]): boolean {
  return args[0] !== undefined && chosen.plainSubcommands.includes(args[0]);
}

/** True when these arguments can take a model. */
function takesModel(chosen: Tool, args: string[]): boolean {
  return chosen.modelSubcommand === undefined || chosen.modelSubcommand === args[0];
}

/** Splits a plain last argument, which is a message of the user, from the
 * others. After an option it can be the value of the option, so it stays. */
// piton: AgentCli.launch.firstMessage
function splitMessage(chosen: Tool, args: string[]): { args: string[]; said: string[] } {
  const plain = (at: number) => at >= 0 && !args[at].startsWith("-");
  const last = args.length - 1;
  const first = args[0] === (chosen.promptedSubcommand ?? "") ? 1 : 0;
  if (last < first || !plain(last) || (last > first && !plain(last - 1))) return { args, said: [] };
  return { args: args.slice(0, last), said: [args[last]] };
}

/** The arguments and environment that start a tool with the prompt in its
 * instructions, then the given arguments, then the first message of the user.
 *
 * Each tool adds the prompt to its own instructions and does not replace
 * them. A tool that has no option for that gets the prompt as its first
 * message, before the message of the user. An unprompted tool starts as it
 * is. */
// piton: AgentCli.launch
export function launch(
  ctx: Context,
  chosen: Tool,
  prompt: string,
  promptFile: string | null,
  args: string[],
  message: string | null = null,
  model: string | null = null,
): { args: string[]; env: Record<string, string> } {
  const env: Record<string, string> = {};
  const said = message === null ? [] : [message];
  // piton: AgentCli.launch.subcommands
  if (runsPlain(chosen, args)) return { args: [...args, ...said], env };
  let options: string[] = [];
  let last = said;
  switch (chosen.name) {
    case "claude":
    case "droid":
      options = ["--append-system-prompt-file", promptFile ?? ""];
      break;
    case "codex":
      options = ["-c", `developer_instructions=${ctx.encode("tomlString", prompt)}`];
      break;
    case "opencode":
    case "kilo":
      // The server of OpenCode reads the variable, so it runs a private one.
      env[chosen.name === "kilo" ? "KILO_CONFIG_CONTENT" : "OPENCODE_CONFIG_CONTENT"] = JSON.stringify({ instructions: [promptFile] });
      if (chosen.name === "opencode") options = ["--standalone"];
      last = message === null ? [] : ["--prompt", message];
      break;
    case "muse":
      options = ["-c", `run.developer_prompt=${JSON.stringify(prompt)}`];
      break;
    case "grok":
      options = ["--rules", prompt];
      break;
    case "pi":
      options = ["--append-system-prompt", promptFile ?? ""];
      break;
    case "qwen":
      options = ["--append-system-prompt", prompt];
      last = message === null ? [] : ["-i", message];
      break;
    case "kimi":
    case "amp":
      break;
    // piton: AgentCli.launch.firstMessage
    case "agy":
    case "copilot":
    case "goose": {
      const names = chosen.messageOptions ?? [];
      const given = args.findIndex((arg, index) => names.includes(arg) && index + 1 < args.length);
      const own = given < 0 ? splitMessage(chosen, args) : { args, said: [args[given + 1]] };
      args = own.args;
      const first = [prompt, ...own.said, ...said].join("\n\n");
      last = [];
      if (given >= 0) args = args.map((arg, index) => (index === given + 1 ? first : arg));
      else options = [...(chosen.name === "goose" ? ["-s"] : []), names[0], first];
      break;
    }
    case "kiro":
    case "cline": {
      const own = splitMessage(chosen, args);
      args = own.args;
      if (chosen.name === "cline") options = ["-i"];
      last = [[prompt, ...own.said, ...said].join("\n\n")];
      break;
    }
    default:
      throw new Error(`no launcher for \`${chosen.name}\``);
  }
  if (model !== null && takesModel(chosen, args)) options = [...options, ...modelOptions(ctx, chosen, model)];
  const own = args[0] !== undefined && args[0] === chosen.promptedSubcommand;
  const start = own ? [args[0]] : chosen.startSubcommand === undefined ? [] : [chosen.startSubcommand];
  return { args: [...start, ...options, ...(own ? args.slice(1) : args), ...last], env };
}

/** The options that select a model. Codex takes it as a configuration value,
 * which every Codex subcommand reads; the others take --model. */
// piton: AgentCli.models
export function modelOptions(ctx: Context, chosen: Tool, model: string): string[] {
  return chosen.name === "codex" ? ["-c", `model=${ctx.encode("tomlString", model)}`] : ["--model", model];
}

/** Says that a session of the tool takes no model. */
// piton: AgentCli.models
const NO_MODEL = (chosen: Tool) => `${chosen.name} takes a model only with \`${chosen.modelSubcommand}\``;

/** Tells the user how an unprompted tool gets the fluency reference. */
// piton: AgentCli.launch.unprompted
function noteUnprompted(ctx: Context, chosen: Tool): void {
  const skill = builtSkill(ctx, adapterFor(chosen.target));
  ctx.report.note(
    `${chosen.name} takes no instructions when it starts; ` +
      (skill === null
        ? `give it the output of \`piton agent ${chosen.name} --print-fluency\``
        : `ask it to read the \`${FLUENCY_SKILL}\` skill, at \`${skill}\``),
  );
}

/** `piton agent`: starts a tool with Piton fluency. */
// piton: AgentCli
export async function agentCommand(ctx: Context, args: Record<string, Json>): Promise<number> {
  const name = typeof args.agent === "string" ? args.agent : "claude";
  const chosen = tool(name);
  if (chosen === null) {
    ctx.report.error(`unknown agent \`${name}\``);
    return 1;
  }
  // `--model` without a model, or with a value that is not one of the tool's
  // models, lists them, and nothing starts.
  const flag = await modelFlag(ctx, chosen, args.model);
  if ("exit" in flag) return flag.exit;
  // To print the prompt only reads: nothing starts. The full prompt is
  // printed, also for a tool that gets the short prompt.
  if (args["print-fluency"] === true) {
    ctx.stdout(`${fluency(ctx, chosen)}\n`);
    return 0;
  }
  // piton: AgentCli.errors
  if (!ctx.onPath(chosen.program)) {
    ctx.report.error(
      `\`${chosen.program}\` is not on PATH; install it or print the prompt with \`piton agent ${name} --print-fluency\``,
    );
    return 1;
  }
  const passed = Array.isArray(args.args) ? args.args.filter((arg): arg is string => typeof arg === "string") : [];
  const message = typeof args.message === "string" ? args.message : null;
  if (chosen.unprompted === true && message !== null) {
    ctx.report.error(`${name} takes no first message for a session, so nothing started`, {
      help: `start \`piton agent ${name}\` and paste the message`,
    });
    return 1;
  }
  let model = flag.model;
  if (model !== null && !takesModel(chosen, passed)) {
    ctx.report.error(`${NO_MODEL(chosen)}, so nothing started`, {
      help: `start \`piton agent ${name}\` and choose the model in the session`,
    });
    return 1;
  }
  if (model === null && takesModel(chosen, passed)) {
    const picked = await pickModel(ctx, chosen);
    if (picked === undefined) {
      ctx.report.stopped("no model was chosen, so nothing started");
      return 1;
    }
    model = picked;
  }
  const given = chosen.unprompted === true ? { text: "", file: null } : prompt(ctx, chosen);
  if (chosen.unprompted === true && passed.length === 0) noteUnprompted(ctx, chosen);
  const command = launch(ctx, chosen, given.text, given.file, passed, message, model);
  const code = ctx.exec(chosen.program, command.args, { env: command.env });
  return code === null ? 1 : Math.max(0, Math.min(255, code));
}

/** What other plugins use: the tools, and the fluency prompt of each. Each
 * function runs with the capabilities of this plugin. */
// piton: BelayPlugin.exports
export function agentsExport(ctx: Context) {
  return {
    list: () => TOOLS.map(({ name, program, target, unprompted }) => ({ name, program, target, takesMessage: unprompted !== true })),
    fluency: (name: string): string => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      return fluency(ctx, chosen);
    },
    /** The prompt of a tool: the text, and the file that holds it when the
     * tool reads its prompt from a file. The other tools get the short prompt
     * that points to the reference. */
    prompt: (name: string): { text: string; file: string | null } => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      return prompt(ctx, chosen);
    },
    /** The models that a tool offers, as its own list gives them. */
    models: (name: string): Promise<string[]> => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      return models(ctx, chosen);
    },
    /** Reads a `--model` value as `piton agent` does: the model to use, or
     * the exit code after the models were listed. */
    modelFlag: (name: string, value: Json | undefined): Promise<{ model: string | null } | { exit: number }> => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      return modelFlag(ctx, chosen, value);
    },
    /** The options that make a tool use a model. */
    modelOptions: (name: string, model: string): string[] => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      return modelOptions(ctx, chosen, model);
    },
    /** How to start a tool with the terminal and the fluency prompt, with
     * `firstMessage` as the first thing the user says to it, when given. The
     * caller runs the program, with its own capabilities. */
    launch: (name: string, firstMessage: string | null = null, model: string | null = null): { program: string; args: string[]; env: Record<string, string> } => {
      const chosen = tool(name);
      if (chosen === null) throw new Error(`\`${name}\` is not an agent Piton knows`);
      const given = prompt(ctx, chosen);
      if (model !== null && !takesModel(chosen, [])) ctx.report.note(`${NO_MODEL(chosen)}, so it starts with its default model`);
      const command = launch(ctx, chosen, given.text, given.file, [], firstMessage, model);
      return { program: chosen.program, args: command.args, env: command.env };
    },
  };
}
