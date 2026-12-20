# Workstation Themes

## Description

The colour theme of the Piton Chat workstation. It gives a colour to each role of the interface. A role says what a colour means. The code asks for a role, and the theme gives its colour. A windowed theme draws the conversation in a framed window between a menu bar and a status line of the bar colour.

## Default

turbo

## Order

- turbo

## Roles

```
background: The surface of the whole screen and of the window.
surface: The composer.
bar: The menu bar and the status line.
barText: The text on bar.
mnemonic: The marked letters and the keys on bar.
raised: Pull-down menus and dialogs.
shadow: The shadow at the right and the bottom of a menu or a dialog.
border: The frames of menus and dialogs.
text: Ordinary text.
bright: Text that the user wrote, and values in focus.
dim: Secondary text and labels.
faint: Marks, hints and disabled items.
accent: The focus, the prompt of the composer and the mnemonics.
secondary: Information about the context, references and paths.
ok: An operation that succeeded.
warning: A limit near, a risky mode, or a check that did not run.
error: A failure.
author: The specification author.
implementer: The implementer.
reviewer: The independent reviewer.
selection: The background of a selected row in a list.
highlight: The background of the selected item of a menu and of the current tab.
highlightText: The text on highlight.
code: Inline code.
codeBlock: The background of a code block.
```

## Turbo

```
title: Modern Turbo
light: false
shadow: true
windowed: true
colors:
  background: #0E2A57
  surface: #133568
  bar: #C8CDD6
  barText: #0A1428
  mnemonic: #9E1B14
  raised: #0B4650
  shadow: #040A14
  border: #DCE8F4
  text: #E8ECF2
  bright: #FFFFFF
  dim: #B5C4D8
  faint: #8496B4
  accent: #FFD75E
  secondary: #6FDCE4
  ok: #82E08F
  warning: #FFB866
  error: #FF8A80
  author: #6FDCE4
  implementer: #FFD75E
  reviewer: #CDBBFF
  selection: #1D6E86
  highlight: #4FC9CF
  highlightText: #04121F
  code: #8FE8D6
  codeBlock: #0A2149
```

# Workstation Glyphs

## Description

The marks of the Piton Chat workstation. Without a UTF-8 locale the ascii set replaces the unicode set. A windowed theme frames windows and dialogs with the double marks, which replace the frame marks of the unicode set. The rule parts the groups inside a frame.

## Unicode

```
horizontal: ─
vertical: │
topLeft: ┌
topRight: ┐
bottomLeft: └
bottomRight: ┘
teeLeft: ├
teeRight: ┤
rule: ─
check: ✓
submenu: ▸
open: ▾
closed: ▸
prompt: ›
```

## Double

```
horizontal: ═
vertical: ║
topLeft: ╔
topRight: ╗
bottomLeft: ╚
bottomRight: ╝
teeLeft: ╟
teeRight: ╢
```

## Ascii

```
horizontal: -
vertical: |
topLeft: +
topRight: +
bottomLeft: +
bottomRight: +
teeLeft: +
teeRight: +
rule: -
check: x
submenu: >
open: v
closed: >
prompt: >
```
