# Specification Only Mode

## Description

A mode of a Piton Chat session in which the user and the author only write the specification. Nothing is implemented.

## Availability

### Implementation

false

### Rules

- While implementation is false, the implementation of a specification is not available. Each session with the specification-first workflow is in this mode, also a resumed one, and nothing turns it off.
- The commands, menu items and keys that only serve an implementation are not shown: /spec-only, /report, /review, /brief and /outstanding. A typed one answers that it is not available.
- The options spec-only with the value off and report of piton chat are refused, and the help does not show them or outstanding.
- The record of outstanding declarations goes on, because [BuildHandoff](./BuildHandoff.md#build-handoff) gives that work to another agent.
- The rest of this declaration says how the mode works when implementation is true.

## Control

- /spec-only turns it on and off. /spec-only on and /spec-only off set it. It also works during a turn, from the next step.
- Each new session starts in it, also with print. The option spec-only of piton chat with the value off starts a session without it. The option report starts without it too.
- /new keeps the choice of the session before it.
- The Session menu has it as a checked item.
- Only the user changes it. The model has no tool for it.
- It stays until the user turns it off, also after a resume, a reload and a compaction.

## Behaviour

- The author has no tool that starts an implementation or a repair, or that sets a brief for one. A call of one is refused.
- The author can read, search, research, ask and change .pi sources, as in each specification context.
- A turn that changes the specification and ends without a handoff is complete when the specification has no errors. The author gets no recovery for a missing outcome.
- The changes stay outstanding. When the mode is off, the user can ask for their implementation as for other outstanding work.
- No note tells the user or the author that declarations wait for an implementation. Errors of the specification still show.
- It needs no git repository, commit or baseline.
- An implementation that runs when the user turns the mode on finishes. No other one starts.
- /report is refused while the mode is on, because its accounting needs an implementation context.
- A session without the specification-first workflow has no such mode, and the command says so. Such a session starts without it.

## Guidance

- The role of the author has a part for work with a handoff and a part for this mode. The prompt holds only the part that applies, so no instruction names a tool or a step that the mode does not have.
- In this mode the work ends with a finished specification and an answer that says what changed, what the author decided and what is open.
- Each user message also tells the author that the mode is on. When the user asks for an implementation, the author finishes the specification and names /build, which gives it to a coding agent.

## Interface

While the mode is on, the menu bar and the status line have the accent colour of [WorkstationThemes](./ChatThemes.md#workstation-themes) in place of the bar colour, and the status line ends with Spec writing. A theme without colour shows only the text.

## Relation

specificationOnly of the [ExecutionBrief](./ChatGuidance.md#execution-brief) covers one operation and comes from the author. This mode covers the session and comes from the user.

## Implementation

crates/piton-chat-core/src/agent.rs
