// This module holds the adapters and the targets that they make.
//
// An adapter maps the four constructs onto the native files of one tool.
// The adapter anchors in the Piton files of Belay state most facts: the
// target id, the paths and the date of the last check. A project can change
// these facts in its own adapter anchor. The tables here hold the facts that
// the anchors do not state: the native options of each target, the
// constructs that need a description, and how each tool discovers files.

import type { Json } from "@piton/plugin";
import type { ConstructKind } from "./constructs";
import { trim } from "./text";

/** How a tool represents a command. */
export type CommandSupport = "translated-skill" | "translated-skill-with-policy" | "native";

/** How a tool represents an agent. */
export type AgentFormat = "markdown-named" | "markdown-filename-identity" | "toml";

/** How a rule names the files that it applies to: the `globs` of Antigravity,
 * the `applyTo` of Copilot or the `paths` of Cline. */
export type RuleFormat = "globs" | "apply-to" | "paths";

/** How the value of a native option is checked before Belay writes it. */
export type OptionRule =
  | { kind: "text" }
  | { kind: "text-or-list" }
  | { kind: "one-of"; allowed: string[] }
  | { kind: "provider-model" }
  | { kind: "permission-map" };

/** One native option that a target accepts for a construct. */
export interface NativeOption {
  name: string;
  rule: OptionRule;
}

/** One output target, as Belay knows it without a compilation. */
export interface Adapter {
  targetId: string;
  exportName: string;
  root: string;
  instructionFile: string;
  referenceRoot: string;
  skillRoot: string;
  agentRoot: string;
  commandRoot: string;
  commandSupport: CommandSupport;
  agentFormat: AgentFormat;
  documentationChecked: string;
  /** Skill directories that the tool discovers and other adapters can write. */
  discoveredSkillRoots: string[];
  /** True if the tool honours the metadata of a command that another adapter
   * translated into a skill. */
  honoursCommandTranslations: boolean;
  /** True if the tool also honours the policy file that Codex reads. */
  honoursCommandPolicy: boolean;
  /** Configuration files whose skill permissions hide a skill from the tool. */
  skillPermissionFiles: string[];
  /** True if the tool offers one copy of a skill that it finds two times. */
  offersOneCopy: boolean;
  /** False if the tool has no agent definition in a project. */
  supportsAgents: boolean;
  /** False if the tool has no form that keeps the activation of a command. */
  supportsCommands: boolean;
  agentOptions: NativeOption[];
  skillOptions: NativeOption[];
  commandOptions: NativeOption[];
  descriptionRequired: ConstructKind[];
  /** The length of a discovery description that the tool accepts, in characters. */
  descriptionRange: [number, number];
  /** The byte budget of the instruction chain, if the tool cuts guidance after one. */
  instructionByteLimit: number | null;
  /** A file in the same directory that replaces the instruction file. */
  instructionOverride: string | null;
  /** False if the tool does not load nested instruction files at startup. */
  loadsNestedInstructions: boolean;
  /** The directory of glob rules that hold scoped instructions, if the tool
   * reads no nested instruction file. Then a scoped instruction does not
   * need a nested file. */
  ruleRoot: string | null;
  /** What follows the scope in the name of a rule file. */
  ruleSuffix: string;
  /** The metadata that ties a rule to its scope. */
  ruleFormat: RuleFormat;
  /** The largest rule file that the tool reads, in bytes. */
  ruleByteLimit: number | null;
}

const text: OptionRule = { kind: "text" };
const textOrList: OptionRule = { kind: "text-or-list" };
const providerModel: OptionRule = { kind: "provider-model" };
const oneOf = (...allowed: string[]): OptionRule => ({ kind: "one-of", allowed });

const CLAUDE_TEXT_OPTIONS: NativeOption[] = [
  { name: "allowed-tools", rule: textOrList },
  { name: "model", rule: text },
];

/** Claude Code. A command becomes a skill with an `x-` prefix, and the model
 * does not invoke it. */
