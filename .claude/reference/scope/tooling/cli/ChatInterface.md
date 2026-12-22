# Chat Interface

## Description

The interface is a full-screen terminal application. It uses the alternate screen and restores the terminal on exit, on an error, on a panic of the interface, on SIGTERM or SIGHUP and around a suspension. A panic of a turn ends only the turn, as [ExecutionReliability.waits](./ChatExecution.md#waits) says. Its layout, menu bar, command registry, dialogs and themes are in [Workstation](./ChatWorkstation.md#workstation). State has words and marks, not only colours. Without a UTF-8 locale it uses ASCII marks.

## Layout

- The conversation fills the screen between the menu bar and the composer. Other views open on demand as dialogs.
- The status line follows [Workstation.status](./ChatWorkstation.md#status). An estimate has a ~ mark, and an unknown cost shows as unknown.

## Conversation

- User messages, answers, reasoning, tool calls, notices and errors each have their own form. Answers render Markdown as they stream, with headings, lists, tables, quotations, links, and code blocks with syntax highlighting.
- Each tool call is one line with its state, its subject and its time. Reads and searches in a row group into one line. An edit shows its diff, side by side when the terminal is wide enough. A command shows its output with its colours: the tail while it runs, and the end when it failed.
- Each turn ends with a line of facts: the status, the files changed, the requests, the time and the cost.
- The view follows new output while it is at the bottom. When the user scrolled up, new output never moves the view, and a mark shows the count of new lines below. The position survives a resize.
- Ctrl-F searches the conversation, and the matches follow new output, a resize and an expansion. Ctrl-Up and Ctrl-Down move a selection between messages, tool calls and changes. Enter expands or collapses the selection, y copies it and c copies its code. Ctrl-O expands all.
- The mouse wheel scrolls, a click neither selects nor expands an entry, and a drag selects text and copies it. Copies go to the clipboard of the terminal through OSC 52. /mouse gives the mouse back to the terminal.
- Only the visible part of the conversation is drawn, and rendered lines are kept, so a long conversation stays fast.

## Composer

- The composer edits more than one line and grows with its text up to a limit. Enter sends. Shift-Enter, Ctrl-Enter or a backslash at the end of the text add a new line.
- It moves and deletes by word, selects with Shift, undoes with Ctrl-Z and redoes with Ctrl-Y, and copies, cuts and pastes the selection.
- A large paste shows as one short token, and the message contains all of it. Undo after Ctrl-C brings back the token with its paste.
- A tab becomes spaces, and the other control characters except the line break go, in the composer and in the conversation.
- Up and Down at the first and last line browse the prompt history of the project, and the draft comes back after it.
- After /, a fuzzy list completes the commands with their descriptions, and the arguments of /model, /profile, /reasoning, /mode, /resume and /spec. After @, it completes files, directories and declarations of the specification. Enter on a command runs it, unless it requires an argument. Tab only completes it.
- A message sent during a turn waits in a queue above the composer. The harness gives the queued messages to the model with the next tool results, and the transcript shows each one when it reaches the model. The messages that did not reach the model start the next turn. Up in an empty composer takes the last queued message back to edit it. A message that did not reach the model because the request failed goes back to the composer.
- Typing stays instant during output. Model output, tools, file scans and specification queries never run on the path of the keys.

## Control

- A permission question takes the place of the composer until the user answers it. It shows the action and the reason of auto mode, and takes one key: y allows once, s for the session, p always for a single command, a switches to auto, f twice switches to full, and n or Esc denies.
- The session settings change while a turn runs, never only between turns: the permission mode, the reasoning, the cost budget and the settings of the user file. The harness applies each change at the next step, before the next request or permission check, and the model learns it with the next tool results. The views that show these settings open during a turn. A change of model or profile waits for the turn to end.
- Esc asks whether to stop a turn, and y stops it. A stopped turn keeps the text that streamed. Ctrl-C interrupts a turn, else clears the composer, else quits on a second press. /suspend gives the shell back until fg.

## Panels

The Session and Spec menus open these views as dialogs, and Esc closes them.

- Specification: the declarations by file, with the description, the resolved properties, the bases, the relations and the dependents of the selected one. Enter follows a relation, and i puts a reference into the composer. Marks show the declarations that changed in the session.
- Changes: the edits of the session with their diffs. The changes of the user from before the session are apart.
- Activity: the turn that runs, the calls that run, the background processes and the queued messages.
- Sessions: the Resume dialog. Enter resumes, Ctrl-E renames, and Delete deletes after a confirmation.
- Usage: the cost and the tokens first; the parts of the context, the compactions, and the measured and estimated counts on demand.

## Access

- The menus hold the routine functions. The palette (Alt-X) and the slash commands reach each function. Alt-G opens the [ContextInspector](./ContextInspector.md#context-inspector). Esc closes an overlay first.
- A complete command name runs as typed, also when a longer command starts with it, unless the user selected another command in the list.
- /config, the settings, and e in the prompt view open a file in VISUAL or EDITOR. The interface gives the terminal to the editor and takes it back after. /reload reads the configuration again and keeps the session.

## Undo

- /undo reverts every edit of the last request that changed files, and /undo again takes the request before it. /undo edit reverts only the last edit.
- It shows the files first and asks. It changes all of them or none: a file that changed after the edits of the request refuses it.
- The conversation stays, and the author learns which files went back.
- It covers the edits of this session that the interface shows, not the effects of commands.

## Build

[BuildHandoff](./BuildHandoff.md#build-handoff)

## Testing

[ChatTesting](./ChatTesting.md#chat-testing)
