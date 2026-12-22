# Context Renewal

## Description

The provider conversation is a detail of the harness. One Piton session can run for days; the conversations that serve it end and start again while the work goes on. Durable intent is in the specification, current reality is in the code, continuity is in the memory, and the model gets the context that the current problem needs.

## Lifecycle

- session: the Piton Chat session of the user and its file. It continues across conversations and resumes.
- conversation: the messages that go to one provider. Renewal ends it and starts another within the same session.
- request: one call of the provider, assembled from the conversation.

## Budgets

- The window of the model is a hard limit, not the operating size. The hard limit is the window less the output reserve and a margin.
- The compaction threshold follows the model that runs: it is limits.compact_at of its window, 0.75 by default. Another model changes it at once. limits.compact_tokens can put a lower limit in tokens on it, and has none by default.
- The working size is the desired size of a request, half of the threshold by default. limits.working_tokens can set it in tokens. Compaction works down to it, or to half of the threshold where that is lower, and renewal builds a context well below it.
- Selected guidance does not grow with a large window: its share counts from a working size of at most 64000 tokens, unless the user sets one.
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

- The session keeps a compact memory, apart from the conversation: the requests of the user, the notes of the agent, the changed files with their revisions and the last failures.
- The note tool records a conclusion: a discovery, a failed approach with its cause, or the next step. A note with the same subject replaces the earlier one. The memory keeps at most 12 discoveries, 8 failed approaches and one next step; the oldest leaves first.
- A note is the agent's account, and the memory marks it so; only records of the harness are facts.
- A note names the files and declarations that it rests on, with their revisions. When one changes, the note shows as out of date, and it leaves at the next renewal.
- The memory never holds requirements. A change of durable intent goes through the specification. It never holds reasoning.
- The session records each change of the memory, and a resume restores it.

## Policy

- Renewal happens at a boundary, never by a count of calls:
  - pressure: the context passed the compaction threshold, and the reductions of a compaction short of a summary would not reach the working size, such as when required reasoning or old attempts fill the history;
  - hard limit: a deep compaction left the request above the hard limit;
  - resume: a resumed conversation is larger than the working size;
  - request: /renew.
- No automatic renewal happens while the history is below the working size, or again before the context has grown by half of the working size since the last renewal.
- Compaction remains for ordinary reduction within one conversation: superseded and large results, expired guidance and large arguments. Its summary step is the fallback when a renewal fails. When renewal is due, compaction does not run first; neither mechanism starts the other.

## Safety

- A renewal happens only before a request, after each call of the last response has its result. Permissions, pending notes and unanswered questions stay.
- The result store and its ids continue, so recall still works, and no result goes back to the model as new.
- Reads of the earlier conversation no longer authorize an edit: an edit after a renewal needs a new read.
- A renewal that fails leaves the conversation as it was and records why.

## Content

A renewed conversation holds the requests of the user word for word (the latest in full, earlier ones shortened), the memory, the last reply of the agent, and the results and messages that arrived last.

## Growth

- The large text arguments of a finished call, such as a written file, a script or a heredoc, become a reference in the conversation where the protocol permits it; the file and recall keep them.
- A read of a range, or a search with a result, that the context already holds and that is still current returns a short reference to that result.
- A pruning of superseded results that reclaimed nothing does not run again until the superseded results change. The compaction at the threshold and at the hard limit stays.

## Interface

- A renewal that the transcript shows is one line, such as "Refreshed working context · 248k → 31k tokens". A renewal that changes little is not shown.
- /renew renews the context that runs at the next safe boundary.
- /context shows the working size, the window, the parts of the request (instructions, guidance, specification, tools, history, reasoning, results, memory), the cached input of the last response, the compactions, the renewals with their reasons, and the largest parts.

## Measurement

- Each renewal records its reason, the local estimate before and after, the tokens of the memory and the serialized bytes of the next request. Reads after a renewal of files that the earlier conversation had read count as rereads. These are the expected savings; the provider's reported and cached input are the measured ones.

## Implementation

- crates/piton-chat-core/src/memory.rs
- crates/piton-chat-core/src/renewal.rs