// piton: ClaudeCodeAdapter
const CLAUDE_CODE: Adapter = {
  targetId: "claude-code",
  exportName: "ClaudeCodeAdapter",
  root: ".claude",
  instructionFile: "CLAUDE.md",
  referenceRoot: ".claude/reference",
  skillRoot: ".claude/skills",
  agentRoot: ".claude/agents",
  commandRoot: ".claude/skills",
  commandSupport: "translated-skill",
  agentFormat: "markdown-named",
  documentationChecked: "2026-09-21",
  discoveredSkillRoots: [],
  honoursCommandTranslations: false,
  honoursCommandPolicy: false,
  skillPermissionFiles: [],
  offersOneCopy: false,
  supportsAgents: true,
  supportsCommands: true,
  agentOptions: [
    { name: "tools", rule: textOrList },
    { name: "model", rule: text },
  ],
  skillOptions: CLAUDE_TEXT_OPTIONS,
  commandOptions: CLAUDE_TEXT_OPTIONS,
  descriptionRequired: ["agent"],
  descriptionRange: [1, 1024],
  instructionByteLimit: null,
  instructionOverride: null,
  loadsNestedInstructions: true,
  ruleRoot: null,
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: null,
};

/** Codex. A command becomes a skill that only the user invokes, and a policy
 * file in a separate file says so. */
// piton: CodexAdapter
const CODEX: Adapter = {
  targetId: "codex",
  exportName: "CodexAdapter",
  root: ".codex",
  instructionFile: "AGENTS.md",
  referenceRoot: ".codex/reference",
  skillRoot: ".agents/skills",
  agentRoot: ".codex/agents",
  commandRoot: ".agents/skills",
  commandSupport: "translated-skill-with-policy",
  agentFormat: "toml",
  documentationChecked: "2026-09-21",
  discoveredSkillRoots: [],
  honoursCommandTranslations: false,
  honoursCommandPolicy: false,
  skillPermissionFiles: [],
  offersOneCopy: false,
  supportsAgents: true,
  supportsCommands: true,
  agentOptions: [
    { name: "model", rule: text },
    { name: "model_reasoning_effort", rule: oneOf("minimal", "low", "medium", "high", "xhigh") },
    { name: "sandbox_mode", rule: oneOf("read-only", "workspace-write", "danger-full-access") },
  ],
  skillOptions: [],
  commandOptions: [],
  descriptionRequired: ["skill", "command", "agent"],
  descriptionRange: [1, 1024],
  // The `project_doc_max_bytes` of Codex is 32 KiB by default.
  instructionByteLimit: 32 * 1024,
  instructionOverride: "AGENTS.override.md",
  loadsNestedInstructions: true,
  ruleRoot: null,
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: null,
};

/** OpenCode. Commands are native. The tool also discovers the skill
 * directories of Claude Code and Codex. */
// piton: OpenCodeAdapter
const OPENCODE: Adapter = {
  targetId: "opencode",
  exportName: "OpenCodeAdapter",
  root: ".opencode",
  instructionFile: "AGENTS.md",
  referenceRoot: ".opencode/reference",
  skillRoot: ".opencode/skills",
  agentRoot: ".opencode/agents",
  commandRoot: ".opencode/commands",
  commandSupport: "native",
  agentFormat: "markdown-filename-identity",
  documentationChecked: "2026-09-21",
  discoveredSkillRoots: [".claude/skills", ".agents/skills"],
  honoursCommandTranslations: false,
  honoursCommandPolicy: false,
  skillPermissionFiles: ["opencode.json", "opencode.jsonc"],
  offersOneCopy: false,
  supportsAgents: true,
  supportsCommands: true,
  agentOptions: [
    { name: "mode", rule: oneOf("primary", "subagent", "all") },
    { name: "model", rule: providerModel },
    { name: "permission", rule: { kind: "permission-map" } },
  ],
  skillOptions: [],
  commandOptions: [
    { name: "agent", rule: text },
    { name: "model", rule: providerModel },
  ],
  descriptionRequired: ["skill", "agent"],
  descriptionRange: [1, 1024],
  instructionByteLimit: null,
  instructionOverride: null,
  loadsNestedInstructions: false,
  ruleRoot: null,
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: null,
};

