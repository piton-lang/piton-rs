# Check

## Description

Checks specific files or the project and reports errors.
Each problem gives its file, line and column, then the source line with a caret mark under the problem. Columns count characters, not bytes, and the mark lines up with wide characters too.
The check itself never writes a file. Before it, the host offers the findings of inspect hooks as before every command, but the check runs on the project as it is. A migration the user accepts is applied by the host after the check ends, not by the check.

## Command Name

check

## Positional Arguments

```
path: Optional file or glob. Defaults to the project.
```

## Named Arguments

```
format: text or json. Text is the default. Json prints one object for a program on stdout: diagnostics, a list with the file, line, column, severity, code, message and help of each problem, and the counts of errors and warnings. The exit status is the same in both forms.
```

## Emit

false

## Validate

- syntax
- imports
- references
- types
- inheritance
- composition
- exports
- circular-dependencies
- landmarks

## Diagnostics

```
errors: true
warnings: true
```

## Exit Code

```
success: 0
errors: 1
```
