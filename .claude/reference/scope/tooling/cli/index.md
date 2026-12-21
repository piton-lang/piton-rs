# Cli

## Description

The CLI compiler is a command-line tool that allows you to compile Piton files into output. It also includes helper commands like format.

## Terminal Output

Every command prints in the same order. First what it produced, like the files it wrote or the result it computed. Then its outcome, one line that says how it went: a green check when it did what it was asked, a red cross when it stopped short. Problems come last, whatever the command printed before them: diagnostics, errors, and warnings, each with its help and notes beneath it, then the count of errors and warnings as the final line. A command that finished cleanly prints no count unless checking was what it was asked to do.
What matters most stands out. On a terminal, outcomes are bold beside their mark, errors are red and warnings yellow, names to type or look for are highlighted, each path written or removed is marked + or - with its directory dimmed, and details like depths, counts, and provenance are dimmed. Piped output, and any run with NO_COLOR set, is plain text, and stdout is then the bare results: colour and marks never carry something the words don't.

## Version

piton --version, and the version the language server reports to an editor and the MCP server to an agent, is the version the edge build publishes the commit as. The major and minor come from Cargo.toml, and the patch is the number of commits after the commit that last changed that version. That commit is X.Y.0, so the patch starts at zero again after each major or minor change. A local build of a commit reports what its release does, like 0.2.5. A build that sets PITON_VERSION uses that instead. Without git, or outside a checkout, it is the version in Cargo.toml.

## Self Update

piton --update replaces the piton that runs with the latest release, from the same place install.sh installs from: the GitHub releases of piton-lang/piton-rs, or PITON_DOWNLOAD_BASE when it is set. It finds the latest version from the redirect of releases/latest, downloads the archive the edge build publishes for this platform and architecture, checks it against its sha256 file, and puts the binary in the archive where the running piton is. The new binary is written beside the old one and renamed over it, so a failed update leaves the old one working; on Windows the old one is moved aside first, and on macOS the quarantine flag is cleared. Its outcome names the old and new versions. When piton is already the latest release, or newer than it, nothing is replaced and the outcome says so. It downloads with curl or wget and unpacks with tar or unzip, as install.sh does, and fails with an error naming what is missing when none is installed.
--update is a flag of piton itself, not a command, and takes no command with it. It is not `piton tether --reinstall` (see [Tether](./package-management/Tether.md#tether)), which reinstalls the project's packages and never the piton binary.

## Source Files

A command given a directory reads the .pi files below it. It doesn't follow a symbolic link to a directory, so a link that loops, or a second name for a directory, never gives a file twice. A link to a file is read.

## Without Command

`piton` alone opens [Chat](./Chat.md#chat), as `piton chat` does, when stdin and stdout are terminals. Else it prints the help, so a script never waits for an interface. `piton --help` always prints the help.

## Commands

- [Associations](./Associations.md#associations)
- [Baseline](./Diff.md#baseline)
- [Build](./Build.md#build)
- [Chat](./Chat.md#chat)
- [Check](./Check.md#check)
- [Compile](./Compile.md#compile)
- [Diff](./Diff.md#diff)
- [Format](./Format.md#format)
- [GuidancePreview](./Guidance.md#guidance-preview)
- [GuidanceStatus](./Guidance.md#guidance-status)
- [Loc](./Loc.md#loc)
- [Lsp](./Lsp.md#lsp)
- [Mcp](./Mcp.md#mcp)
- [PluginsCli](./Plugins.md#plugins-cli)
- [Query](./Query.md#query)
- [Reach](./Reach.md#reach)
- [Remove](./package-management/Remove.md#remove)
- [Slice](./Slice.md#slice)
- [Source](./Associations.md#source)
- [Tether](./package-management/Tether.md#tether)
- [Untether](./package-management/Untether.md#untether)

## Plugin Commands

Plugins add commands of their own, listed in `piton --help` beside these, like `piton init` from the bundled init plugin, `piton test` from the bundled test plugin, and `piton agent` and `piton belay slice` from Belay. They are described in [Plugins](../../plugins/index.md#plugins). A plugin can't replace one of these: a command with the same name is reported and left out.