/** Muse Code. It reads AGENTS.md and the skill directories of Codex and
 * Claude Code, and it honours their command translations. It has no agent
 * definition in a project. */
// piton: MuseAdapter
const MUSE: Adapter = {
  targetId: "muse",
  exportName: "MuseAdapter",
  root: ".muse",
  instructionFile: "AGENTS.md",
  referenceRoot: ".muse/reference",
  skillRoot: ".agents/skills",
  agentRoot: ".muse/agents",
  commandRoot: ".agents/skills",
  commandSupport: "translated-skill",
  agentFormat: "markdown-named",
  documentationChecked: "2026-10-13",
  // In the order of priority of Muse. Muse skips a copy in a later directory.
  discoveredSkillRoots: [".agents/skills", ".claude/skills", ".codex/skills"],
  honoursCommandTranslations: true,
  honoursCommandPolicy: true,
  skillPermissionFiles: [],
  offersOneCopy: true,
  supportsAgents: false,
  supportsCommands: true,
  agentOptions: [],
  skillOptions: [],
  commandOptions: [],
  descriptionRequired: ["skill", "command"],
  descriptionRange: [1, 1024],
  instructionByteLimit: null,
  instructionOverride: null,
  loadsNestedInstructions: true,
  ruleRoot: null,
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: null,
};

/** Google Antigravity, which the agy CLI runs. It reads AGENTS.md only at the
 * workspace and above, so a scoped instruction becomes a glob rule. It has no
 * form that keeps the activation of a command. */
// piton: AntigravityAdapter
const ANTIGRAVITY: Adapter = {
  targetId: "antigravity",
  exportName: "AntigravityAdapter",
  root: ".agents",
  instructionFile: "AGENTS.md",
  referenceRoot: ".agents/reference",
  skillRoot: ".agents/skills",
  agentRoot: ".agents/agents",
  commandRoot: ".agents/skills",
  commandSupport: "translated-skill",
  agentFormat: "markdown-named",
  documentationChecked: "2026-12-21",
  discoveredSkillRoots: [".agents/skills"],
  honoursCommandTranslations: false,
  honoursCommandPolicy: false,
  skillPermissionFiles: [],
  offersOneCopy: true,
  supportsAgents: true,
  supportsCommands: false,
  agentOptions: [
    { name: "model", rule: oneOf("inherit", "flash", "pro") },
    { name: "tools", rule: textOrList },
    { name: "commandExecutionPolicy", rule: oneOf("off", "auto", "eager", "sandbox") },
  ],
  skillOptions: [],
  commandOptions: [],
  descriptionRequired: ["skill", "agent"],
  descriptionRange: [1, 1024],
  instructionByteLimit: null,
  instructionOverride: null,
  loadsNestedInstructions: false,
  ruleRoot: ".agents/rules",
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: 24_000,
};

/** What the adapters of the tools that read `.agents/skills` have in common.
 * Such a tool honours the metadata of a command skill, but not the policy
 * file of Codex. */
// piton: SharedSkillsAdapter
const SHARED_SKILLS = {
  instructionFile: "AGENTS.md",
  skillRoot: ".agents/skills",
  commandRoot: ".agents/skills",
  commandSupport: "translated-skill",
  agentFormat: "markdown-named",
  documentationChecked: "2026-12-22",
  honoursCommandTranslations: true,
  honoursCommandPolicy: false,
  skillPermissionFiles: [],
  offersOneCopy: false,
  supportsAgents: true,
  supportsCommands: true,
  agentOptions: [
    { name: "tools", rule: textOrList },
    { name: "model", rule: text },
  ],
  skillOptions: [],
  commandOptions: [],
  descriptionRequired: ["skill", "command", "agent"],
  descriptionRange: [1, 1024],
  instructionByteLimit: null,
  instructionOverride: null,
  loadsNestedInstructions: true,
  ruleRoot: null,
  ruleSuffix: ".md",
  ruleFormat: "globs",
  ruleByteLimit: null,
} satisfies Partial<Adapter>;

