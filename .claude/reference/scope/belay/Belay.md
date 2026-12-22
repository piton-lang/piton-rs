# Belay

## Description

A Piton framework for structured agent instructions, skills, commands, and agents, compiled into the formats used by agentic coding tools.

## Plugin

[BelayPlugin](./Plugin.md#belay-plugin)

## Special Imports

```
description: The following special imports can be brought in from `@piton/belay` and used. They're the Belay plugin's placeholders: filled in by Belay's build, for each adapter, as a path relative to the file they end up in. Anywhere else, like the output of `piton compile` or the renderer's output of `piton build`, the project root resolves the same way, the code and instruction roots are written as the project root, and the agent root and compiled instructions, which only exist for an adapter, are written as their names.
BELAY_AGENT_ROOT: The agent's directory, the one that holds the adapter's reference root, like .claude.
BELAY_PROJECT_ROOT: The project, where piton.config.pi lives.
BELAY_INSTRUCTION_ROOT: The instruction root as configured in the project config. If not specified, it's the project root.
BELAY_CODE_ROOT: The code as configured in the project config.
BELAY_COMPILED_INSTRUCTIONS: The compiled copy of the scoped instructions for the agent, under its reference directory.
```

## Framework

- [FrameworkPurpose](./Framework.md#framework-purpose)
- [SourceAuthority](./Framework.md#source-authority)
- [FrameworkBoundaries](./Framework.md#framework-boundaries)
- [ProjectConfiguration](./Framework.md#project-configuration)
- [ConstructComposition](./Framework.md#construct-composition)

## Anchors

- [InstructionBehavior](./anchors/Instruction.md#instruction-behavior)
- [ProjectInstructionBehavior](./anchors/ProjectInstruction.md#project-instruction-behavior)
- [SkillBehavior](./anchors/Skill.md#skill-behavior)
- [CommandBehavior](./anchors/Command.md#command-behavior)
- [AgentBehavior](./anchors/Agent.md#agent-behavior)

## Compilation

[Compilation](./Compilation.md#compilation)

## Scope

- [InstructionMapping](./Scope.md#instruction-mapping)
- [CompiledInstructionsReference](./Scope.md#compiled-instructions-reference)
- [AnchorReferences](./Scope.md#anchor-references)

## Adapters

- description: Compile Belay constructs into project-local Claude Code artifacts.
  targetId: claude-code
  instructionFile: CLAUDE.md
  referenceRoot: .claude/reference
  documentationChecked: 2026-09-21
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  instruction:
    output: CLAUDE.md at the scope selected by InstructionMapping, or at the project root for a project instruction
    format: Markdown
    rules:
      - Combine guidance for the same scope in one file.
      - Preserve a separate compiled instruction reference beneath .claude/reference/instructions.
    loading: Ancestor guidance loads at startup; nested guidance loads when Claude reads within that subtree. Placement does not make every nested instruction part of the initial context.
  skill:
    output: .claude/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Use the same normalized name for the directory and metadata.
      - Preserve native allowed-tools and model options only when explicitly configured.
  command:
    support: translated to a manually invoked Claude skill
    output: .claude/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    invocation: /x-<name>
    rationale: Claude unifies custom commands with skills. The older commands directory remains supported, but this adapter chooses skills for new output. Do not emit both representations of one command.
  agent:
    output: .claude/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit native tool list when configured
      model: Explicit native model selector when configured
    body: Role introduction followed by prompt and serialized additional content
    rules:
      - Preserve agent identity independently of display headings.
      - Omit optional settings when absent so native defaults remain effective.
  permissions:
    description: Skill allowed-tools grants and subagent tool selection serve different purposes. Do not interpret either as a portable sandbox definition or copy it into another platform without a mapping.
  checks:
    - A command produces one x-prefixed skill with automatic invocation disabled.
    - Two constructs normalizing to the same skill identity cause a collision diagnostic.
    - Nested instructions retain their mapped scope and target-relative links.
- description: Compile Belay constructs into project-local Codex artifacts.
  targetId: codex
  instructionFile: AGENTS.md
  referenceRoot: .codex/reference
  documentationChecked: 2026-09-21
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping, or at the project root for a project instruction
    format: Markdown
    rules:
      - Diagnose a same-directory AGENTS.override.md that shadows generated guidance.
      - Account for the configured instruction byte limit.
      - Do not generate override files merely to win precedence.
    loading: Codex builds a root-to-working-directory instruction chain at run start. Descendant placement does not guarantee initial loading from a session started above it.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
  command:
    support: translated to an explicitly invoked Codex skill
    output: .agents/skills/x-<name>/SKILL.md
    policyOutput: .agents/skills/x-<name>/agents/openai.yaml
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
    policy:
      allow_implicit_invocation: false
    body: Command prompt followed by serialized additional content
    invocation: $x-<name>
    rules:
      - Nest allow_implicit_invocation under policy in the generated YAML.
      - Do not emit deprecated personal custom prompts as repository commands.
      - Do not invent a project-local .codex/commands discovery directory.
  agent:
    output: .codex/agents/<name>.toml
    format: TOML
    fields:
      name: Normalized construct name
      description: Agent description
      developer_instructions: Role introduction, prompt, and serialized additional content
    optionalFields:
      - model
      - model_reasoning_effort
      - sandbox_mode
    rules:
      - Serialize the complete instruction body as a valid TOML string.
      - Omit absent options rather than imposing model or sandbox defaults.
      - Do not translate a generic tool list into an invented tools field.
    qualification: This targets the documented standalone custom-agent format, not older role-registration layouts or every hosted Codex surface.
  permissions:
    description: Native sandbox and approval configuration govern execution. Generated guidance cannot override the active runtime's controls. Unsupported per-command tool or model settings must be diagnosed.
  checks:
    - Commands produce both the skill and its explicit-invocation policy file.
    - Agent output parses as TOML and contains the three required identity and instruction fields.
    - Shadowed or over-budget instruction output is reported before being called usable.
- description: Compile Belay constructs into project-local OpenCode artifacts.
  targetId: opencode
  instructionFile: AGENTS.md
  referenceRoot: .opencode/reference
  documentationChecked: 2026-09-21
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping, or at the project root for a project instruction
    format: Markdown
    loading: OpenCode searches local rule files upward from the working directory and prefers AGENTS.md over its CLAUDE.md fallback. Do not assume Claude's nested-loading behavior or Codex's chain.
    rules:
      - Preserve scoped output placement without claiming identical activation across tools.
      - Use explicit instructions configuration when the selected deployment needs additional files.
      - Do not load all nested instructions globally merely to make them discoverable.
    nestedActivation: Only count on what OpenCode documents for startup. Don't assume nested files get picked up, and report an error if instruction scoping is needed but can't be guaranteed.
  skill:
    output: .opencode/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Require a name of 1 to 64 lowercase alphanumeric characters with single hyphen separators.
      - Match name metadata to the containing directory.
      - Reject descriptions outside the supported 1 to 1024 character range.
      - Do not rely on unrecognized frontmatter to enforce policy.
    discovery: OpenCode also discovers the skills in .claude/skills and .agents/skills, and ignores frontmatter it doesn't recognise, like Claude's disable-model-invocation. With Claude Code or Codex enabled beside it, OpenCode writes no copy of a skill they already write there.
    discoveredCommands: OpenCode enforces skill permissions from opencode.json or opencode.jsonc, where deny hides a skill. A permission that denies the x- skills Claude Code and Codex write for commands, like "permission": {"skill": {"x-*": "deny"}}, keeps OpenCode from offering them as ordinary skills; its own x- commands are unaffected. Of several patterns that match a name, the last one listed decides.
  command:
    support: native
    output: .opencode/commands/x-<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      description: Command description
      agent: Explicit target agent when configured
      model: Explicit provider-qualified model when configured
    body: Command prompt followed by serialized additional content
    invocation: /x-<name>
    rules:
      - Derive command identity from the filename.
      - Preserve explicitly authored runtime argument placeholders.
      - Do not emit Claude-specific allowed-tools as an enforced command setting.
  agent:
    output: .opencode/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      description: Agent description
      mode: Explicit primary, subagent, or all selection
      model: Explicit provider-qualified model when configured
      permission: Explicit native permission map when configured
    body: Role introduction followed by prompt and serialized additional content
    defaultMode: subagent
    rules:
      - Derive agent identity from the filename.
      - Prefer native permission entries over the deprecated tools option.
      - Validate native options instead of copying metadata from another adapter.
  permissions:
    description: Map permissions only when their meanings are equivalent. Native allow, ask, and deny entries are not interchangeable with a prose tool list. Reject ambiguous conversions.
  checks:
    - A command keeps its x-prefixed filename and native frontmatter.
    - Agent mode is explicit in generated output.
    - A skill another enabled adapter writes where OpenCode discovers it is not written again.
    - Duplicate skills discovered through other adapters are reported.
    - A command skill OpenCode discovers is an error unless a skill permission denies it or crossDiscovery is set.
    - Required scope behavior that cannot be established for the target version is diagnosed.
- description: Compile Belay constructs into project-local Muse Code artifacts.
  targetId: muse
  instructionFile: AGENTS.md
  referenceRoot: .muse/reference
  documentationChecked: 2026-10-13
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping, or at the project root for a project instruction
    format: Markdown
    loading: Muse reads rules files from the working directory up to the workspace root, and only in a trusted workspace. It reads AGENTS.md and CLAUDE.md; when both sit in one directory, AGENTS.md takes precedence and CLAUDE.md is ignored with a warning. Descendant placement does not guarantee initial loading from a session started above it.
    rules:
      - Combine guidance for the same scope in one file.
      - Share the AGENTS.md that other tools read rather than writing a second rules file.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; Muse rejects a SKILL.md without one.
      - Do not emit allowed-tools; Muse records it as advisory metadata and enforces nothing.
    discovery: Muse discovers project skills in .agents/skills, .claude/skills and .codex/skills, in that order of priority. A skill found again in a lower-priority directory is skipped, so Muse offers one copy. With Claude Code or Codex enabled beside it, Muse writes no copy of a skill or command they already write there, and links to theirs.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    invocation: /x-<name>
    discoveredCommands: Muse honours both translations the other adapters write: Claude's disable-model-invocation and Codex's agents/openai.yaml policy with allow_implicit_invocation false. Either makes the skill user-invocable only, so a command another adapter writes keeps its activation in Muse.
  agent:
    support: unsupported
    description: Muse has no project-local agent definition file. Agent definitions come from plugins or from a per-run overlay, neither of which a build can write. An agent is not translated into a skill: Muse gets no file for it, and the build warns with unsupported-construct. Everything else, the reference tree included, is still written.
    references: A reference to an agent links to the agent another enabled adapter writes in the same project. With none, the agent is documented in the reference tree like any other referenced anchor.
  permissions:
    description: Muse's approval mode, sandbox and permission profiles govern execution. Generated guidance cannot change them, and Muse accepts no native options from Belay.
  checks:
    - A command keeps its x-prefixed name and disable-model-invocation.
    - A skill or command another enabled adapter writes where Muse discovers it is not written again.
    - Every agent is reported as unsupported, and no agent file is written.
- description: Compile Belay constructs into project-local Google Antigravity artifacts, which its CLI, agy, reads.
  targetId: antigravity
  instructionFile: AGENTS.md
  referenceRoot: .agents/reference
  documentationChecked: 2026-12-21
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  instruction:
    output: AGENTS.md at the project root for a project instruction or the root scope; a glob rule for any other scope
    format: Markdown
    loading: Antigravity reads AGENTS.md in the workspace folder and its parents up to the repository root, never in a subfolder below the workspace.
    scopedRule:
      output: .agents/rules/<scope>.md
      metadata:
        trigger: glob
        globs: The scope path followed by /**
      description: Antigravity applies a glob rule when the agent works on a matching file, so the scope holds without nested loading.
    ruleByteLimit: Antigravity reads at most 24,000 bytes of one rule file, so a larger rule is an error.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; Antigravity requires one.
    discovery: Antigravity discovers the project skills in .agents/skills, where Codex and Muse write theirs. Of tools that discover each other's skill directory, the adapter listed first writes the skills, and the other links to them.
  command:
    support: unsupported
    description: Antigravity offers every skill as a slash command that the model can also select, and its workflows are deprecated. A command keeps its activation nowhere, so Antigravity gets no file for it and the build warns with unsupported-construct. A reference to a command links to the command of another enabled adapter, or else to its reference document.
    discoveredCommands: Antigravity does not honour disable-model-invocation or the Codex policy file. The command skills Codex and Muse write in .agents/skills are an error with Antigravity enabled beside them, unless crossDiscovery is set.
  agent:
    output: .agents/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      model: Explicit inherit, flash or pro when configured
      tools: Explicit tool list when configured
      commandExecutionPolicy: Explicit off, auto, eager or sandbox when configured
    body: Role introduction followed by prompt and serialized additional content
  permissions:
    description: An agent's commandExecutionPolicy and tools are the native controls. Generated guidance cannot change the mode the CLI runs in.
  checks:
    - A scoped instruction is a glob rule over its scope, not a nested AGENTS.md.
    - A rule over 24,000 bytes is an error.
    - Every command is reported as unsupported, and no command file is written.
    - Command skills of other adapters in .agents/skills are an error unless crossDiscovery is set.
- description: Compile Belay constructs into GitHub Copilot CLI artifacts.
  targetId: copilot
  instructionFile: AGENTS.md
  referenceRoot: .github/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Copilot discovers .github/skills, .agents/skills and .claude/skills, and offers one copy of a skill that it finds again.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the project root for a project instruction or the root scope; a path instruction for any other scope
    format: Markdown
    loading: Copilot reads AGENTS.md in the working directory and its parents, never in a subfolder below it.
    scopedRule:
      output: .github/instructions/<scope>.instructions.md
      metadata:
        applyTo: The scope path followed by /**
  agent:
    output: .github/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
      model: Explicit model when configured
- description: Compile Belay constructs into Grok Build artifacts.
  targetId: grok
  instructionFile: AGENTS.md
  referenceRoot: .grok/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Grok discovers .grok/skills, .agents/skills, .claude/skills and .cursor/skills, in that order of priority, and offers one copy. It reads project skills only in a folder that the user trusts.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Grok reads each AGENTS.md and CLAUDE.md from the repository root down to the working directory at startup.
  agent:
    output: .grok/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
      model: Explicit model when configured
- description: Compile Belay constructs into Pi artifacts.
  targetId: pi
  instructionFile: AGENTS.md
  referenceRoot: .pi/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Pi discovers .pi/skills and .agents/skills, and keeps the first skill of a name.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Pi reads AGENTS.md in the working directory and its parents at startup.
  agent:
    support: unsupported
    description: Pi has no agent definition in a project.
- description: Compile Belay constructs into Factory Droid artifacts.
  targetId: droid
  instructionFile: AGENTS.md
  referenceRoot: .factory/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Droid discovers .factory/skills, .agents/skills and .agent/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Droid reads the AGENTS.md at the root at startup, and a nested one when it touches files beside it.
  agent:
    output: .factory/droids/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
      model: Explicit model when configured
- description: Compile Belay constructs into Qwen Code artifacts.
  targetId: qwen
  instructionFile: AGENTS.md
  referenceRoot: .qwen/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Qwen Code discovers .qwen/skills and .agents/skills, in that order of priority, and offers one copy.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Qwen Code reads AGENTS.md beside its own QWEN.md, so Belay writes the file that the other tools share.
  agent:
    output: .qwen/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
      model: Explicit model when configured
- description: Compile Belay constructs into Kilo Code artifacts.
  targetId: kilo
  instructionFile: AGENTS.md
  referenceRoot: .kilo/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Kilo discovers .kilo/skills, .kilocode/skills, .agents/skills and .claude/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: native
    output: .kilo/commands/x-<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      description: Command description
      agent: Explicit target agent when configured
      model: Explicit provider-qualified model when configured
    body: Command prompt followed by serialized additional content
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Kilo reads the AGENTS.md at the root at startup, and a nested one when it reads files beside it.
  discoveredCommands: Kilo does not honour the metadata of a command skill. It enforces the skill permissions of kilo.json or kilo.jsonc as OpenCode enforces its own, so a permission that denies x-* hides the command skills of other adapters.
  agent:
    output: .kilo/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      description: Agent description
      mode: Explicit primary, subagent, or all selection
      model: Explicit provider-qualified model when configured
      permission: Explicit native permission map when configured
    defaultMode: subagent
- description: Compile Belay constructs into Kimi Code artifacts.
  targetId: kimi
  instructionFile: AGENTS.md
  referenceRoot: .kimi-code/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Kimi Code discovers .kimi-code/skills and .agents/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: translated to a manually invoked skill
    output: .agents/skills/x-<name>/SKILL.md
    metadata:
      name: x- followed by the normalized construct name
      description: Command description
      disable-model-invocation: true
    body: Command prompt followed by serialized additional content
    activation: The tool honours disable-model-invocation, so only the user starts the command. It does not read the policy file of Codex.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Kimi Code reads AGENTS.md from the project root down to the working directory at startup.
  agent:
    output: .kimi-code/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
- description: Compile Belay constructs into Kiro artifacts.
  targetId: kiro
  instructionFile: AGENTS.md
  referenceRoot: .kiro/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Kiro discovers .kiro/skills and .agents/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: unsupported
    description: The model can select each skill of Kiro, so no form keeps the activation of a command.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Kiro reads AGENTS.md files, also in subdirectories.
  agent:
    output: .kiro/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      tools: Explicit tool list when configured
      model: Explicit model when configured
- description: Compile Belay constructs into Amp artifacts.
  targetId: amp
  instructionFile: AGENTS.md
  referenceRoot: .amp/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Amp discovers .agents/skills and .claude/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: unsupported
    description: The model can select each skill of Amp, and Amp has no command files, so no form keeps the activation of a command.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Amp reads AGENTS.md in the working directory and its parents at startup, and a nested one when it reads files beside it.
  agent:
    support: unsupported
    description: Amp has no agent definition in a project.
- description: Compile Belay constructs into Goose artifacts.
  targetId: goose
  instructionFile: AGENTS.md
  referenceRoot: .goose/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Goose discovers .goose/skills, .agents/skills and .claude/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: unsupported
    description: The model can select each skill of Goose, so no form keeps the activation of a command.
  instruction:
    output: AGENTS.md at the scope selected by InstructionMapping
    format: Markdown
    loading: Goose reads AGENTS.md files, also in subdirectories.
  agent:
    output: .goose/agents/<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Agent description
      model: Explicit model when configured
- description: Compile Belay constructs into Cline artifacts.
  targetId: cline
  instructionFile: AGENTS.md
  referenceRoot: .cline/reference
  documentationChecked: 2026-12-22
  requirements:
    - Consume resolved constructs after Piton imports and inheritance have been evaluated.
    - Map Instruction, Skill, Command, and Agent explicitly for the selected target.
    - Preserve the common Markdown content rules inside target-specific containers.
    - Distinguish native support from translation and unsupported behavior.
    - Fail with an actionable diagnostic when required behavior cannot be represented.
    - Apply only explicitly configured model and permission settings.
    - Keep target settings separate from extra prose properties in each construct.
    - Resolve generated Markdown links from the file containing the link.
    - Resolve BELAY_COMPILED_INSTRUCTIONS to the selected adapter's compiled instruction directory.
    - Record the target version used to validate the generated artifacts.
  paths:
    description: Adapter paths are relative to the project root (where piton.config.pi lives). Scoped instructions go through codeRoot and instructionRoot instead. Project instructions go to the project root.
    convention: Ordinary references live beneath referenceRoot. Scoped instructions live in its instructions subdirectory. These paths are Belay-owned conventions and are not platform discovery directories. Never assume automatic loading.
    collisionPolicy: Normalize names before output planning. Reject collisions unless the artifacts are deliberately shared and identical in content, reference resolution, and activation behavior.
  metadata:
    description: Platform-specific options belong to the selected adapter. How you write them is still an open decision.
    requirements:
      - Validate native options against the selected platform version.
      - Serialize YAML or TOML with a format-aware encoder.
      - Keep role, prompt, and other prose out of duplicated metadata fields.
      - Reject permission translations that would silently widen access.
  scopedRules:
    description: A tool that reads no nested instruction file, but has rules that apply to a path, gets a scoped instruction as such a rule. The instruction's scopedRule names its output and its metadata. In the output, <scope> is the scope path with each hyphen doubled and each slash as one hyphen, so no two scopes share a rule.
  unsupportedBehavior:
    description: A prompt that requests restraint is not an enforced restriction. Do not silently turn agents into skills or commands into automatic skills when that changes their intended activation.
  multipleAdapters:
    description: The tools read each other's files: most read AGENTS.md, and most discover skill directories that another adapter writes. Each adapter names the directories that its tool discovers. So with several adapters enabled, Belay plans one project that every enabled tool reads, and writes each artifact once, where the tools that need it will find it. With crossDiscovery set to separate, the trees are deployed apart instead, and each adapter writes its own complete tree. Adapters that write their skills in the same directory can't be apart, and separate with two of them enabled is an error.
    sharedReferences: The first adapter listed owns the reference tree, compiled instructions included. Every adapter's links point into it, and the others write no reference tree of their own. Where the tree links to a skill, command, or agent, it links to the owner's. With one adapter, or with crossDiscovery set to separate, each adapter owns its own.
    unsupportedConstructs: When a target has no native form for a construct, like an agent for Muse or a command for Antigravity, it writes nothing for it and the build warns. Links to that construct go to another enabled adapter's artifact for it when the project is shared, or else to its reference document.
    sharedInstructions: An instruction file that several adapters place at one path is written once, by the first of them listed, and the other tools read that file.
    discoveredSkills: An adapter whose tool also discovers another enabled adapter's skill directory writes no copy of a skill that adapter writes there, and links to that one instead. A tool that discovers no other enabled adapter's directory always writes. Of tools that discover each other's directories, those whose directory the most enabled tools discover write first, then those listed first, and every tool finds one complete copy. A tool that also honours the other adapters' command translations does the same for commands. A skill the tool discovers in more than one directory is reported, since the tool offers each copy and nothing in the project can stop it, unless the tool itself keeps only one copy.
    discoveredCommands: A command translated into a skill gets its activation from metadata or a policy file. When an enabled tool that discovers a command skill with a policy file honours only the metadata, the skill carries both. When another enabled tool also discovers that skill and does not honour that metadata or policy, the project has to hide it from that tool with a control the tool enforces, or accept the change by setting crossDiscovery to allow. Otherwise it is an error.
    requirements:
      - Check the complete output plan before writing.
      - Reject incompatible writes to a shared path, other than an instruction file placed by several adapters.
      - Write identical shared output once.
      - Report a skill a tool discovers more than once.
      - Report a command that another tool would offer as an ordinary skill, unless the project hides it or accepts the change.
  validation:
    - Verify all generated relative links point to planned outputs.
    - Pass Markdown links an author wrote in prose through as written, without verifying them; Piton has no link syntax, so they are text.
    - Verify discovery metadata and body content are emitted exactly once.
    - Verify a command retains the x- prefix after target-name normalization.
    - Verify generated filenames and serialized native metadata against the target schema.
    - Verify unsupported requested capabilities produce diagnostics before output is committed.
  discovery: Cline discovers .cline/skills, .agents/skills and .claude/skills.
  skill:
    output: .agents/skills/<name>/SKILL.md
    format: Markdown with YAML frontmatter
    metadata:
      name: Normalized construct name
      description: Description followed by Use when and useWhen
    body: Prompt followed by serialized additional content
    rules:
      - Always write a description; the tool finds a skill by it.
  command:
    support: native
    output: .cline/workflows/x-<name>.md
    format: Markdown with YAML frontmatter
    metadata:
      description: Command description
    body: Command prompt followed by serialized additional content
  instruction:
    output: AGENTS.md at the project root for a project instruction or the root scope; a path rule for any other scope
    format: Markdown
    loading: Cline reads the AGENTS.md at the workspace root only.
    scopedRule:
      output: .cline/rules/<scope>.md
      metadata:
        paths: A list with the scope path followed by /**
  agent:
    support: unsupported
    description: Cline documents no agent definition in a project.

## Guarantees

- [BuildGuarantees](./Decisions.md#build-guarantees)
- [PermissionBoundary](./Decisions.md#permission-boundary)

## Unresolved

[OpenDecisions](./Decisions.md#open-decisions)
