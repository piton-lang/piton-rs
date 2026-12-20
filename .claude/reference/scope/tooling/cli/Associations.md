# Associations

## Description

Connects declarations to source files through properties that a specification already writes. It adds no syntax.

## Command Name

associations

## Positional Arguments

```
target: Optional. A declaration whose associated files to show.
```

## Named Arguments

```
file: Show the declarations that name this file.
format: text, markdown or json.
```

## Properties

The properties are implementation, verification and documentation. A value is a path relative to the project root, a list of paths, or a path with `#symbol`. A file can belong to many declarations, and a declaration can name many files.

## Navigation

From a declaration to its files, and from a file to its declarations. The language server shows the associated files in the hover of an anchor, and offers both directions as custom requests.

## Problems

A named file that does not exist, and a symbol that the file does not declare, are warnings with the code invalid-association. The check and the language server report them where the property is.

## Explicit

Only these properties make an association. A match of names between a declaration and a file is a suggestion, and output marks it as heuristic. It never counts as an association.

# Source

## Description

Source navigation that needs no Piton project. It indexes Rust, TypeScript, JavaScript, Python and Go by lexical structure: it knows comments, strings and nesting, so a name in a comment or a string is not a symbol. It is not a compiler, and a reference can be a name that only looks like a call.
outline lists the symbols of a file. symbol shows the source of one symbol. find finds symbols by name. refs lists the places that call or mention a name. tests lists the tests that name a symbol. search finds text and respects .gitignore.

## Command Name

source

## Positional Arguments

```
action: outline, symbol, find, refs, tests or search.
arguments: The path, the name or the text of the action.
```

## Named Arguments

```
limit: The most results to show.
```