/** GitHub Copilot CLI. It reads no nested AGENTS.md, so a scoped instruction
 * becomes a path instruction. */
// piton: CopilotAdapter
const COPILOT: Adapter = {
  ...SHARED_SKILLS,
  targetId: "copilot",
  exportName: "CopilotAdapter",
  root: ".github",
  referenceRoot: ".github/reference",
  agentRoot: ".github/agents",
  discoveredSkillRoots: [".github/skills", ".agents/skills", ".claude/skills"],
  offersOneCopy: true,
  loadsNestedInstructions: false,
  ruleRoot: ".github/instructions",
  ruleSuffix: ".instructions.md",
  ruleFormat: "apply-to",
};

/** Grok Build. */
// piton: GrokAdapter
const GROK: Adapter = {
  ...SHARED_SKILLS,
  targetId: "grok",
  exportName: "GrokAdapter",
  root: ".grok",
  referenceRoot: ".grok/reference",
  agentRoot: ".grok/agents",
  discoveredSkillRoots: [".grok/skills", ".agents/skills", ".claude/skills", ".cursor/skills"],
  offersOneCopy: true,
};

/** Pi. It has no agent definition in a project. */
// piton: PiAdapter
const PI: Adapter = {
  ...SHARED_SKILLS,
  targetId: "pi",
  exportName: "PiAdapter",
  root: ".pi",
  referenceRoot: ".pi/reference",
  agentRoot: ".pi/agents",
  discoveredSkillRoots: [".pi/skills", ".agents/skills"],
  offersOneCopy: true,
  supportsAgents: false,
  agentOptions: [],
};

/** Factory Droid. Its agents are droids. */
// piton: DroidAdapter
const DROID: Adapter = {
  ...SHARED_SKILLS,
  targetId: "droid",
  exportName: "DroidAdapter",
  root: ".factory",
  referenceRoot: ".factory/reference",
  agentRoot: ".factory/droids",
  discoveredSkillRoots: [".factory/skills", ".agents/skills", ".agent/skills"],
};

/** Qwen Code. */
// piton: QwenAdapter
const QWEN: Adapter = {
  ...SHARED_SKILLS,
  targetId: "qwen",
  exportName: "QwenAdapter",
  root: ".qwen",
  referenceRoot: ".qwen/reference",
  agentRoot: ".qwen/agents",
  discoveredSkillRoots: [".qwen/skills", ".agents/skills"],
  offersOneCopy: true,
};

/** Kilo Code, a fork of OpenCode. Commands are native, and a skill permission
 * hides the command skills of other adapters. */
// piton: KiloAdapter
const KILO: Adapter = {
  ...SHARED_SKILLS,
  targetId: "kilo",
  exportName: "KiloAdapter",
  root: ".kilo",
  referenceRoot: ".kilo/reference",
  agentRoot: ".kilo/agents",
  commandRoot: ".kilo/commands",
  commandSupport: "native",
  agentFormat: "markdown-filename-identity",
  discoveredSkillRoots: [".kilo/skills", ".kilocode/skills", ".agents/skills", ".claude/skills"],
  honoursCommandTranslations: false,
  skillPermissionFiles: ["kilo.json", "kilo.jsonc"],
  agentOptions: OPENCODE.agentOptions,
  commandOptions: OPENCODE.commandOptions,
  descriptionRequired: ["skill", "agent"],
};

/** Kimi Code. */
// piton: KimiAdapter
const KIMI: Adapter = {
  ...SHARED_SKILLS,
  targetId: "kimi",
  exportName: "KimiAdapter",
  root: ".kimi-code",
  referenceRoot: ".kimi-code/reference",
  agentRoot: ".kimi-code/agents",
  discoveredSkillRoots: [".kimi-code/skills", ".agents/skills"],
  agentOptions: [{ name: "tools", rule: textOrList }],
};

/** Kiro. The model can select each skill, so it gets no commands. */
// piton: KiroAdapter
const KIRO: Adapter = {
  ...SHARED_SKILLS,
  targetId: "kiro",
  exportName: "KiroAdapter",
  root: ".kiro",
  referenceRoot: ".kiro/reference",
  agentRoot: ".kiro/agents",
  discoveredSkillRoots: [".kiro/skills", ".agents/skills"],
  honoursCommandTranslations: false,
  supportsCommands: false,
};

