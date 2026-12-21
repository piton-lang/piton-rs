// This module holds the migrations.
//
// A migration finds one old way to write a project in the files of the
// project, as they are. It does not compile them, because a project that
// needs a migration often does not compile. It gives the full new contents of
// each file that it changes.

import type { Context, Finding } from "@piton/plugin";

/** The configuration file, at the project root. */
const CONFIG = "piton.config.pi";

/** The number of spaces before the text of a line. */
function indentOf(line: string): number {
  return line.length - line.trimStart().length;
}

/** The index after the last line of the block that starts at `at`: the lines
 * below it that are blank or more indented than it. Blank lines at the end
 * of the block are not part of it. */
function blockEnd(lines: string[], at: number): number {
  const indent = indentOf(lines[at]);
  let end = at + 1;
  let last = at + 1;
  while (end < lines.length) {
    const line = lines[end];
    if (line.trim().length > 0) {
      if (indentOf(line) <= indent) break;
      last = end + 1;
    }
    end += 1;
  }
  return last;
}

/** The text after the colon of a `key:` line, trimmed. */
function inlineValue(line: string): string {
  return line.slice(line.indexOf(":") + 1).trim();
}

/** Splits the items of an inline list `[a, b]` at the commas that are not in
 * braces, brackets or parentheses. A value that is not a list is one item. */
function inlineItems(value: string): string[] {
  if (!(value.startsWith("[") && value.endsWith("]"))) return value.length > 0 ? [value] : [];
  const inner = value.slice(1, -1);
  const items: string[] = [];
  let depth = 0;
  let current = "";
  for (const ch of inner) {
    if (ch === "{" || ch === "[" || ch === "(") depth += 1;
    if (ch === "}" || ch === "]" || ch === ")") depth -= 1;
    if (ch === "," && depth === 0) {
      items.push(current.trim());
      current = "";
    } else {
      current += ch;
    }
  }
  items.push(current.trim());
  return items.filter((item) => item.length > 0);
}

/** The item lines of the key at `at`, indented to `indent`. A block keeps its
 * lines, moved to the new indent. An inline list gives one `- item` line for
 * each item. */
function itemLines(lines: string[], at: number, indent: number): string[] {
  const value = inlineValue(lines[at]);
  if (value.length > 0) return inlineItems(value).map((item) => `${" ".repeat(indent)}- ${item}`);
  const block = lines.slice(at + 1, blockEnd(lines, at));
  const first = block.find((line) => line.trim().length > 0);
  if (first === undefined) return [];
  const shift = indent - indentOf(first);
  return block.map((line) => {
    if (line.trim().length === 0) return "";
    const own = Math.max(0, indentOf(line) + shift);
    return " ".repeat(own) + line.trimStart();
  });
}

/** Moves the items of `frameworks:` to `plugins:` in the text of a
 * configuration. Gives null when the text has no `frameworks:` key. When it
 * has one, the text that it gives never has the key: each key can hold its
 * items as a block or as an inline list. */
// piton: FrameworksToPlugins.edit
export function frameworksToPlugins(text: string): string | null {
  const lines = text.split("\n");
  const at = lines.findIndex((line) => /^\s+frameworks:/.test(line));
  if (at < 0) return null;
  const indent = indentOf(lines[at]);
  const isPlugins = (line: string) => indentOf(line) === indent && /^\s+plugins:/.test(line);
  const pluginsAt = lines.findIndex(isPlugins);

  // Without a plugins key, the frameworks key gets the new name.
  if (pluginsAt < 0) {
    lines[at] = lines[at].replace("frameworks:", "plugins:");
    return lines.join("\n");
  }

  // With the two keys, the items of frameworks go to the end of plugins.
  // An inline plugins list becomes a block first, so that items can follow.
  const pluginsBlock = lines.slice(pluginsAt + 1, blockEnd(lines, pluginsAt));
  const firstPlugin = pluginsBlock.find((line) => line.trim().length > 0);
  const itemIndent = firstPlugin === undefined ? indent + 4 : indentOf(firstPlugin);
  const moved = itemLines(lines, at, itemIndent);

  const end = inlineValue(lines[at]).length > 0 ? at + 1 : blockEnd(lines, at);
  lines.splice(at, end - at);
  // Remove a blank line that the removal leaves next to another one.
  if (at > 0 && at < lines.length && lines[at - 1].trim() === "" && lines[at].trim() === "") lines.splice(at, 1);

  const target = lines.findIndex(isPlugins);
  const present = itemLines(lines, target, itemIndent);
  const targetEnd = inlineValue(lines[target]).length > 0 ? target + 1 : blockEnd(lines, target);
  const key = lines[target].slice(0, lines[target].indexOf(":") + 1);
  lines.splice(target, targetEnd - target, key, ...present, ...moved);
  return lines.join("\n");
}

