# Chat

## Description

Piton Chat writes specifications in the terminal. It expands a simple request into a specification that is right for it, and gives the finished specification to a coding agent that the user chooses. It does not implement the specification itself. It works in a git repository, and the compiler never needs it.
It has one agent loop. Each other behaviour is in the prompt, in the design of a tool, or in a deterministic check of the harness.

## Command Name

chat

## Positional Arguments

null

## Named Arguments

```
print: Run one prompt without the interface and print the answer. `-` reads it from stdin.
model: A configured model name or a model id.
mode: The permission mode: read-only, ask, auto or full.
profile: The harness profile, built in or from the user configuration.
profiles: List the harness profiles and what each one changes.
dump-request: Print the first request body for a prompt without a request to a model. Credential values are redacted. The summary goes to stderr.
resume: Resume a session by id, by id prefix, or the last one.
force: Resume a session of another directory.
ephemeral: Do not save the session.
demo: Use the offline demo provider. Nothing goes to a model. A message that starts with !read, !run, !write or !tool calls that tool, so the interface works without a model.
approve: With print, permit the actions that would ask.
json: With print, write each event as one JSON line.
build: Print the prompt of a build, with a note if one is given. See [BuildHandoff](./BuildHandoff.md#build-handoff).
sessions: List the saved sessions of the project.
show: Print a saved session as Markdown.
```

## Workflow

