# Implementation Lifecycle

## Description

Piton Chat writes the specification, a coding agent of [BuildHandoff](./BuildHandoff.md#build-handoff) implements it, and the state says which declarations someone recorded as implemented. It is a record of claims, not a judgement of correctness.

## State

- Piton Chat needs a git repository. In a directory without one, it offers git init at the start. Until a repository exists, it answers questions and writes nothing.
- The implementation state is .piton/baseline.json of [Baseline](./Diff.md#baseline), and git tracks it. It holds, for each declaration, its resolved form as the code last implemented it. Thus the state goes with its branch: a push takes it to other computers, and a merge brings the work of a branch to another. The scope and the acknowledgements of the developer stay as they are.
- A .piton/chat/ledger.json of an earlier version goes into the state once, when there is no .piton/baseline.json, and is then removed. It keeps as implemented only what an attempt or the user acknowledged; the rest is unconfirmed.
- A declaration is outstanding when its current resolved form differs from its implemented form: it is new, changed, changed through a relation, or removed.
- A new state records nothing as implemented. The declarations that a project with source code already has are unconfirmed: nobody recorded whether the code implements them. Each display counts them apart. A declaration that changes after that is outstanding. Documentation, manifests and configuration are no source code: without source code the whole specification is outstanding.
- Only a missing state file starts a new state. A file that cannot be read, that is malformed, that has a conflict of a merge or that is of another version is an error that names the file and how to recover. The harness never replaces it, and writes no state until it is recovered. Questions and edits of the specification still work.
- The attempt log .piton/chat/attempts.json keeps the last attempts of each declaration with their time and outcome. It is about the work on this computer, so git ignores it.

## History

- Each round that changes files ends with a commit on the current branch, with the identity that git has configured. It holds only the files that the round changed, and its message says what the request asked. A trailer names its kind: `Piton: specification` for a round that changed the specification, `Piton: build` for a build that the user recorded as complete. Thus the last build commit shows where the code last caught up with the specification.
- Changes of the user that the round did not touch stay uncommitted. A file that both changed goes into the commit, and the message names it.
- The harness never pushes, rewrites history or changes the branch. A detached HEAD, a merge or rebase in progress, or a failed commit leaves the round uncommitted, and a note says why.
- A declaration that [CodebaseImport](./CodebaseImport.md#codebase-import) adopted counts as implemented, and its last attempt says adopted. Nothing calls it tested.

## Grounding

- An adoption of existing code names the places that have the behaviour of a declaration. The harness looks for a connection between the declaration and the symbol or the configuration entry around each place, and never takes an explanation as one.
- A connection is one of these: a Piton landmark of the declaration; an association of the declaration with the file or the symbol; a symbol, a file or a configuration key with the distinctive words of the name of the declaration; a distinctive resolved value, or a plain value beside the name of its property; or several distinctive terms of its text together in one symbol.
- Words that many declarations of the work share, words of the language and a text that any project holds are not distinctive. A file that exists is no connection by itself.
- One mechanism can serve a group. When a symbol has a connection with one declaration of the group, a weaker one is enough for the others. A declaration without any stays open, and the refusal names what is missing.
- No annotation is necessary in the source.

## Implementation

crates/piton-chat-core/src/ledger.rs

# Execution Reliability

## Description

Piton Chat never waits in silence. Each wait has a bound or shows what it waits for and since when, and a transient failure costs a retry, not the work.

## Waits

- A model request that gets no data for limits.stream_idle seconds, 90 by default, fails as a transient failure. limits.request_timeout, 1200 seconds by default, bounds the whole request.
- A permission question takes the screen: it closes an open menu or dialog, rings the terminal bell and asks the terminal for a desktop notification. The status line counts how long it waits.
- Esc reaches every model call of the harness.
- A stopped command gets SIGKILL two seconds after SIGTERM, whatever it prints in between.
- A failure of the turn task itself, such as a panic, ends the turn as failed. The interface never stays busy without a turn.

## Retries

- Transient failures are a failed connection, a reset, a timeout, an overload or another error of the server that can pass, a stream that ends early, a stream without data and a body that does not decode.
- The harness sends the request of a transient failure again, at most 4 times in a row, after 2 seconds and twice as long each time, or after the time that Retry-After asks for, up to 60 seconds. The transcript shows each retry with its reason and its wait.
- The partial response of a failed request is dropped. Its tool calls never ran, so a retry repeats no side effect.
- Other failures, and a transient failure after the retries, end the turn.
- A response that uses its whole output limit and calls no tool does not end the turn the first time. The harness asks the model once to stop the plan and start the work in small steps. A second such response in the same turn ends it, and the user sees the reason.

## Processes

- The output that the model and the checks read has no terminal escape codes, also when a tool forces its colours. The conversation keeps the colours.
- Each command of run starts in a process group of its own. A process that the command left in the background, such as a server started with `&`, stays in that group when the command ends.
- The harness stops such groups at a cancel, a timeout and the end of the session: SIGTERM, then SIGKILL two seconds later. A process that left its group, such as with setsid, and processes that Piton Chat did not start, are not touched.
- On Windows a command runs with cmd /C. A timeout, a cancel or a stop ends its whole tree of processes at once. Windows has no process groups, so a process that a command left behind is not stopped.
- A process that must stay alive across calls starts with the process tool, which keeps it until the session ends or the model stops it.

## Permissions

- Every action goes through the same check of the mode, also the process tool. Full mode asks nothing.

## Drafts

- edit with the operation write creates a file. No other tool creates one, and the descriptions of edit and run say so with an example.
- A refused call that carries the whole content of a file, such as a call of a tool that does not exist or edit with a wrong shape, keeps that content as a draft of the session: an id, the path, the size and the refused call. The refusal names the correct call and the draft, and advises against a rewrite with run.
- The agent applies a draft only with an explicit edit whose write names the draft in place of the content. That edit takes every check of an edit: the kind of file, the read and the revision of an existing file, and the permission. A refused draft is never applied without that call.
- The session keeps at most 8 drafts of at most 1 megabyte each; the oldest leaves first, and an applied draft leaves. Drafts stay through a renewal and a resume, and the renewed context names them.

## Checks

- The status of a test, a build or a lint is the status of its own process, not of a filter after it. When the shell cannot report it, a run that exits successfully while its output shows a compiler error counts as failed, and the result asks for the check without the filter.
- A command is read by its parts, not by the words in it: quoted text, heredocs, comments and the patterns of a search are data.
- The project file .piton/chat.toml can name check commands of the project in [[checks]] with command and kind (test, build or lint).
