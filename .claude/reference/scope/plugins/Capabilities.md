# Plugin Capabilities

## Description

A plugin is code from somewhere else running on the user's machine, so it may do only what its declaration lists. Reading the compiled project is always allowed, since it changes nothing. Everything else is a capability, and anything not listed is refused.
```piton
capabilities:
    process: [claude, codex]
    files: read
    temporaryFiles: true
    outputs: [.claude/**, **/CLAUDE.md]
    interactive: true
    edits: [piton.config.pi]
    scaffold: true
```

## Process

The programs the plugin may run, by name, looked up on PATH. Only these can be started, and only these can be looked for on PATH. A program is named as it is run, so `claude` allows `claude` and nothing else.
The host looks the program up on its own PATH, so the environment a plugin gives the program can't change which program runs. It refuses to set PATH, or a variable that loads code into a program, LD_* and DYLD_*, and an argument or a value that isn't text.
Only a command the user ran starts a program. A hook runs while checking a project and in the editor, so it can't.

## Files

read lets the plugin read files inside the project root, and list the files in a directory there; none, the default, doesn't. A path that leads outside the project is refused either way. A plugin never writes files in the project itself: its build returns a plan, which the host writes within its outputs.

## Outputs

The paths in the project a plugin's build may write, as glob patterns relative to the project root: `*` matches within one directory and `**` across directories. They are written without quotes, which Piton would keep as part of the text. A planned file or copy outside them is an error, and nothing is written. A plugin with a build and no outputs can only report diagnostics.

## Edits

The files in the project a plugin may propose to change, as glob patterns relative to the project root, like outputs. A proposed edit is only ever applied when the user agrees, or asks for it by running the plugin's command; a plugin never writes a source file itself. An edit outside them is an error, and nothing of it is offered.

## Interactive

true lets the plugin ask the user on the terminal: to choose one item from a menu, to check any of a list of items, to answer yes or no, or to type an answer. The menu only ever shows when stdin and stdout are terminals; otherwise nothing is asked and nothing is chosen, so a plugin never waits on someone who isn't there.

## Scaffold

true lets the plugin start a new project, like `piton init` does: it gives the host files, each a path and its contents, and a directory named relative to where piton was run, and the host writes them there and prints each path written. The host never overwrites a file: when any of them exists, it writes none and gives back the ones that exist. A path that leads out of the directory is refused. It also lets the plugin tether the dependencies the new project's configuration declares, as `piton tether` does there with no source, and learn the name of the directory it writes into.

## Temporary Files

true lets the plugin write temporary files, outside the project, each removed when its command ends, like the file OpenCode reads its instructions from.

## Refusal

A refused operation throws in the plugin, saying what it tried and which capability would allow it, like "plugin `hello` may not run `ls`: its declaration does not list it under capabilities.process". The plugin can catch it; uncaught, the command fails with it.

## Unknown

A capability that isn't one of these makes the declaration invalid, so a plugin never runs believing it has something it doesn't.

## Visibility

`piton plugins` shows what each plugin may do, so what a project's plugins can reach is one command away.

## What It Is Not

Capabilities limit what the plugin's own code does. A program it is allowed to run is not sandboxed by them: an agentic tool started by the test plugin can do what that tool allows, which is why the test plugin starts each tool in its own read-only mode where it has one.