[AuthoringWorkflow](./AuthoringWorkflow.md#authoring-workflow)

## Build

[BuildHandoff](./BuildHandoff.md#build-handoff)

## Interface

[ChatInterface](./ChatInterface.md#chat-interface)

## Permissions

[ChatPermissions](./ChatPermissions.md#chat-permissions)

## Providers

[ChatProviders](./ChatProviders.md#chat-providers)

## Configuration

[ChatConfiguration](./ChatConfiguration.md#chat-configuration)

## Loop

One loop. It sends the conversation, streams the answer, checks the permission of each tool call, runs the calls and adds the results. It stops when the model ends its turn or when the user interrupts. A turn has no limit of requests; the cost budget, limits.max_cost, is the only stop. Calls that only read run in parallel, up to 8. A call to an unknown tool, or with input that is not JSON, gets an error result, and the loop goes on.
The harness knows a failed call by its tool, its input, the revisions of the files that it read and the first error line of its result, without times, ids or colour codes. A second identical failure gets the recovery for a repeated failure once, with both failures. A third proposal of the same call after that note does not run: its result says so and names a different observation. After three such refusals in one context, the context ends as blocked, with the failure, and the work can resume. A change of the input, of a file it read or of the error starts the count again. A refused call, a cancelled call, a transport retry and a background job that makes progress are not failures. No other limit stops the model.

## Tools

list, search, read, outline, find_symbol, edit, run, process and recall, then load_skill when skills exist, then the Piton tools when the project has specifications, then docs, the web tools of [WebResearch](./ChatResearch.md#web-research) and the guidance tools of [InstructionLibrary](./ChatGuidance.md#instruction-library). The author has no command tool, as [AuthoringWorkflow](./AuthoringWorkflow.md#authoring-workflow) says. Each description tells the model how the tool works and when to use it. The prompt does not repeat this.
edit is the one tool that changes files. It applies a set of changes whole or not at all. It refuses to change a file that the conversation did not read, or that changed after the read. A read of a range permits an edit of that range, not a write of the whole file. The source that find_symbol returns counts as a read of those lines. The result of an edit gives the added and removed lines and the current source of each changed part. When the text to replace is not there, the answer names the place where it starts to differ and shows the current lines there, so that the next try needs no read. A text that does not match, because the harness redacted a value in the read, gets a note that says so.
run starts a command in a process group. A timeout or an interrupt stops the whole group. A command can run in the background, and process reads or stops it. The model gets a digest of long output: the error lines with some context, and the tail. recall gives the full output. After a command, files that the command changed make the earlier reads of them stale, and the next message says so.
search looks only below its path, which can be one file. When a literal pattern with alternatives has no match, search reads it as a regular expression, and the result says so.
find_symbol can return the source of a symbol and the tests that name it. list, search and find_symbol do not show files that deny_read covers, and search and find_symbol do not show the text of a sensitive file.

## Prompt

The system prompt has parts in this order: the core guidance of the role, the project card or the environment, the selected guidance with the catalogue of demand guidance, the skills, the project instructions, the instructions of .piton/chat.toml, the guidance for the model, the user instructions and the profile instructions. The guidance comes from [InstructionLibrary](./ChatGuidance.md#instruction-library). The prompt view shows each part with its source.
The project card is facts from the repository: the languages, the manifests, the top level, the entry points and the declared commands. It holds no secrets. The date, the git branch and the git status go in a note in the first message, so the prompt stays the same and the provider can cache it.
AGENTS.md, CLAUDE.md and .piton/chat.md at the root go in the prompt. The same text in two files goes in one time. An instruction file in a subdirectory goes with the first result there, one time.
Before a user message goes to the model, the harness searches for the names in it: paths, files with line numbers and identifiers. It adds the definitions and landmarks that it finds as candidates. The model must still read them. A landmark is a comment of the form `piton: X.Y` that links code to a Piton declaration.
The prompt lists at most 12 skills with their descriptions, and [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) has each one. A skill loads when the model asks for it or when the selection chooses it. A change of mode becomes a note in the next user message.

## Context

Each tool result has an id such as r4. A result that shows a later revision of a file supersedes the earlier results of that file, and its text says which ones. A result of the same revision supersedes nothing. When superseded results grow past limits.prune_superseded tokens, they become stubs.
After a compaction the next request holds the resume recovery once: the current task, the last decisive result and the next unresolved step. Guidance that expired before the compaction stays out of the summary.
Compaction reduces one conversation; [ContextRenewal](./ChatContext.md#context-renewal) replaces it when that serves the work better. Compaction starts at a high-water mark, the threshold of [ContextRenewal.budgets](./ChatContext.md#budgets), and works down to a low-water mark, the working size or half of the threshold where that is lower. The trigger takes the larger of the count that the provider reported and the local estimate; the report compares the local estimate before and after, so both sides use one estimator. The unit is an exchange, a call and its result, not a turn of the user, so a long autonomous turn compacts too. The recent exchanges stay as they are. Older material goes from the cheapest step to the deepest until the low-water mark: superseded results; older reasoning that the protocol lets leave, whole; the guidance of earlier requests; the large arguments of older calls, such as scripts and the text of written files; older large results; then a summary of the older exchanges, which folds in an earlier summary. A call and its result always stay together. The summary marks what the assistant said as its claims, not as facts. Session notes do not go in it. Compaction asks no model, so it is deterministic. The recall tool returns the full text of a stubbed result by its id, as it was when that call ran, with the arguments of the call when a compaction replaced them; a resumed session keeps that.
A compaction that leaves less than a tenth of the threshold as room records why: what is protected and how large it is. It does not run again until the context grows by a tenth of the threshold. The hard limit, the window less the output reserve and a margin, forces a deep compaction that keeps only the last exchange, also after an ineffective one. The transcript reports a compaction that reclaimed a twentieth of the threshold or more, or one that could not reclaim enough, with what it replaced; it does not repeat a compaction that changed nothing. The context view shows the local estimate and the largest parts of the conversation.

## Usage

Each request records its input, output, cache read, cache write and reasoning tokens as the provider reports them, its time to the first event, its duration and its outcome. A count that the provider did not report is an estimate and is marked so. A model without a price has an unknown cost, never a cost of zero, and the total then says how many requests have an unknown cost. Web searches are counted apart, with their estimated cost. The usage view and the exit report break the requests, tokens, cached input, time and cost down by the steps of the harness and the agent.

## Sessions

A session is a JSON Lines file below `~/.local/share/piton/chat`, or PITON_CHAT_DATA, in a directory for each project. Only its user can read it. It holds the messages, the tool results, the usage, the compactions, the manifest and the title, and never a credential. A damaged line is skipped when the session loads. There is no database. One instance at a time writes a session: a second instance that resumes it is refused, and the message says so.
The file grows with the new work, not with the size of the context.
A resumed session keeps the result ids. It trusts a read only when the file has the same revision now. Else the read is stale, and the first message says which files changed. The session browser lists the sessions of the project first, then those of other projects. It can rename a session and delete one after a confirmation. It opens at once and fills as the sessions are read, also with files of many gigabytes. No list, search or resume holds a whole file in memory.

## Logging

`log_requests` in the user configuration writes each request body to a local directory, with credential values redacted. Nothing is logged without it.