/** The directory part of a path with `/` separators, or "" for none. */
function directoryOf(path: string): string {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? "" : path.slice(0, slash);
}

/** Joins a written path to a directory, and resolves `.` and `..`. */
function joinPath(base: string, written: string): string {
  const parts: string[] = [];
  for (const part of [...base.split("/"), ...written.split("/")]) {
    if (part === "" || part === ".") continue;
    if (part === "..") parts.pop();
    else parts.push(part);
  }
  return parts.join("/");
}

/** The paths that a `files:` key names: one inline path, or one for each
 * `target: path` line of its block. A `null` names no path. */
function namedPaths(lines: string[], at: number): string[] {
  const inline = inlineValue(lines[at]);
  const values = inline.length > 0 ? [inline] : lines.slice(at + 1, blockEnd(lines, at)).map(inlineValue);
  return values.filter((value) => value.length > 0 && value !== "null");
}

/** Changes `skill` to `vendored-skill` and `agent` to `vendored-agent` where
 * a vendored file supplies the whole construct. Gives null when the text
 * needs no change.
 *
 * A skill is vendored when a folder that its `files` names holds a
 * SKILL.md. An agent is vendored when it has a `file`. `hasSkillFile` tells
 * if a folder, as the file writes it, holds a SKILL.md. */
// piton: VendoredKeywords.edit
export function vendoredKeywords(text: string, hasSkillFile: (written: string) => boolean): string | null {
  const lines = text.split("\n");
  let changed = false;
  for (let at = 0; at < lines.length; at += 1) {
    const header = /^(export )?(skill|agent) ([A-Za-z_][A-Za-z0-9_]*)\b(.*):\s*$/.exec(lines[at]);
    if (header === null) continue;
    const kind = header[2];
    const end = blockEnd(lines, at);
    let vendored = false;
    for (let inner = at + 1; inner < end; inner += 1) {
      if (indentOf(lines[inner]) !== 4) continue;
      if (kind === "agent" && /^\s+file:/.test(lines[inner]) && inlineValue(lines[inner]) !== "null") vendored = true;
      if (kind === "skill" && /^\s+files:/.test(lines[inner])) vendored = namedPaths(lines, inner).some(hasSkillFile);
    }
    if (!vendored) continue;
    lines[at] = `${header[1] ?? ""}vendored-${kind} ${header[3]}${header[4]}:`;
    changed = true;
  }
  return changed ? lines.join("\n") : null;
}

/** The names that Belay gave its instruction settings and special imports
 * before, each with its new name. */
const SHAPE_NAMES: [string, string][] = [
  ["BELAY_COMPILED_SHAPE", "BELAY_COMPILED_INSTRUCTIONS"],
  ["BELAY_SHAPE_ROOT", "BELAY_INSTRUCTION_ROOT"],
];

/** Gives true if the line starts a Belay settings anchor: a `belay-config`
 * declaration, or an anchor that extends `BelayConfig`. */
// piton: ShapeToInstruction.detects
function isBelaySettings(line: string): boolean {
  return (
    /^(export )?belay-config\s/.test(line) ||
    /^(export )?(abstract )?anchor\s.*\bextends\b.*\bBelayConfig\b/.test(line)
  );
}

/** Replaces each name of `names` as a whole word in `text`. */
function renameWords(text: string, names: [string, string][]): string {
  let out = text;
  for (const [old, now] of names) out = out.replace(new RegExp(`\\b${old}\\b`, "g"), now);
  return out;
}

/** Changes the shape names of Belay to the instruction names in the text of
 * a Piton file. Gives null when the text needs no change.
 *
 * The `shapeRoot` key of a Belay settings anchor becomes `instructionRoot`.
 * An import or export of `BELAY_SHAPE_ROOT` or `BELAY_COMPILED_SHAPE` from
 * `@piton/belay` gets the new name. When the file binds the old name, each
 * use in an expression gets the new name too. An alias stays, because the
 * file gives that name itself. Prose outside braces does not change. */
