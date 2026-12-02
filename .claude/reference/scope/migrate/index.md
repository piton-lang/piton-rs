# Migration

## Description

The migrate plugin, bundled with the compiler, notices projects written for an older Piton and offers to bring them up to date. It is a plugin, described in [Plugins](../plugins/index.md#plugins), that inspects every project before a command runs, and adds `piton migrate`.
Its source is in the compiler's repository at plugins/migrate: its declaration in plugin.pi and its code in src. It has no Piton files of its own.

## Migrations

- [FrameworksToPlugins](./index.md#frameworks-to-plugins)
- [VendoredKeywords](./index.md#vendored-keywords)
- [ShapeToInstruction](./index.md#shape-to-instruction)

## Command

[MigrateCommand](./index.md#migrate-command)

## Capabilities

It may read files in the project, and propose edits to piton.config.pi and the project's .pi files, which are the only files a migration changes. It runs no programs and writes nothing itself.

## Adding

A migration recognises one old way of writing a project, from the project's files as they are, without compiling them, and gives the whole new contents of each file it changes. When Piton changes in a way that breaks existing projects, the change comes with a migration. When two migrations change one file, the later one starts from the contents the earlier one gave, so its edit holds both changes.

# Frameworks To Plugins

## Description

A configuration that lists its frameworks under frameworks, which is now an error, lists them under plugins instead: a framework is a plugin.

## Detects

A key named frameworks in the piton-config anchor of piton.config.pi.

## Edit

When the configuration has no plugins key, the frameworks key is renamed plugins, and its items stay as they are. When it has both, the frameworks items move to the end of the plugins list, and the frameworks key goes. Either key can hold its items as a block or as an inline list; an inline plugins list becomes a block, so the moved items can follow its own. Every configuration that has a frameworks key gets this edit, so none is left to change by hand.

# Vendored Keywords

## Description

A skill or an agent that a vendored file supplies whole, declared with skill or agent, which no longer compiles, is declared with vendored-skill or vendored-agent instead. The keyword decides which properties the compiler requires: a skill needs useWhen and an agent needs role, and their vendored forms need neither.

## Detects

In each .pi file below the source root, a declaration that starts with skill or agent at the start of a line, with or without export. A skill is vendored when a folder that its files names, inline or for any target, holds a SKILL.md. An agent is vendored when it has a file that is not null. Files below a tethers directory are left out: an installed package is changed in its own project.

## Edit

The keyword of each such declaration becomes vendored-skill or vendored-agent, and the rest of the line stays as it is. A skill whose folder has no SKILL.md stays a skill.

# Shape To Instruction

## Description

Belay named its instruction settings and special imports with shape. It now names them with instruction, after the instruction keyword: shapeRoot is instructionRoot, BELAY_SHAPE_ROOT is BELAY_INSTRUCTION_ROOT, and BELAY_COMPILED_SHAPE is BELAY_COMPILED_INSTRUCTIONS. The old names no longer compile.

## Detects

In piton.config.pi and each .pi file below the source root, a shapeRoot key directly in a Belay settings anchor, declared with belay-config or extending BelayConfig, and an old name in an import or export from @piton/belay. Files below a tethers directory are left out.

## Edit

The shapeRoot key becomes instructionRoot, and its value stays. Each old name in an import or export from @piton/belay gets its new name. When the import gives no alias, the file binds the old name, so each use of it in an expression in braces gets the new name too. An alias stays, as do its uses, because the file names it. Prose outside braces stays as it is. The migration moves no directory: a project that calls its instruction directory shape keeps that name.

# Migrate Command

## Command Name

migrate

## Description

Applies every migration the project needs, without asking, since running it is the asking, and reports each file changed. A project that needs none is said to be up to date.

## Named Arguments

```
check: Change nothing, and fail when the project needs a migration, naming each one, for CI.
```

## Exit Code

```
success: 0
outOfDate: 1, with --check, when a migration is needed
```
