# Guidance Preview

## Description

Runs the knowledge selection of Piton Chat for a task in the current project, with no session, no build and no change of the project. It is the selection and the assembly of the harness, not a simulation.

## Command Name

guidance preview

## Positional Arguments

```
task: The text of a task, as a user would write it.
```

## Named Arguments

```
role: author, implementer or reviewer. The default is author.
text: Print the assembled guidance text as the model would get it.
assisted: Ask the selection model as well. Without it, the preview makes no model call.
```

## Output

The recognized disciplines and the signals that recognized them, the selected entries by discipline with the reason and the form of each, the entries that relations added, the candidates left out with the reason, the disciplines whose package the project did not install with the command that installs it, the packages activated for the task, how each entry came (matched, start point, relation path, inference, activation), and the guidance budget beside the room of the request. With text, the guidance block follows.

## Implementer

For the implementer and the reviewer, the task stands for the specification of the work, and the specification of the project adds its declarations, as at a handoff. The output says that it is synthetic: a real handoff selects from the resolved declarations of its work. The preview and a session build the signals with the same function, so the same input gives the same selection.

# Guidance Status

## Description

Shows which guidance this executable and the current project use: the path of the executable, the revision of the guidance that it embeds, the fingerprint of the compiled library and its cache directory, the tethered packages with their versions, and the bundled packages that activation can add. A tethered package that differs from the copy that the executable bundles is named with the command that updates it, because the tethered copy wins. The cache is named by fingerprint, so an update of Piton never needs a manual removal of the cache.

## Command Name

guidance status

## Positional Arguments

null

## Named Arguments

null
