# Context Renewal

## Description

The provider conversation is a detail of the harness. One Piton session can run for days; the conversations that serve it end and start again while the work goes on. Durable intent is in the specification, current reality is in the code, continuity is in the operation memory, and the model gets the context that the current problem needs.

## Lifecycle

- session: the developer's Piton Chat session and its file. It continues across conversations, operations and resumes.
- operation: one user message with its handoffs, reviews and corrections. Its budget, accounting, permissions, brief and cancellation hold for all its conversations.
- objective: a coherent part of the work, the changed and governing declarations below one top-level declaration of the specification. Related objectives of one handoff stay together.
- conversation: the messages that go to one provider for one context (author, implementer or reviewer). Renewal ends it and starts another within the same context.
- request: one call of the provider, assembled from the conversation.

## Budgets

- The window of the model is a hard limit, not the operating size. The hard limit is the window less the output reserve and a margin.
- The compaction threshold follows the model that runs: it is limits.compact_at of its window, 0.75 by default. Another model changes it at once. limits.compact_tokens can put a lower limit in tokens on it, and has none by default.
- The working size is the desired size of a request, half of the threshold by default. limits.working_tokens can set it in tokens. Compaction works down to it, or to half of the threshold where that is lower, and renewal builds a context well below it.
- Selected guidance and the specification of a task do not grow with a large window: their shares count from a working size of at most 64000 tokens, unless the user sets one.
- A small task stays small: nothing here adds a model call, a memory step or a summary to a request that stays below the working size.

## Window

- The provider says how much the model holds, because a server can give a model less than it was made for. The harness asks in the background with the first message, and again after a change of the model. The question costs nothing, sends no text of the user and goes only to the provider of the model.
- The model list of the provider comes first. A provider without a key, such as a local server, can also say it in its own way: the size of the loaded model in Ollama, LM Studio and llama.cpp. A model that is not loaded yet is asked about again with the next message.
- A window that the user wrote for the model wins, and is not asked for. An unknown one counts as 128000 tokens.
- The output reserve is at most a quarter of the window.
- When the window is too small for the work, the user reads its size and what can enlarge it.

## Protocols

- Each provider protocol declares what the history must keep exactly. DeepSeek with tools needs the reasoning_content of each assistant message that stays in the history. Anthropic needs the signed thinking of the open tool exchange unchanged; older signed or redacted thinking may leave whole, never in part. The Responses API and a signed call of Gemini need the same for their encrypted reasoning and signatures. Other OpenAI-compatible providers that define the field get unsigned reasoning back as DeepSeek does, because they can serve the same models.
- The harness never writes a placeholder in a provider field, never edits signed or opaque content, and never sends reasoning that a model did not write.
- When the history that a provider requires keeps a compaction from reaching the working size, the harness renews the conversation.

## Memory

- Each operation has a compact memory, apart from the conversation. It records the objective, the governing declarations with their fingerprints, progress, discoveries, failed approaches and the next step. Its other parts come from the records of the harness when it
- renders: changed files with their revisions, the latest run of
- each check, recent failures with their diagnostics, unresolved review findings and the patterns of the progress monitor.
- The note tool records an engineering conclusion: a discovery, a failed approach with its cause, or the next step. A note with the same subject replaces the earlier one. The memory keeps at most 12 discoveries, 8 failed approaches and one next step; the oldest leaves first.
- A note is the agent's account, and the memory marks it so; only harness records are facts. A claim of the model never makes work complete.
- A note names the files and declarations that it rests on, with their revisions. When one changes, the note shows as out of date, and it leaves at the next renewal.
- The memory never holds requirements. A change of durable intent goes through the specification. It never holds reasoning.
- The session records each change of the memory, and a resume restores it.
- The memory keeps the operational state of the implementation too, so that an interruption, a restart or a resume does not lose it: the objective and the declarations still open, the last useful action, the unresolved build failures with their diagnostics, the patterns of the progress monitor in words, the launch and capture commands that worked, the last capture, and the environment facts that they rest on. Drafts are kept on their own. The state keeps at most 3 failures, 6 patterns and 3 other commands, with short texts.
- Each part names what it rests on: the files with their revisions, the declarations with their fingerprints, the dependency lock file and the display facts. A part whose basis changed shows as out of date with the cause, or leaves: a failure stays marked until a check runs again, a pattern of earlier work leaves when its declarations changed, and commands leave when the environment changed. The level of the monitor is never kept: new work starts at the first level.
- A command is kept without values that look secret: an assignment of a variable whose name suggests a key, a token, a password or a secret, and long opaque values, become `<hidden>`. The environment facts name the display and the tools, never values of other variables. The harness never runs a kept command; it shows it.
- The next handoff after a resume gets the state that still holds as facts, apart from its task.

## Specification