/** Amp. It has no commands and no agent definition in a project. */
// piton: AmpAdapter
const AMP: Adapter = {
  ...SHARED_SKILLS,
  targetId: "amp",
  exportName: "AmpAdapter",
  root: ".amp",
  referenceRoot: ".amp/reference",
  agentRoot: ".amp/agents",
  discoveredSkillRoots: [".agents/skills", ".claude/skills"],
  honoursCommandTranslations: false,
  supportsAgents: false,
  supportsCommands: false,
  agentOptions: [],
};

/** Goose. The model can select each skill, so it gets no commands. */
// piton: GooseAdapter
const GOOSE: Adapter = {
  ...SHARED_SKILLS,
  targetId: "goose",
  exportName: "GooseAdapter",
  root: ".goose",
  referenceRoot: ".goose/reference",
  agentRoot: ".goose/agents",
  discoveredSkillRoots: [".goose/skills", ".agents/skills", ".claude/skills"],
  honoursCommandTranslations: false,
  supportsCommands: false,
  agentOptions: [{ name: "model", rule: text }],
};

/** Cline. Commands are native workflows. It reads AGENTS.md only at the root,
 * so a scoped instruction becomes a path rule. */
// piton: ClineAdapter
const CLINE: Adapter = {
  ...SHARED_SKILLS,
  targetId: "cline",
  exportName: "ClineAdapter",
  root: ".cline",
  referenceRoot: ".cline/reference",
  agentRoot: ".cline/agents",
  commandRoot: ".cline/workflows",
  commandSupport: "native",
  discoveredSkillRoots: [".cline/skills", ".agents/skills", ".claude/skills"],
  honoursCommandTranslations: false,
  supportsAgents: false,
  agentOptions: [],
  descriptionRequired: ["skill"],
  loadsNestedInstructions: false,
  ruleRoot: ".cline/rules",
  ruleFormat: "paths",
};

/** Every adapter, in the order that diagnostics list them. */
export const ADAPTERS: Adapter[] = [
  CLAUDE_CODE, CODEX, OPENCODE, MUSE, ANTIGRAVITY, COPILOT, GROK, PI, DROID, QWEN, KILO, KIMI, KIRO, AMP, GOOSE, CLINE,
];

/** The adapter with this target id, if one exists. */
export function adapterFor(target: string): Adapter | null {
  return ADAPTERS.find((adapter) => adapter.targetId === target) ?? null;
}

/** An adapter as the project configures it: the facts of its anchor, over
 * the facts of the adapter with the same target id. */
export interface Target {
  base: Adapter;
  id: string;
  /** The name of the adapter anchor, for diagnostics. */
  anchorName: string;
  root: string;
  instructionFile: string;
  referenceRoot: string;
  /** Output templates with a `<name>` placeholder. */
  skillOutput: string;
  commandOutput: string;
  policyOutput: string | null;
  agentOutput: string;
  commandSupport: CommandSupport;
  agentFormat: AgentFormat;
  defaultMode: string | null;
  documentationChecked: string;
  instructionByteLimit: number | null;
  /** False if the tool has no form that keeps the activation of a command. */
  supportsCommands: boolean;
  /** False if the tool has no agent definition in a project. */
  supportsAgents: boolean;
  /** The directory of glob rules that hold scoped instructions, or null. */
  ruleRoot: string | null;
  /** What follows the scope in the name of a rule file. */
  ruleSuffix: string;
  /** The largest rule file that the tool reads, in bytes. */
  ruleByteLimit: number | null;
}

