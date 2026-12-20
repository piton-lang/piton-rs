# Settings Window

## Description

One window for the settings of the user, in the words of the user and not in the keys of the user file.

## Layout

- The search, then the sections at the left and the settings of the section at the right. Each row has a name and its value.
- Under them stands the whole explanation of the selected setting. Then come its key in the file and where the value comes from: the user, with the default beside it, or the default itself. When the project overrides the value, it says so.
- A value that the user set has a mark.
- A value shows as a person says it, such as 75 %, 2 minutes, $5.00, on, off or no limit, never as a bare number or an empty field.
- The size stays the same in all sections. A narrow terminal shows the name of the section in place of the list of sections.

## Sections

```
General: the model, the instructions for all projects, the access mode, what happens before writing as [RequestBrief.choice](./RequestBrief.md#choice) says, the files that are never read, the cost of a session, and the part of the window of the model at which a conversation is shortened, with the tokens that this is for the model of the session.
Appearance: how much the conversation shows.
Connections: the providers, the models, the web research and the [DecisionModel](./DecisionModel.md#decision-model). Each row shows the state and opens its own dialog.
Advanced: the log of requests, the configuration file in the editor, and the notes about the configuration when there are any.
```

## Selection

- The window shows only what a user changes in ordinary work. Each other setting is for the file, and shows under Advanced only while the file has it, so that the user can see it and remove it.
- A setting that only serves commands or an implementation does not show while neither is available.

## Changes

- Up and Down select a setting, Tab and Shift-Tab change the section, and letters search all sections.
- Left and Right change a choice in place. Enter opens all choices, turns an on or off setting over, or edits a text or a number in its row.
- A list shows its items one below the other: add, edit and remove one. A list with known values has a check for each.
- Delete brings the default back.
- A wrong value stays in the field with the reason, and nothing is written.
- Esc first ends the edit, then the search, then closes the window.

## Effect

- Each change is in the file at once. The appearance changes at once too. The other settings apply to the session when the window closes. While a turn runs, limits and permissions apply at its next step and the rest at its end.
- The model and the access mode are for new sessions. The explanation says so and names the command for this session.

## Implementation

crates/piton-chat/src/tui/settings.rs
