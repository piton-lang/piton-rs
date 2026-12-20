# Mcp

## Description

Serves the Piton tools to an agent over the Model Context Protocol on stdio. The tools are the same functions as the commands, so an agent and a person get the same answers.

## Command Name

mcp

## Positional Arguments

null

## Named Arguments

```
allow-writes: Also offer the tool that acknowledges work in the baseline.
```

## Tools

piton_search, piton_list, piton_query, piton_relations, piton_context, piton_diff, piton_check, piton_associations and piton_outstanding are read-only, and each says so in its annotations. piton_acknowledge changes the baseline. The server offers it only with `--allow-writes`. piton_check gives the errors that [Check](./Check.md#check) reports for the project.