/** A target with only the facts of an adapter. */
export function builtinTarget(base: Adapter): Target {
  const command =
    base.commandSupport === "native" ? `${base.commandRoot}/x-<name>.md` : `${base.commandRoot}/x-<name>/SKILL.md`;
  return {
    base,
    id: base.targetId,
    anchorName: base.exportName,
    root: base.root,
    instructionFile: base.instructionFile,
    referenceRoot: base.referenceRoot,
    skillOutput: `${base.skillRoot}/<name>/SKILL.md`,
    commandOutput: command,
    policyOutput:
      base.commandSupport === "translated-skill-with-policy" ? `${base.commandRoot}/x-<name>/agents/openai.yaml` : null,
    agentOutput: `${base.agentRoot}/<name>.${base.agentFormat === "toml" ? "toml" : "md"}`,
    commandSupport: base.commandSupport,
    agentFormat: base.agentFormat,
    defaultMode: base.agentFormat === "markdown-filename-identity" ? "subagent" : null,
    documentationChecked: base.documentationChecked,
    instructionByteLimit: base.instructionByteLimit,
    supportsCommands: base.supportsCommands,
    supportsAgents: base.supportsAgents,
    ruleRoot: base.ruleRoot,
    ruleSuffix: base.ruleSuffix,
    ruleByteLimit: base.ruleByteLimit,
  };
}

/** Follows a dot path through dictionaries and the entries of mixed blocks. */
function lookup(properties: Record<string, Json>, path: string[]): Json | undefined {
  let value: Json | undefined = properties[path[0]];
  for (const key of path.slice(1)) {
    value = member(value, key);
    if (value === undefined) return undefined;
  }
  return value;
}

/** The value of `key` in a dictionary, or in a block that mixes keys with
 * other items. */
function member(value: Json | undefined, key: string): Json | undefined {
  if (value === null || value === undefined || typeof value !== "object") return undefined;
  if (Array.isArray(value)) {
    for (const item of value) {
      if (item !== null && typeof item === "object" && !Array.isArray(item) && Object.hasOwn(item, key)) {
        return item[key];
      }
    }
    return undefined;
  }
  return Object.hasOwn(value, key) ? value[key] : undefined;
}

/** A text value without its surrounding white space, or null. */
export function plain(value: Json | undefined): string | null {
  return typeof value === "string" ? trim(value) : null;
}

/** A target from the resolved properties of an adapter anchor. Each fact
 * that the anchor states replaces the fact of the adapter. */
// piton: Adapter
export function targetFromAnchor(base: Adapter, anchorName: string, properties: Record<string, Json>): Target {
  const target = builtinTarget(base);
  target.anchorName = anchorName;
  const textAt = (...path: string[]) => plain(lookup(properties, path));
  const template = (...path: string[]) => {
    const output = textAt(...path);
    return output !== null && output.includes("<name>") ? output : null;
  };

  const file = textAt("instructionFile");
  if (file !== null) target.instructionFile = file;
  const reference = textAt("referenceRoot");
  if (reference !== null) {
    const root = reference.replace(/\/+$/, "");
    const slash = root.lastIndexOf("/");
    target.root = slash >= 0 ? root.slice(0, slash) : root;
    target.referenceRoot = root;
  }
  const checked = textAt("documentationChecked");
  if (checked !== null) target.documentationChecked = checked;
  target.skillOutput = template("skill", "output") ?? target.skillOutput;
  target.commandOutput = template("command", "output") ?? target.commandOutput;
  target.policyOutput = template("command", "policyOutput") ?? target.policyOutput;
  target.agentOutput = template("agent", "output") ?? target.agentOutput;
  const support = textAt("command", "support");
  if (support !== null) {
    target.supportsCommands = support !== "unsupported";
    target.commandSupport =
      support === "native"
        ? "native"
        : target.policyOutput !== null
          ? "translated-skill-with-policy"
          : "translated-skill";
  }
  const agentSupport = textAt("agent", "support");
  if (agentSupport !== null) target.supportsAgents = agentSupport !== "unsupported";
  // The rule output names its directory before `/<scope>`, and its suffix
  // after it.
  const rule = /(\S+)\/<scope>(\S*\.md)/.exec(textAt("instruction", "scopedRule", "output") ?? "");
  if (rule !== null) [, target.ruleRoot, target.ruleSuffix] = rule;
  const ruleLimit = byteCount(lookup(properties, ["instruction", "ruleByteLimit"]));
  if (ruleLimit !== null) target.ruleByteLimit = ruleLimit;
  if (target.agentOutput.endsWith(".toml")) {
    target.agentFormat = "toml";
  } else {
    const metadata = lookup(properties, ["agent", "metadata"]);
    if (metadata !== undefined) {
      target.agentFormat = hasKey(metadata, "name") ? "markdown-named" : "markdown-filename-identity";
    }
  }
  const mode = textAt("agent", "defaultMode");
  if (mode !== null) target.defaultMode = mode;
  return target;
}

