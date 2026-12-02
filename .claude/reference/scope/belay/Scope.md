# Instruction Mapping

## Description

The instruction tree approximately mirrors the application source tree. Scoped instructions attach to the closest existing implementation scope. A project instruction does not map: it goes to the project root, as [ProjectInstructionBehavior](./anchors/ProjectInstruction.md#project-instruction-behavior) says.

## Requirements

- Determine an instruction's relative directory beneath instructionRoot.
- Resolve that relative directory beneath codeRoot.
- Place scoped guidance there when the corresponding directory exists.
- Otherwise walk upward to the nearest existing corresponding directory.
- Stop fallback at codeRoot.
- Combine all instructions resolving to the same destination scope.
- Preserve the original relative structure in the compiled instruction tree.

## Examples

### Matching Directory

```
source: spec/instructions/components/button/Button.pi
existingScope: src/components/button
genericOutput: src/components/button/AGENTS.md
```

### Shared Directory

#### Sources

- spec/instructions/components/input/Input.pi
- spec/instructions/components/input/InputDesign.pi

#### Existing Scope

src/components/input

#### Generic Output

src/components/input/AGENTS.md

### Missing Directory

```
source: spec/instructions/components/nonexistent/Component.pi
existingScope: src/components
genericOutput: src/components/AGENTS.md
```

## Qualification

AGENTS.md illustrates generic placement. Each adapter selects its supported filename. Fallback changes scoped placement, not the original location preserved in the compiled instruction tree.

# Compiled Instructions Reference

## Description

The special export BELAY_COMPILED_INSTRUCTIONS points at the compiled instruction tree for the current adapter. Not to be confused with BELAY_INSTRUCTION_ROOT, which is where the instruction sources live.

## Requirements

- Make BELAY_COMPILED_INSTRUCTIONS available as an explicit import from Belay.
- Resolve it during compilation rather than at agent runtime.
- Resolve its path relative to the generated file containing its use.
- Resolve it separately for each adapter and output location.

## Documented Claude Location

.claude/reference/instructions

# Anchor References

## Description

A reference connects generated guidance to another anchor's compiled representation without embedding all of its content at the use site.

## Requirements

- Serialize reached, referenced anchors into the target's reference directory.
- Preserve their relative source structure in that directory.
- Render referential interpolation as a Markdown link to the compiled artifact.
- Keep referential links distinct from inline value serialization.
- Do not replace lazy Markdown links with Claude-specific eager import syntax.
- Link a reference to a construct to the construct's own output, like its SKILL.md, and don't copy it into the reference directory.

## Representation

Belay uses the Markdown renderer's references: a relative link from the generated file to wherever the other anchor was compiled.
