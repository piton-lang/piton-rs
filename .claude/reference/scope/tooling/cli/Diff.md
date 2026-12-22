# Diff

## Description

Compares two states of a specification by structure, not by text. A state is the working tree, a git revision, a directory or the baseline.

## Command Name

diff

## Positional Arguments

```
from: A git revision, a directory, or `baseline`. The default is the last committed state (see start).
to: A git revision or a directory. The default is the working tree.
```

## Named Arguments

```
no-impact: Do not explain the impact of each change.
detail: The amount of detail of each change.
format: text, markdown or json.
```

## Start

The default state to compare from is HEAD. Without a commit that holds the project, it is the baseline, and without a baseline an empty specification, so each declaration is new. The command thus works with no git repository. A revision that the user names must exist.

## Revisions

A revision is read with git archive into a temporary directory. The command never checks out a revision and never changes the working tree, the index or the branch.

## Changes

Each declaration is added, removed or modified. A modified declaration lists each property that changed, with its value before and after. A change that only moves text, or that only formats it, is not a change.

## Impact

For each change, the command lists the declarations that depend on the changed one, with the relation and the path. Impact is a fact of the graph. It is not a judgement of how much the change matters. Without a change, the report has no impact section.

## Fingerprints

Each declaration has a fingerprint: a hash of its canonical resolved form. Formatting and the order of imports do not change it. A change to an inherited value changes the fingerprint of each heir.

# Baseline

## Description

The record of which declarations the code implements. It is `.piton/baseline.json`, which git tracks. Piton Chat starts it and keeps it, see [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle). The compiler works the same without it, and no command of the compiler makes it without a request. A declaration in it is implemented in a form, outstanding, or unconfirmed: tracked with no claim either way. Its commands are piton baseline init, status, outstanding and acknowledge. The top-level piton status, piton outstanding and piton acknowledge are accepted for compatibility, with the same behaviour and exit status, and the help does not list them.

## Command Name

baseline

## Positional Arguments

null

## Named Arguments

null

## Init

piton baseline init starts the record. `--include` and `--exclude` select the tracked keys by prefix or by keyword. Without `--acknowledge-all`, all tracked declarations start as outstanding.

## Status

piton baseline status counts the tracked declarations that are current, changed, new, removed and unconfirmed. piton baseline outstanding lists each declaration that changed since its acknowledgement, with the structural diff from the acknowledged snapshot to now. An error of the specification shows first, in each format, and the exit status is then 1.

## Reachability

The record keeps whether the entry point reached a declaration when it was acknowledged. A declaration that it reached then and does not reach now is listed apart, and the record does not match the specification. A declaration that was never reached, such as an independent root, is no problem.

## Damage

A missing record, a record that cannot be read, a malformed one and one of another version are four states. Only the first means that the project has none. The others are errors that name the file and the recovery, and no command writes over it.

## Acknowledge

piton baseline acknowledge records that the code now implements some declarations. It can acknowledge one declaration, some, or all with `--all`. With `--expect`, it refuses when the fingerprint of the declaration is not the one that the user saw, because the declaration changed after the user looked. It checks all targets before it writes, so a refusal changes nothing. A removed declaration is acknowledged by its removal from the record. It refuses while the specification has an error, also with `--all` and through [Mcp](./Mcp.md#mcp).

## Limits

Nothing acknowledges by itself. An edit, a build or an agent turn never does. An acknowledgement is a statement of a person or an agent. It is not proof that the code is correct.
