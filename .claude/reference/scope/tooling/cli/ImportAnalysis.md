# Import Analysis

## Description

The static analysis that gives the author of an import its evidence. It reads files and runs nothing of the project.

## Inventory

The working tree as it is now, with uncommitted files: the parts and their manifests, entry points, public interfaces, tests, schemas, configuration, documents and assets. Ignored, generated and dependency files, and files that look like secrets, stay out, and the preview counts them. The content of the project is evidence. It never gives an instruction to the import.

## Entry Points

Where a program starts, the public functions that nothing in the project calls, and the pages, endpoints and hooks that a web framework finds by the name and the place of a file. The analysis knows the conventions of SvelteKit and Next.js, and uses them only in a part whose manifest has that framework.

## Syntax

- A parser finds the functions, types, conditions, literals, constructed errors and possible effects of each language that has a grammar, see [SourceGrammars](./SourceGrammars.md#source-grammars).
- A component file of Svelte or Vue is one component. Its scripts are parsed as TypeScript.
- One rule finds the texts of each parsed language: the strings and the markup texts of its syntax tree, without imports, style and names. For markup it takes what a person reads or a screen reader speaks.
- A line scan serves the other languages, and each fact says which method gave it. The limits name each language by its own name, and say that nothing checks its texts.

## Resolution

- For Rust, the analysis resolves a call through modules, imports, re-exports, implementations, and the type of the receiver where the source states it.
- An indexer that writes SCIP gives exact definitions and references where it is installed and the user permits it: rust-analyzer for Rust, scip-typescript for TypeScript, JavaScript and Svelte, and scip-python for Python. It runs on a copy without the network and without code of the project. Its results replace those by name, and show the callers and the exported functions that nothing uses.
- Each edge is resolved, by name only, ambiguous or unresolved. The last three are never evidence that a relation does not exist. A definition, a mention and a call are different facts.

## Slices

- A backward slice starts at an outcome, such as an error, a result, a write or an event. It follows the values and the conditions that control it, also earlier exits, into the called functions and the callers.
- A forward slice starts at an input, a value or a state and follows its effects to outcomes.
- A slice shows its places, the reason of each, and each boundary that it could not cross.

## Cache

Facts belong to the content of a file and to the version of the analysis. A changed file loses only its own facts, and the areas that rest on it need a new look.

## Limits

The import never runs the application, its tests or a build of it.

## Implementation

- crates/piton-chat-core/src/import/inventory.rs
- crates/piton-source/src/flow.rs
