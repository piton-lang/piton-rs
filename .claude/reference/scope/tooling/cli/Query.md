# Query

## Description

Answers what a declaration is, without inference. It reads the compiled project and never asks a model.

## Command Name

query

## Positional Arguments

```
target: A declaration: its key (`path/File.pi#Name`), its name, or a unique part of its name.
property: Optional. One property of the declaration.
```

## Named Arguments

```
resolved: Show the resolved value of each property, after inheritance and composition.
explain: Show where each value comes from.
compiled: Show the compiled output of the declaration.
format: text, markdown or json. Text on a terminal, else markdown.
```

## Provenance

Each property is declared, inherited, composed or overridden. The answer names the declaration that gave each value, and the file and line where it did. A composed value lists each part with its origin.

## Ambiguity

A name that matches more than one declaration is not guessed. The command lists the matches with their keys and exits with an error. A key always names one declaration.

## Family

These commands share the same lookup, output forms and limits.
piton list shows declarations, filtered by keyword, path and package, with or without abstract anchors.
piton search ranks declarations by a text query over names, keys and prose. The own prose of a declaration counts more than inherited prose.
piton references is piton dependents --depth 1 under another name: the declarations that refer to a declaration directly, over all relations.
piton dependencies and piton dependents walk the dependency graph from a declaration, to a depth, over the relations that the user selects. Each result shows its depth and the path that reached it.
piton context writes one document for an agent. It starts at the targets and adds what they depend on, what depends on them, their associated source files and their recent changes, as the options select. It discloses progressively: the targets in full, then the nearest dependencies, then summaries. It never repeats what the known option names. When it reaches its byte limit, it stops at a section and lists each section that it left out. Omissions are always stated.

## Output

Each command has a byte limit or a count limit. Output that reaches the limit ends with a note that says what was left out and how to see it. Json output has the same content as the text output.
