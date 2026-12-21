# Workstation

## Description

The terminal interface of Piton Chat gives the screen to the conversation. Ordinary use is quiet and immediate: the user types at once, changes the model, sees what the agent does, interrupts it and answers a question without learning the harness. Borland Turbo Vision gives the grammar in modern colours: one full-screen window on deep blue, light bars, teal dialogs, strong contrast and precise alignment. Everything else opens on demand.

## Grammar

- One column at every width. There is no sidebar and no pane beside the conversation. The only legend of keys is in the status line.
- Messages differ by spacing, indentation and a change of weight or colour. They have no boxes, banners, badges or ornamental rules.
- One accent marks interaction: the focus, the selection and the mnemonics. Warning and error colours are only for real problems.
- Focus shows with a mark or reverse video as well as colour.
- No rounded shapes, gradients, emoji, decorative icons or effects of a CRT. The views keep to the character grid of the terminal.
- Each colour comes from a role of [WorkstationThemes](./ChatThemes.md#workstation-themes), and each mark from [WorkstationGlyphs](./ChatThemes.md#workstation-glyphs).

## Layout

- From the top: the menu bar; the conversation; the queue; the composer or the question; the status line.
- The menu bar is one line. The project name is at its right when it fits.
- The conversation, the queue and the composer are in one window that fills the rows between the bars. The window has the double frame and the project name centred in its top edge, and the menu bar leaves the project name out. The bars have the bar colour, and the dialogs have the double frame and a shadow.
- The conversation takes all the rows that the other parts leave.
- When the conversation is empty, it shows one short hint that names the key of the menu, and nothing more.

## Action Bar

The menu bar has eight menus. An item shows its working shortcut, and an ellipsis when it opens a dialog. F10 focuses the bar, and Alt with the marked letter opens a menu, also where the terminal takes the function keys. Left and Right change the menu, Up and Down the item, Enter runs it and Esc closes the menu. In an open menu, the marked letter of an item runs it. Each item has a fixed letter, and one action has the same letter in each menu, such as B for build. The mouse opens a menu and runs an item. A narrow terminal shows the menus whose titles fit, and only those open. A menu taller than the screen scrolls with its focus.

```
menus:
  Session: new (Ctrl-N), resume (Ctrl-R) and rename; choose model, reasoning, providers, access mode and spec-only mode (F6); changes (Alt-C), activity (Alt-A), guidance (Alt-G), usage (Alt-U) and context; compact and clear the conversation; then quit (Ctrl-Q). Rules part the groups.
  Project: import a project (Ctrl-Shift-I) and the progress of an import, as [CodebaseImport.interface](./CodebaseImport.md#interface) says.
  Edit: copy the answer, search, undo the last request and expand all output.
  Spec: browse (F3) and changes (F4); check, unused parts and format; build (F5), which compiles the specification, as [SpecificationTools](./ChatSpecification.md#specification-tools) says; and before writing, the choice of [RequestBrief.choice](./RequestBrief.md#choice).
  Implementation: build (Ctrl-F5), which sends the specification to an agent, as [BuildHandoff](./BuildHandoff.md#build-handoff) says; and compare against spec, as [CodeComparison](./CodeComparison.md#code-comparison) says.
  Test: add (Ctrl-F7), list, run (F7), run again and fix tests, stop a run, and the results (F8), as [ChatTesting](./ChatTesting.md#chat-testing) says.
  Options: settings (Ctrl-comma), and the decision model of [DecisionModel.interface](./DecisionModel.md#interface).
  Help: keyboard shortcuts (F2), the command palette (Alt-X) and about.
letters:
  Session: N, Project: P, Edit: E, Spec: S, Implementation: I, Test: T,
  Options: O, Help: H.
```

## Title

The title of the terminal tab is Piton Chat and the name of the project while the interface is open. The earlier title comes back when it closes or is suspended.

## Commands

One registry holds each command of the interface: its slash command, its title, its menu, its key and its state. The menus, the keys, the slash commands and the command palette run the commands of the registry, and a command has one implementation. The menus hold the routine commands only. The palette (Alt-X) and the slash commands keep every other capability: the review, the profile, the web research, the roles, the prompts, the last request and the diagnostics.

## Views

- A dialog is one raised frame with a compact title, an aligned body and a row of actions that stays visible when the body scrolls. Its size follows its content. A long view, or any view in a small terminal, takes the whole area under the menu bar.
- A dialog never opens over another dialog. A step, such as a diff or the text of an item, replaces the content of the dialog, and Esc goes back to the same row.
- Tabs only join closely related views: Models and Providers, and the Loaded and Available guidance. The current tab is in reverse video. Tab and Shift-Tab change it, and each tab keeps its selection and its scroll. There are no tabs of one item and no nested tabs.
- Models: the search, then the models by provider with the current one marked apart from the selection, a short hint of availability, and the scope of a choice. Enter chooses with the rules of /model.
- Providers: each provider with its connection state and its action. Enter opens a small form with masked keys, the error beside its field, and explicit Save and Cancel. Nothing tests a connection unless the user asks.
- Access mode: the modes as exclusive choices, each with one line of what it permits. Only Enter changes the mode. The line names commands only where the agent can run them.
- Resume: a search over the session titles, with the project and the age. The latest other session of the project is selected.
- Changes: the changed files of the session and a summary. Enter shows the diff at the full width.
- Guidance: the [ContextInspector](./ChatGuidance.md#context-inspector).
- Settings: the [SettingsWindow](./ChatSettings.md#settings-window).
- Usage: the cost of the session, the input and output tokens, the cache and the context use, aligned, with estimates and unknown values marked. d shows the details.
- Keyboard shortcuts: the keys that work now, by task.

## Conversation

- A user message has a mark in the accent colour. The work of the implementer and of the reviewer is indented under a quiet rule.
- A tool call is one compact line: its state, its action, its subject and its time. Enter expands it; a click neither selects nor expands it. An error and a verification outcome keep their marks.
- The text streams without frames. Focus never moves because of output.

## Command Area

The composer is at the bottom and has the focus at the start. Its prompt mark is bold while it has the focus. A dialog, a menu or a search leaves its draft, its selection and its cursor as they were.

## Question

A permission question takes the place of the composer. It leads with the decision and its target, then the consequence, then a few labelled actions. The rarer actions and the reason of auto mode are on a second line. No action is the default, and a denial needs n or Esc. On a short screen the actions stay visible, and the other lines go first.

## Status

- One status line. At its right, at rest and during a turn, it always shows in this order: the model; the size of the context and the window of the model; the tokens that the session used, input and output; the price of the session; the access mode; and last the mode of the session, such as Spec writing.
- The values follow each request of a turn. A context that is more than 80% full has the warning style.
- At rest it also shows the end of the last turn when it failed or was interrupted.
- During a turn it shows the state (authoring, implementing, checking, reviewing or stopping), the current action and its target from the events, the elapsed time and the key that interrupts.
- Waiting for you shows only while a question waits, with the keys that answer it.
- The status line leads with a legend of keys in the mnemonic colour: F2 Help, F5 Build, F7 Test, Alt-X Commands and F10 Menu at rest, and Esc Stop during a turn.
- A narrow terminal shortens the legend to F2 and F10, then drops the access mode, the tokens, the context and the price in this order. Full access stays longer than the price.

## Interaction

- Esc acts on the innermost part: the menu, the dialog, the search, the completion or the selection. Only with none of them does it stop a turn, and then it asks first: y stops the turn, and n or Esc keeps it running. Ctrl-C stops at once. Esc never clears a draft.
- Quit asks first during a turn, while the tests run or with a draft in the composer: y quits, and n or Esc stays. Else it quits at once.
- A dialog leaves a running turn as it is.
- The keys follow [Workstation.keys](./ChatWorkstation.md#keys). Each key that works is in the keyboard shortcuts dialog, also the keys of a question and of a dialog.
- The mouse selects, opens and scrolls; the keyboard does all of it too.
- Drawing never waits for the model, the tools or the specification.

## Keys

### Function

- F2 help, F1 too. F3 browses the specification and F4 shows its changes. F5 builds the specification and Ctrl-F5 the implementation. F6 turns spec writing on or off. F7 runs the tests, Ctrl-F7 adds a test and F8 shows the results. F10 opens the menu.
- Each function key with Ctrl has a menu item too, because some terminals do not send it.

### Rule

Alt with a key opens something: a menu or a view. Ctrl with a key does something. Ctrl-G has no function.

### Control

- Ctrl-N starts a session, Ctrl-R resumes one, Ctrl-Shift-I imports a project, Ctrl-comma opens the settings and Ctrl-Q quits.
- Ctrl-F searches the conversation, Ctrl-O expands all output and Ctrl-L draws the screen again. Ctrl-Up and Ctrl-Down select an entry of the conversation.
- In the composer, Ctrl-A selects all, Ctrl-C copies the selection, Ctrl-X cuts, Ctrl-V pastes, and Ctrl-Z and Ctrl-Y undo and redo. Ctrl-Left and Ctrl-Right move by word, and Ctrl-Backspace and Ctrl-Delete delete a word. Shift-Enter or Ctrl-Enter adds a line.
- Ctrl-C without a selection interrupts a turn, clears the composer, or quits on a second press.
- Ctrl-Shift-I and Ctrl-comma need a terminal that reports them, such as kitty, WezTerm, foot or Ghostty. The menus have them for each other terminal.

### Alt

- Alt with the letter of a menu opens it. Alt-G opens the guidance, Alt-C the changes, Alt-A the activity, Alt-U the usage and Alt-X all commands.
- The composer has no keys with Alt.

### Dialogs

- Delete is the only key that deletes or removes an item of a list. It asks first when the item does not come back. Ctrl-E renames a session in Resume.
- In a permission question, f switches to full access only when it is pressed twice. The question says it after the first press.

## Themes

Modern Turbo is the only theme. NO_COLOR gives plain, which uses only bold, dim and reverse and has no window. A terminal without true colour gets the nearest colours of its 256. Without a UTF-8 locale the frames use the ascii marks.

## Implementation

- crates/piton-chat-core/src/palette.rs
- crates/piton-chat/src/tui/palette.rs
- crates/piton-chat/src/tui/registry.rs
- crates/piton-chat/src/tui/widgets.rs
- crates/piton-chat/src/tui/menu.rs
- crates/piton-chat/src/tui/sheet.rs
- crates/piton-chat/src/tui/draw.rs
