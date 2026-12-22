# Context Inspector

## Description

The Guidance dialog of the terminal interface shows what each request actually holds, and why. It opens on demand and never sits beside the conversation. It is a diagnostic instrument: it never predicts.

## Discovery

- The inspector, the preview and the session events show the discovery of the task apart from the guidance in the request: its mode, the choices with their reasons, what is unavailable, and whether it was asked, reused or replaced by the fallback and why. The default transcript shows nothing more.

## Grounding

- Its state comes from each request as the harness serializes it for the provider. A guidance entry is loaded only when its rendered text is in that serialized request, and the inspector finds it there: in a part of the system prompt, in a block of the harness in a user message, or in a tool result of guidance_query.
- Prompt assembly, retrieval records and compaction reports give the reasons and the origins. They never make an entry loaded.
- An entry that an earlier request of the context had in full and the current request has not is compacted. When the summary of a compaction names it, the inspector says so; it never claims that the summary holds its text.
- Where it cannot attribute text, it says that the attribution is unknown.

## Contexts

The view follows the latest request. The requests of the steps before the author, such as the brief, stay for inspection apart from it.

## Summary

The Loaded tab starts with a compact summary of the knowledge of the

### Request

the operation, then each discipline with the count of its

entries, then the total entries and tokens. Each discipline expands to its entries, and each entry to its detail. The summary also names the disciplines that are unavailable, the entries that the budget left out, the entries that assisted selection added, and the cost of that selection.

## Groups

Core instructions, role instructions, selected guidance, project packages, project guidance, model guidance, retrieved guidance, the specification context, other injected instructions, and the conversation and tool results. Each group can collapse.

## States

- core: always in the prompt.
- selected: included by selection.
- retrieved: loaded by a guidance_query of the agent.
- available: in the library, not loaded.
- excluded: considered and left out, with the reason.
- compacted: loaded earlier, not present in full now; the lifetime rules deliver it again when the work needs it.
- activated: from a bundled package that the project did not tether, for this operation.
- pending: in the request that waits for its response.

## Detail

The selected entry shows its name, summary, discipline, source package, file, roles, selection reason, matched signals, the relation that added it, its form (full or concise), estimated tokens, state, and how it reached the context. An entry of the library that the request does not hold shows why: not eligible for the role, not matched, over the budget, conflicting, not installed, or never discovered. The detail also lists the relations of the entry: prerequisites, companions, specializations, verification and conflicts. Enter opens its text as the request holds it.

## Tokens

The inspector shows the estimated tokens of the core, the role, the selected and the retrieved guidance, all instructions, the specification context, the conversation and tool results, the tool definitions and the total, and the provider-reported input of the last response apart from the estimates. Each entry counts once. The available unloaded guidance has its own total, so the library and the context stay apart.

## Library

The Available tab browses the effective library by source: search, filter by role, the installed packages with their versions, the relations of each entry and the reason of its state. It renders only the visible rows.

## Interaction

- Session > Guidance, Alt-G or /inspector opens it; Esc closes it and leaves a running turn as it is.
- It opens on the Loaded tab: what the latest request sent, with a short name and the reason of each item. The Available tab holds the library. Tab switches them.
- Up, Down, PageUp, PageDown, Home and End move; Space or Left and Right collapse and expand; p shows the summary of the previous request; / filters and also finds an entry of the library that the request does not hold, with the reason; the selected item shows its source, trigger, size and state below the list. The mouse wheel scrolls and a click selects.
- Enter shows the text of the item as the request holds it, in place of the list, and Esc goes back to the same row. The whole request stays behind /request.
- It updates while it is open and never moves the selection or interrupts a streaming response.

## Updates

It updates when a request is built and when its response returns: a new task, selected guidance, a retrieval, a compaction, and a reload of the library after a change of the project guidance.

## Commands

/guidance, /prompt and /context read the same state as the inspector.

## Implementation

- crates/piton-chat-core/src/inspect.rs
- crates/piton-chat/src/tui/inspector.rs