- The implementation task holds the summary of the change, the governing declarations, and the resolved text of the declarations of the work within a share of the working size. The other declarations of the work are listed by name with their status, and piton_context and piton_query give their text.
- A large change renders its declaration differences briefly when the full differences would pass that share.
- The text of a large work is a selection, not a prefix. It holds whole declarations in this order while the share has room: the declarations of the constraints, the current objective, and what the objective extends and references. An index names each declaration that is not shown, with its summary, and piton_context gives its text.
- No constraint pushes another one out: each declaration of a constraint gets at most an equal part of half the share, and a longer one is cut with the query that gives the rest.
- A renewal compiles the specification again and selects again for the objective at that time. A declaration that changed since the handoff is named as changed, and its current text replaces the earlier assumptions about it.
- The fingerprints of the governing declarations always identify the revision of the specification that governs the work.

## Objectives

- The objective of an implementation is the group of its declarations below one top-level declaration. The current objective is the one that the implementer named last with its note, else the group that most of the recent work touched: landmarks, the names and the specification files that it read, and the files that it changed or whose diagnostics it got. Without such evidence the objective is not known, and the context says so and shows the overview. The first group is never a default.
- The harness never makes one model call, agent or task per declaration, and adds no planning call.

## Policy

- Renewal happens at a boundary, never by a count of calls:
  - pressure: the context passed the compaction threshold, and the reductions of a compaction short of a summary would not reach the working size, such as when required reasoning or old attempts fill the history;
  - hard limit: a deep compaction left the request above the hard limit;
  - transition: the work moved to another objective, or a correction after a review or a repair starts, while the history is larger than the working size;
  - resume: a resumed conversation is larger than the working size;
  - monitor: the third intervention of the progress monitor, while the history holds the attempts that repeat;
  - request: /renew.
- No automatic renewal happens while the history is below the working size, or again before the context has grown by half of the working size since the last renewal. A transition renews at most once for each objective.
- Compaction remains for ordinary reduction within one conversation: superseded and large results, expired guidance and large arguments. Its summary step is the fallback when a renewal fails. When renewal is due, compaction does not run first; neither mechanism starts the other.

## Safety

- A renewal happens only before a request, after each call of the last response has its result. Held results, the brief, permissions, pending notes, skipped activities and unanswered questions stay.
- The result store and its ids continue, so recall still works, and no result goes back to the model as new.
- Reads of the earlier conversation no longer authorize an edit: an edit after a renewal needs a new read.
- A renewal that fails leaves the conversation as it was and records why.

## Continuation

- The renewed implementer context continues the work, not a new investigation. From the records of the harness it holds: the project (its languages, manifests, entry points and top-level directories, read again at the renewal), the last useful action, the active error with its diagnostic, the drafts, the signatures of the changed files at their current revisions, and the launch and capture commands that worked.
- The next step is apart from these observations and is marked as advice. When the checks passed after the last change, it does not say that the work is done: it names what decides, from the objective, the brief and the records. Requested behaviour that is still missing or defective, a known defect, or a concrete visual or interaction improvement that the request or its quality priority asks for is a reason to go on. A request to iterate and refine favours going on while each step improves the result; a request for speed favours finishing once the scope works. When the scope is complete and what remains is speculative refinement, repeated investigation or unrelated work, it advises to finish.
- The context never authorizes an edit: an edit still needs a new read of the file.

## Roles

- author: the requests of the user word for word (the latest in full, earlier ones shortened), the outcomes of the handoffs, the author's memory and the last reply of the author.
- implementer: the focused task, the operation memory and the next step, never the conversation of the author.
- reviewer: the review packet as the round rendered it, and only its own notes. The implementer's notes never reach it as facts.

## Growth

- The large text arguments of a finished call, such as a written file, a script or a heredoc, become a reference in the conversation where the protocol permits it; the file and recall keep them.
- A read of a range that the context already holds, at the same revision and not replaced, returns a short reference to that result.
- Activity guidance that left the context and came again once, as the lifetime of guidance permits, comes again only when its match changed. Otherwise one line names it, and guidance_query gives its text. The instructions of the role are not affected.
- A pruning of superseded results that reclaimed nothing does not run again until the superseded results change. The compaction at the threshold and at the hard limit stays.

## Interface

- A renewal that the transcript shows is one line, such as "Refreshed working context · 248k → 31k tokens", with the objective. A renewal that changes little is not shown.
- /renew renews the context that runs at the next safe boundary.
- /context shows the role, the objective, the working size, the window, the parts of the request (instructions, guidance, specification, tools, history, reasoning, results, memory), the cached input of the last response, the compactions, the renewals with their reasons, and the largest parts.

## Measurement

- Each renewal records its reason, the local estimate before and after, the tokens of the memory and of the specification, the serialized bytes of the next request, and the conversation count of the operation. Reads after a renewal of files that the earlier conversation had read count as rereads. These are the expected savings; the provider's reported and cached input are the measured ones.

## Implementation

- crates/piton-chat-core/src/memory.rs
- crates/piton-chat-core/src/renewal.rs
