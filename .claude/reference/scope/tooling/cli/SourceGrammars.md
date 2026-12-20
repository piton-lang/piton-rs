# Source Grammars

## Description

How Piton Chat gets a parser for a language of a project. The parsers are tree-sitter grammars, and a new language needs no new version of Piton.

## Built In

Rust, TypeScript, JavaScript, Python and Go are part of Piton. So are the grammars for Svelte and for HTML, and the one for HTML also reads Vue.

## Download

- A catalogue in Piton names more grammars: for each the language, its file extensions, the address of a fixed version, the checksum, and the queries for definitions and calls.
- Piton downloads a grammar only after the user agrees, and names the language and the site before. The preview of an import offers the grammars that the project needs, and the author can ask for them in the conversation.
- A download whose checksum differs is deleted and reported.
- The grammars are in the data directory of the user and serve each project. The user can add a directory there with a grammar that the catalogue does not have.

## Isolation

An added grammar is WebAssembly and runs without access to files, the network or other programs. Native grammar code is never downloaded or loaded.

## Absence

Without a grammar, or when one does not load, the line scan of [ImportAnalysis](./ImportAnalysis.md#import-analysis) serves the language, and the limits say so. No work stops for a grammar.

## Implementation

crates/piton-source/src/grammars.rs