// piton: ShapeToInstruction.edit
export function shapeToInstruction(text: string): string | null {
  const lines = text.split("\n");
  let changed = false;

  // The settings key.
  for (let at = 0; at < lines.length; at += 1) {
    if (!isBelaySettings(lines[at])) continue;
    const end = blockEnd(lines, at);
    for (let inner = at + 1; inner < end; inner += 1) {
      if (indentOf(lines[inner]) === 4 && /^\s+shapeRoot:/.test(lines[inner])) {
        lines[inner] = lines[inner].replace("shapeRoot:", "instructionRoot:");
        changed = true;
      }
    }
  }

  // The import and export statements from @piton/belay, with their
  // continuation lines.
  const bound: [string, string][] = [];
  for (let at = 0; at < lines.length; at += 1) {
    if (!/^(from @piton\/belay (import|export))\b/.test(lines[at])) continue;
    const end = blockEnd(lines, at);
    for (let inner = at; inner < end; inner += 1) {
      for (const [old, now] of SHAPE_NAMES) {
        // A word after the name is its alias.
        const found = new RegExp(`\\b${old}\\b(\\s+[A-Za-z_][A-Za-z0-9_]*)?`).exec(lines[inner]);
        if (found === null) continue;
        if (found[1] === undefined) bound.push([old, now]);
        lines[inner] = lines[inner].replace(new RegExp(`\\b${old}\\b`), now);
        changed = true;
      }
    }
  }

  // The uses in expressions: `{...}`, `${...}`, `#{...}` and `@{...}`.
  if (bound.length > 0) {
    for (let at = 0; at < lines.length; at += 1) {
      if (/^(from|use)\s/.test(lines[at])) continue;
      const updated = lines[at].replace(/\{[^{}]*\}/g, (expression) => renameWords(expression, bound));
      if (updated !== lines[at]) {
        lines[at] = updated;
        changed = true;
      }
    }
  }
  return changed ? lines.join("\n") : null;
}

/** Every Piton file below the source root, relative to the project root.
 * Installed packages belong to their own projects, so the list leaves out
 * `tethers/`. */
// piton: VendoredKeywords.detects
function sourceFiles(ctx: Context, sourceRoot: string): string[] {
  if (ctx.stat(sourceRoot === "" ? "." : sourceRoot)?.kind !== "directory") return [];
  return ctx
    .listFiles(sourceRoot === "" ? "." : sourceRoot)
    .map((file) => (sourceRoot === "" ? file.path : `${sourceRoot}/${file.path}`))
    .filter((path) => path.endsWith(".pi") && !path.startsWith("tethers/") && !path.includes("/tethers/"));
}

/** Every migration that the project needs.
 *
 * Two migrations can change one file. Each migration reads the contents
 * that the migrations before it gave, so the last edit of a file holds all
 * the changes. */
// piton: Migration.adding
export function findings(ctx: Context): Finding[] {
  const out: Finding[] = [];
  if (ctx.stat(CONFIG)?.kind !== "file") return out;
  const updated = new Map<string, string>();
  const read = (path: string): string => updated.get(path) ?? ctx.readFile(path);

  // The source root, relative to the project root, or "" for the root itself.
  const project = ctx.project();
  const root = project.root.endsWith("/") ? project.root : `${project.root}/`;
  const sourceRoot = project.sourceRoot.startsWith(root) ? project.sourceRoot.slice(root.length) : "";
  const sources = sourceFiles(ctx, sourceRoot);

  const vendored = [];
  for (const path of sources) {
    const text = read(path);
    // Most files declare no vendored construct. This test is fast.
    if (!text.includes("file:") && !text.includes("files:")) continue;
    const directory = directoryOf(path);
    const contents = vendoredKeywords(text, (written) => {
      const folder = written.startsWith("/") ? joinPath(sourceRoot, written.slice(1)) : joinPath(directory, written);
      return ctx.stat(`${folder}/SKILL.md`)?.kind === "file";
    });
    if (contents === null) continue;
    updated.set(path, contents);
    vendored.push({ path, contents });
  }
  if (vendored.length > 0) {
    out.push({
      message: `${vendored.length === 1 ? "a file declares" : `${vendored.length} files declare`} a vendored skill or agent with \`skill\` or \`agent\`, which is now \`vendored-skill\` or \`vendored-agent\``,
      edits: vendored,
    });
  }

  const renamed = [];
  for (const path of [CONFIG, ...sources.filter((path) => path !== CONFIG)]) {
    const text = read(path);
    // Most files name no shape setting or import. This test is fast.
    if (!text.includes("shapeRoot") && !text.includes("BELAY_COMPILED_SHAPE") && !text.includes("BELAY_SHAPE_ROOT")) {
      continue;
    }
    const contents = shapeToInstruction(text);
    if (contents === null) continue;
    updated.set(path, contents);
    renamed.push({ path, contents });
  }
  if (renamed.length > 0) {
    out.push({
      message:
        "Belay names its instruction settings with instruction, not shape: `shapeRoot` is now `instructionRoot`, `BELAY_SHAPE_ROOT` is now `BELAY_INSTRUCTION_ROOT`, and `BELAY_COMPILED_SHAPE` is now `BELAY_COMPILED_INSTRUCTIONS`",
      edits: renamed,
    });
  }

  const moved = frameworksToPlugins(read(CONFIG));
  if (moved !== null) {
    updated.set(CONFIG, moved);
    out.push({
      message: "piton.config.pi lists frameworks, which is now plugins: a framework is a plugin",
      edits: [{ path: CONFIG, contents: moved }],
    });
  }
  return out;
}