/** A number of bytes: a number, or the first number before `bytes` in a
 * text, like "at most 24,000 bytes". */
function byteCount(value: Json | undefined): number | null {
  if (typeof value === "number") return Number.isInteger(value) && value > 0 ? value : null;
  if (typeof value !== "string") return null;
  const found = /(\d{1,3}(?:,\d{3})+|\d+)\s*bytes/.exec(value);
  return found === null ? null : Number(found[1].replaceAll(",", ""));
}

function hasKey(value: Json, key: string): boolean {
  return value !== null && typeof value === "object" && member(value, key) !== undefined;
}

/** The compiled instruction tree of a target. */
// piton: CompiledInstructionsReference
export function compiledInstructionRoot(target: Target): string {
  return `${target.referenceRoot}/instructions`;
}

export function skillPath(target: Target, name: string): string {
  return target.skillOutput.replaceAll("<name>", name);
}

/** The rule that holds the scoped instructions of `scope` for a target with a
 * rule root, or null. Each hyphen of the scope is doubled and
 * each slash becomes one hyphen, so `a/b` and `a-b` get different rules. */
// piton: Adapter.scopedRules
export function rulePath(target: Target, scope: string): string | null {
  const root = target.ruleRoot;
  if (root === null || scope === "") return null;
  const name = scope.replace(/\/+$/, "").replaceAll("-", "--").replaceAll("/", "-");
  return `${root}/${name}${target.ruleSuffix}`;
}

/** The metadata that makes a rule apply to the files of its scope. */
// piton: Adapter.scopedRules
export function ruleMetadata(target: Target, scope: string): Record<string, string | string[]> {
  const files = `${scope}/**`;
  switch (target.base.ruleFormat) {
    case "globs":
      return { trigger: "glob", globs: files };
    case "apply-to":
      return { applyTo: files };
    case "paths":
      return { paths: [files] };
  }
}

/** True if the tool reads a scoped instruction only when a configuration
 * names its file: it loads no nested file, and it has no rules. */
export function needsConfiguredInstructions(target: Target): boolean {
  return !target.base.loadsNestedInstructions && target.ruleRoot === null;
}

/** The output path of a command, for a name without its `x-` prefix. */
// piton: CommandBehavior
export function commandPath(target: Target, name: string): string {
  return target.commandOutput.replaceAll("<name>", name);
}

// piton: CodexAdapter.command.policyOutput
export function policyPath(target: Target, name: string): string | null {
  return target.policyOutput === null ? null : target.policyOutput.replaceAll("<name>", name);
}

export function agentPath(target: Target, name: string): string {
  return target.agentOutput.replaceAll("<name>", name);
}

/** The native options that a target accepts for one construct. */
// piton: Adapter.metadata
export function optionsFor(target: Target, kind: ConstructKind): NativeOption[] {
  switch (kind) {
    case "skill":
      return target.base.skillOptions;
    case "command":
      return target.base.commandOptions;
    case "agent":
      return target.base.agentOptions;
    case "instruction":
      return [];
  }
}

export function requiresDescription(target: Target, kind: ConstructKind): boolean {
  return target.base.descriptionRequired.includes(kind);
}

/** Gives true if the tool of the target discovers `path`, the SKILL.md of a
 * skill, in a directory that other adapters can write. */
// piton: Adapter.multipleAdapters.discoveredSkills
export function discovers(target: Target, path: string): boolean {
  return target.base.discoveredSkillRoots.some((root) => path.startsWith(`${root}/`));
}
