// The Belay adapters `piton init` offers.

/** A Belay adapter: its target id, the anchor @piton/belay exports for it,
 * and the platform's name for people choosing. In the order @piton/belay
 * exports them. */
export interface Adapter {
  targetId: string;
  exportName: string;
  platform: string;
}

// piton: Initialization.adapters
export const ADAPTERS: Adapter[] = [
  { targetId: "claude-code", exportName: "ClaudeCodeAdapter", platform: "Claude Code" },
  { targetId: "codex", exportName: "CodexAdapter", platform: "Codex" },
  { targetId: "opencode", exportName: "OpenCodeAdapter", platform: "OpenCode" },
  { targetId: "muse", exportName: "MuseAdapter", platform: "Muse Code" },
  { targetId: "antigravity", exportName: "AntigravityAdapter", platform: "Antigravity" },
  { targetId: "copilot", exportName: "CopilotAdapter", platform: "GitHub Copilot CLI" },
  { targetId: "grok", exportName: "GrokAdapter", platform: "Grok Build" },
  { targetId: "pi", exportName: "PiAdapter", platform: "Pi" },
  { targetId: "droid", exportName: "DroidAdapter", platform: "Factory Droid" },
  { targetId: "qwen", exportName: "QwenAdapter", platform: "Qwen Code" },
  { targetId: "kilo", exportName: "KiloAdapter", platform: "Kilo Code" },
  { targetId: "kimi", exportName: "KimiAdapter", platform: "Kimi Code" },
  { targetId: "kiro", exportName: "KiroAdapter", platform: "Kiro" },
  { targetId: "amp", exportName: "AmpAdapter", platform: "Amp" },
  { targetId: "goose", exportName: "GooseAdapter", platform: "Goose" },
  { targetId: "cline", exportName: "ClineAdapter", platform: "Cline" },
];

/** The adapters `--adapter` names by target id, each once, in the order
 * @piton/belay exports them; or the first name that isn't one. */
// piton: Init.namedArguments.adapter
export function adaptersNamed(names: string[]): { chosen: Adapter[] } | { unknown: string } {
  const chosen = new Set<Adapter>();
  for (const raw of names) {
    const name = raw.trim();
    const adapter = ADAPTERS.find((known) => known.targetId === name);
    if (adapter === undefined) return { unknown: name };
    chosen.add(adapter);
  }
  return { chosen: ADAPTERS.filter((adapter) => chosen.has(adapter)) };
}
