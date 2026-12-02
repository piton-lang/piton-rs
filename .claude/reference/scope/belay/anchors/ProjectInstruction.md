# Project Instruction Behavior

## Description

A project instruction supplies guidance for the whole project. It is an instruction, declared with project-instruction, that goes to the instruction file at the project root, where piton.config.pi lives: CLAUDE.md for Claude Code, and AGENTS.md for Codex, OpenCode and Muse. Its keyword gives its place, so it can live anywhere beneath the source root, and needs no instructionRoot. Every tool loads the file at the project root when it starts there.

## Requirements

- Extend Instruction, so a project instruction is an instruction for each rule that names instructions.
- Place it in the target's instruction file at the project root, whatever its location in the source, and whether or not instructionRoot is configured.
- Never place it by instructionRoot, also when it lives beneath instructionRoot.
- Combine all project instructions into that one file per target, under a heading for each.
- When codeRoot is the project root, scoped instructions can also resolve to that file. Combine them into it, with the project instructions first.
- Write a shared instruction file, like AGENTS.md, once, by the first adapter listed that places it, as for every instruction.
- Preserve it in the reference tree, at the place of its module.
- Never overwrite an instruction file at the project root that no earlier build generated.

## Example

```piton
use @piton/belay

export project-instruction Repository:
    description: Guidance for all work in this repository.
    prompt: Run the tests before each commit.
```
With the Claude Code and Codex adapters, this compiles to CLAUDE.md and AGENTS.md at the project root, each with the heading Repository.
