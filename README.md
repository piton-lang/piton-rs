# Piton

A compiler, language server, and build tool for **Piton**, a declarative language
for writing agent guidance, and **Belay**, the framework that compiles that
guidance into the artifacts agentic coding tools read.

Piton has no runtime. It compiles to data — JSON, YAML, Markdown — through
renderers, and frameworks like Belay add adapters on top of them. The
specification in `spec/` is itself written in Piton, so the compiler's
acceptance suite is the language describing itself.

```
piton init       # start a basic project, an application or a tether
piton check      # validate the specbase
piton build      # compile every configured artifact
piton reach      # see what the entrypoints can and cannot see
piton slice spec/ui.pi#SaveButton  # the spec one thing depends on, for an agent
piton tether URL # vendor a dependency into tethers/
```

## Building

```
cargo build --release
./target/release/piton --help
```

Requires Rust 1.75 or newer. The package commands (`tether`, `remove`) also
need `git` on `PATH`; nothing else does.

## Installing

On macOS or Linux (or Git Bash on Windows):

```
curl -fsSL https://github.com/piton-lang/piton-rs/releases/latest/download/install.sh | sh
```

On Windows, in PowerShell:

```
irm https://github.com/piton-lang/piton-rs/releases/latest/download/install.ps1 | iex
```

Both install the latest build from `main`, check it against its checksum, and
put `piton` in `~/.local/bin` (`%LOCALAPPDATA%\piton\bin` on Windows). On a
Mac the script also clears the quarantine flag, since the builds aren't signed
yet. Set `PITON_VERSION=0.1.41` to install a particular build, or
`PITON_INSTALL_DIR` to put it somewhere else.

### From source

```
cargo xtask install
```

Builds the release binary and copies it into the local cargo bin directory,
saying where it went and whether that directory is on `PATH`. It builds in the
workspace's own target directory rather than shelling out to
`cargo install --path`, which would rebuild every dependency from scratch
somewhere else. The copy goes through a rename, so reinstalling over a binary
that is currently running works.

Pass `--root <dir>` to install into `<dir>/bin` instead, or `--dry-run` to see
what would happen. `cargo xtask` on its own lists the tasks.

## Commands

<!-- commands:start -->
| Command | What it does |
| --- | --- |
| `piton build [config]` | Build the project with the configuration in piton.config.pi; `--dry-run` reports without writing |
| `piton check [paths]...` | Validate syntax, imports, references, types, inheritance, composition, exports and circular dependencies; exit 1 on any error |
| `piton compile <path>` | Print the output of one file, or write the output of a glob with `--write`; `--renderer json\|yaml\|markdown` |
| `piton format [path]` | Apply the canonical format; `--check` reports without writing, and `piton format -` formats stdin to stdout |
| `piton loc [paths]...` | Count the total, code, comment and blank lines of each Piton file, for specific files or the project |
| `piton lsp` | Run the Piton language server over stdio |
| `piton reach [targets]...` | Report the reachable anchors with their depth and path, and what is unreachable; `--no-paths` and `--no-unreachable` trim the report |
| `piton plugins` | List the plugins of the project, their commands, and their permissions |
| `piton remove <package>` | Delete an installed package and drop it from `dependencies`; refuse when it was edited or something still imports it |
| `piton slice <target>` | Print what one anchor, property or variable depends on, as one Markdown document; the target is `file.pi#Anchor`, `file.pi#Anchor.property` or a bare name |
| `piton query <target>` | Show what a declaration is: its properties, `--resolved` values, `--explain` provenance and `--compiled` output; an ambiguous name lists its matches |
| `piton list` | List the declarations of the project; `--kind`, `--path`, `--packages`, `--limit` |
| `piton search <query>` | Search the specification by name and prose, ranked |
| `piton references <target>` | Show the declarations that refer to, embed, read or extend a target directly: `piton dependents --depth 1` |
| `piton dependencies <target>` | Show what a declaration depends on, transitively; `--depth`, `--relation` |
| `piton dependents <target>` | Show what depends on a declaration, transitively; `--depth`, `--relation` |
| `piton context [targets]...` | Compile one bounded Markdown document for an agent: the targets, then dependencies, dependents, associated source and recent changes; omissions are listed |
| `piton diff [from] [to]` | Show the structural diff of two states (working tree, git revision, directory or `baseline`) with its impact; never checks anything out |
| `piton baseline init` | Start the optional implementation baseline in `.piton/baseline.json`; `--include`, `--exclude`, `--acknowledge-all` |
| `piton baseline status` | Summarize the work against the baseline: the tracked declarations that are current, changed, new and removed |
| `piton baseline outstanding [targets]...` | List the outstanding work with fingerprints and structural diffs, or the changes of targets |
| `piton baseline acknowledge [targets]...` | Record that declarations are implemented in their current form; `--expect <fingerprint>` guards a change, `--all` takes all |
| `piton guidance preview <task>` | Show the guidance that Piton Chat selects for a task in this project, without a session, a build or a change. No model call without --assisted |
| `piton guidance status` | Show which guidance this executable and the project use: the embedded revision, the library fingerprint, tethered and activatable packages and the cache |
| `piton associations [target]` | Show the source files that declarations name through `implementation:`, `verification:` and `documentation:`, both ways; `--file <path>` |
| `piton source outline <file>` | List the imports and symbols of a file in Rust, TypeScript, JavaScript, Python or Go; no project needed |
| `piton source symbol <file> <name>` | Show the source of one symbol of a file, with line numbers |
| `piton source find <name>` | Find symbols by name |
| `piton source refs <name>` | List the places that call or mention a name |
| `piton source tests <name>` | List the tests that name a symbol |
| `piton source search <text>` | Find text in the files; respects .gitignore |
| `piton mcp` | Serve the Piton tools to an agent over MCP on stdio; `--allow-writes` adds acknowledgement |
| `piton chat` | Start Piton Chat, a coding agent in the terminal; `piton` alone opens it, and `piton chat -p` runs one prompt without the interface |
| `piton tether [source]` | Install every dependency, or add `source` to `dependencies` and install it; `--as` picks the name, `--reinstall` fetches the dependencies again |
| `piton untether <package>` | Move an installed package to `<root>/untethered/` and rewrite the imports that name it; `--as` renames it, `--no-rewrite` only moves it |
<!-- commands:end -->

Plugins add commands of their own. The bundled plugins and Belay add these:

| Command | What it does |
| --- | --- |
| `piton agent [claude\|codex\|opencode\|muse\|agy\|copilot\|grok\|pi\|droid\|qwen\|kilo\|kimi\|kiro\|amp\|goose\|cline]` | Launches the agent with a primer on the project and the fluency prompt; `--model` chooses or lists its models, `--print-fluency` prints the prompt instead |
| `piton init [name]` | Starts a project, asking for its name (also its directory; `.` uses the current one) and its type: `basic` (pick a renderer), `application` (Belay with its adapters and roots, piton test, the crux skills) or `tether` (a package, with spec-only piton test). Each question has a flag (`--type`, `--renderer`, `--belay`/`--no-belay`, `--adapter`, `--code-root`, `--instruction-root`, `--testing`/`--no-testing`, `--crux`/`--no-crux`). `init` is the bundled init plugin (`plugins/init`); the parts it combines live in `plugins/init/templates/` and are embedded in the binary. Never overwrites a file |
| `piton test` | Has an agent judge the project's tests (the bundled test plugin) |
| `piton migrate` | Brings a project written for an older Piton up to date |
| `piton emul` | Lists the Emul designs that the project imports |
| `piton belay <command>` | Commands of the Belay plugin, such as `slice` |

`piton build` writes the renderer's output to the `output` directory in the
config (default `./dist`, as JSON unless `renderer` says otherwise): the entry
file and every file its exports reference, each at its place under `root`. So
`spec/components/Button.pi` becomes `dist/components/Button.json`. A
framework's output replaces it: a project configured for Belay gets its
adapters' output and no `dist/`, unless the config sets `output` or `renderer`
to ask for both.

## Querying and tracking a specification

Every answer here comes from the compiled project. None of it asks a model.
The CLI, the language server, the MCP server and Piton Chat call the same
functions in `piton-dev`, so they agree.

```sh
piton search "retry policy"               # ranked declarations
piton query Skill --resolved --explain    # values and where each came from
piton dependents Construct --depth 2      # what a change would reach
piton context BuildTooling --max-bytes 8000 --source
piton diff HEAD~5                         # structural, with impact, no checkout
piton diff main feature-branch --format json
```

`--format text|markdown|json` works on each of them. Long output stops at a
limit and says what it left out.

**Associations.** A declaration names its code with properties it can already
have, and needs no new syntax:

```
anchor RetryPolicy:
    description: ...
    implementation:
        - src/net/retry.rs#backoff
    verification: tests/retry.rs
```

`piton associations RetryPolicy` lists the files, `piton associations --file
src/net/retry.rs` goes the other way, and a missing file or symbol is an
`invalid-association` warning in `piton check` and the editor.

**Baseline.** To track which parts of the spec the code implements:

```sh
piton baseline init --acknowledge-all   # the code implements the spec as it is now
piton baseline outstanding              # what changed since, with diffs
piton baseline acknowledge RetryPolicy --expect <fingerprint>
```

Acknowledgement is always explicit, can cover one declaration at a time, and
is refused if the declaration changed after the fingerprint you looked at. It
records a statement, not a proof.

**MCP.** Add `piton mcp` as a stdio server in an agent (for Claude Code:
`claude mcp add piton -- piton mcp`). The tools are read-only unless the server
starts with `--allow-writes`.

## Piton Chat

`piton chat` is a coding agent for the terminal. It calls the model API
directly, works in any directory, and in a Piton project it can also query,
diff and track the specification.

```sh
export ANTHROPIC_API_KEY=...        # or ANTHROPIC_AUTH_TOKEN, OPENAI_API_KEY, DEEPSEEK_API_KEY, OPENROUTER_API_KEY
piton                               # the interface; the same as piton chat
piton chat --model sonnet --mode read-only
piton chat -p "why does the build fail?"      # one prompt, answer on stdout
git diff | piton chat -p - --json             # prompt from stdin, events as JSON lines
piton chat --resume                 # the last session of this project
piton chat --sessions               # list them; --show <id> prints one
piton chat --demo                   # offline demo provider: no model, no cost
```

Built-in models: `opus` (default, `claude-opus-5-6`), `sonnet`, `haiku`,
`fable`, `deepseek` (`deepseek-flash`) and `deepseek-pro`. One key is enough:
with only `DEEPSEEK_API_KEY` set, `piton chat` starts with `deepseek`. With no
key at all it still starts and opens a short setup: choose a provider, paste
its key, test the connection, and choose a model.

**Web research.** Both contexts can use `web_search`, `web_fetch`,
`web_find` and `docs`. Search works without setup: TinyFish and Exa search
without a key, and automatic selection fails over between providers,
respects HTTP 429 and Retry-After, and shares cooldowns between sessions.
Tavily, Brave and a self-hosted SearXNG work with a key or an endpoint; a
provider that can charge is used only when you select it or turn on
`/web paid on`. `web_fetch` reads a public page as Markdown (code blocks,
tables and links kept), in pages; `web_find` gets one section or the
matches. Pages and results are cached in `~/.cache/piton/web` for all
projects and sessions, revalidated with ETags, and served offline when the
network fails. `docs` reads the local source and documentation of the
dependency versions of the project (Cargo.lock and the Cargo registry, the
Rust standard library docs, node_modules, Python virtual environments)
without running them. `/web` shows each provider, its key, cost and
availability, and changes the settings; `/web mode off|ask|auto` controls
research, and a project file can only make it stricter.

**Providers, keys and models.** `/providers` adds, edits, tests and removes
providers and enters keys in a masked field. It has presets for Anthropic, OpenAI,
DeepSeek, Gemini, xAI, Moonshot Kimi, Z.ai, MiniMax, Mistral, Qwen, Groq,
Cerebras, OpenRouter, Claude on Amazon Bedrock and on Microsoft Foundry, Ollama,
other local servers, and any server with one of these APIs. A key goes to the
system keyring (Secret Service through `secret-tool`), stays in memory for one
session, or, if you agree, goes to `credentials.toml` (mode 0600, plain text)
next to the configuration. Environment variables still work. A key is bound to
its endpoint and never goes into sessions, logs or tool output. `/models` finds
the models of a provider through its API, adds and edits models (context,
output, reasoning, sampling, prices, extra fields), and sets the default model
or the model of a profile. Values that the provider does not give stay
unknown. Changes go to `~/.config/piton/chat.toml` and apply without a
restart; during a turn they apply when the turn ends. Other providers,
models, limits, appearance and profiles go in `~/.config/piton/chat.toml`.
[`crates/piton-chat-core/chat.example.toml`](crates/piton-chat-core/chat.example.toml)
is a reference configuration with each part. A model without `pricing`
reports its cost as unknown, never as zero. A project can add
`.piton/chat.toml` (`model`, `profile`, `instructions`, `mode`, `deny_read`,
and `[[checks]]` with `command`, `kind` and `required`), but it cannot add
providers, change endpoints, credential variables or credential stores, or permit more than the user's mode.

**Auto mode.** `--mode auto`, `/mode auto` or Shift-Tab. A rule check reads
each command, also each part of a pipeline or `&&` chain. Reads, builds,
tests, project scripts and changes inside the project run without a question.
Pushes, commits, discards (`reset --hard`, `clean`), publishes, installs
outside the project, `sudo`, network uploads, pipes into a shell, credential
variables and sensitive paths ask, and the question says why. Commands that
the check does not know ask too, or go to a reviewer model if you set
`permissions.auto_reviewer = "haiku"` (it can allow only those; its cost
counts in the session). The check is not a sandbox: commands still run as you.
A permission question also offers `[a] auto mode` and `[f] full mode`: the
session switches at once and the waiting command is decided again under the
new mode.

**Specification first.** Piton Chat develops software from its Piton
specification. A project without `piton.config.pi`, also one that already has
code, gets a minimal specbase with the first change of the specification or an
import (not the home directory). To open Piton Chat or to ask a question writes
nothing there. A question gets an answer, and the specification stays as it is:
"can we…" and "what if…" count as questions, and you get an offer to write it.
The agent loop has three separate inference contexts. Each can have its own
model (`[roles]` in the user file, or `/roles`); they share the providers and
keys:

- The **specification context** holds your conversation. It reads and searches
  the code, queries Piton and changes `.pi` sources only. It has no command
  tool; edits of other files, of paths that resolve through a symbolic link to
  other files, and the deletion of `piton.config.pi` are refused.
- `begin_implementation` hands the work over. The harness, not the model, finds
  what changed in the specification since the start of your request and what
  that affects, and refuses a handoff without a real change (a name or a
  formatting change is not one). `outstanding` implements existing changes that
  have no implementation yet. `repair_implementation` fixes code against an
  unchanged specification, and you approve each repair.
- The **implementation context** is a new conversation. Its only task is the
  resolved specification: the diff, the resolved declarations, related ones,
  associations and code landmarks. It never sees your messages. It codes, runs
  and verifies, but cannot change the specification: such edits are refused,
  and with bubblewrap its commands see the specification root,
  `piton.config.pi` and `.piton/` read-only. A change of the specification
  during the work ends it. `request_specification_change` gives the work back
  with a problem.
- The **independent review** is a third conversation. It gets the resolved
  specification, the exact differences of the changed files and the checks
  that the harness recorded, never your conversation or the implementer's
  messages. It reads, searches and runs check commands only, and ends with
  `submit_review`. Actionable findings go back to the implementer; a finding
  that comes back after a correction is a blocker. `[review] mode` is off,
  auto (substantial or risky changes, with the reason shown), always, explicit
  or adversarial; `rounds` bounds the cycle (default 2).

Instructions about the operation, such as "skip the tests" or "do not
commit", go into the **execution brief**, not the specification. The author
records them with `set_execution_brief`; the implementer and the reviewer get
them, and the harness enforces what it can from command words (skipped checks,
no git commits, no installs, no deploys, a path scope). The brief ends with
your request unless you said it holds; `/brief` shows it.

**The implementation is disabled at present.** In a Piton project, you and the
model only write the specification. The parts above about the implementer, the
reviewer and the execution brief describe what comes back later. Until then,
another coding agent builds from the specification:

**Spec.** The Spec menu has the tools for the specification; none of them calls
a model. Browse (F3) lists the declarations: `r` reads one in full, `c` copies
it with everything it uses, `e` opens its file. Check for errors (`/spec check`)
and Find unused parts (`/spec unused`) list what they find: Enter opens the file,
`f` gives the list to the author. `/spec changes` (F4) shows what changed since the
last commit, and `/spec format` formats every file (`/undo` takes it back).

**Build.** Build in the Spec menu (`/build spec`) compiles the specification, as
`piton build` does. Build in the Implementation menu (`/build`) asks where to send it:
Claude Code, Codex, OpenCode, Muse, Antigravity, GitHub Copilot, Grok Build, Pi,
Factory Droid, Qwen Code, Kilo Code, Kiro, Goose, Cline or a command of your own. The task is always
the whole specification. What changed since the last build goes with it as a list
to make sure of, not as the limit of the work. `/build <note>` adds something of
yours, such as `/build make sure undo works after a restart`. The agent starts
in the same terminal, and you come back when it ends. The prompt can also go to
the clipboard or to `.piton/chat/build.md`. `/build done` records the work as
complete, so the next list starts from there. `piton chat --build [note]` prints
the prompt for a script. Add your own agent to `~/.config/piton/chat.toml`:

```toml
[agents.aider]
command = ["aider", "--message", "$PROMPT"]
```

**Test.** `/test write` (or Test, Add a test) opens a dialog: write one sentence
that must be true, and choose whether it is checked against the implementation,
the specification or both. Enter saves it and Ctrl-R saves and runs it. Your
words stay as they are; the model only chooses the file. `/test` runs every test
in the background with `piton test`, and the conversation shows each one live.
One of the agents above judges each one, on its own account. `/test list` shows
every test with its last result, and there you edit, run, add and delete them.
`/test fix` gives a failure of the specification to the author and a failure of
the code to a coding agent, and `/test failed` runs those tests again.

**Undo.** `/undo` reverts every edit of the last request that changed files,
after a confirmation; `/undo edit` reverts only the last edit.

The prompts of all three roles come from a guidance library written in Piton
(`crates/piton-chat-core/guidance`, bundled into the binary). Each prompt has a short
core, guidance selected from the project's languages, dependencies and the
task, and a catalogue that the model reads on demand with `guidance_search` and
`guidance_query`. Files in `~/.config/piton/guidance` replace or extend the
bundled files; `/guidance` shows the library, what each prompt selected and why,
and what was retrieved.

**Import an existing project.** A project that works and has no specification
can get one. There are two ways. Both use the usual author, the same state in
`.piton/import/` and the same progress, so each can go on where the other stops.

- *Project → Import…* (F10, or `/import`): choose the open project, a recent one or
  another directory, read the preview, and press `s`. The import finds the areas
  of the project and specifies them one by one. *Import progress…* shows the
  areas, the open questions and the coverage, with the keys to pause, cancel,
  resume or continue in the chat. Start *Import…* again to resume it later.
- In the chat, say what you want: "Bring the order cancellation logic into
  Piton", "Go deeper on what happens when the kitchen has already accepted the
  order", "That timeout is a workaround. Leave the duration unspecified",
  "What's left to import?".

An import writes only `.pi` files and its state. It ends with adoption: the
declarations describe code that exists, nothing is implemented, and no check
counts as passed. A later change of the specification is implemented as usual.
You can delete `.piton/import/` after the import; only the questions, the
decisions and the progress go with it.

An import is not complete while a declaration that it wrote has no adoption. A
behaviour that looks wrong does not become a rule: the declaration holds it in
`undecided`, with what the software does for now, and you get a question. The
questions are ranked as risks, defects and choices.

**Compare the code with the specification.** *Implementation → Compare against spec*
(or `/spec compare`, or ask in the chat) runs the same engine on a project that
has a specification. The survey finds the areas of the code and names the
declarations that already describe each one. An area that nothing covers is
imported. A covered area is checked: a declaration that the code fulfils is
adopted, and where they disagree you get a difference to decide. The
specification is the authority, so the declaration stays as it is until you
answer: if the specification is right, it stays outstanding and the next
implementation changes the code; if the code is right, the author changes the
declaration. A comparison never changes code. At the end it reports what
agrees, what differs, what it imported and what the code must still do.

The differences are work for an implementer. *Implementation → Build…*
(Ctrl-F5) puts each one in the prompt for the coding agent, with what the
specification says and what the code does. Piton Chat itself does not change
code. A difference ends when its declarations are recorded as implemented after
it was found, for example when you record the build as complete.

The analysis is deepest for Rust: syntax trees, resolved calls, and slices that
follow values and conditions across functions. TypeScript, JavaScript, Python,
Go, Svelte and Vue are parsed for definitions, calls by name and texts. For
Java, Ruby, PHP, C#, C, C++, Kotlin, Swift, Scala, shell and Lua the preview
offers to download a parser (`g`): a WebAssembly tree-sitter grammar with a fixed
checksum, kept in `~/.local/share/piton/grammars` for all your projects. For
another language, put `grammar.wasm`, `tags.scm` and `extensions` in a directory
there with the name of the grammar. A language without a parser gets a line
scan. The routes of SvelteKit and Next.js are entry points.
The preview says what the analysis could not read. With
`rust-analyzer`, `scip-typescript` or `scip-python` installed, the preview also
offers a compiler index (`i`), which gives exact callers. The decision
model below can sort the texts that the specification does not have.
`crates/piton-chat-core/evals/import/reconstruct.sh` measures with the configured
model whether a fresh implementer can rebuild the fixture from its import.

With an optional decision model, TypeSafe Jev or a local Kev server, Piton Chat
compares each request with the specification that the author wrote from it. The
author gets the requirements that seem to be missing or changed, once, and you
see the same list. It is advice and never stops the work. Options, Decision model (or
`/judge`) sets it up, also through OpenRouter. Your messages and the
specification then go to that service.

Piton's own specification is bundled too, compiled, so Piton Chat can look up
the language, Belay, the commands and itself. Everything that Piton Chat can
look up is in one tree: its library, the declarations of your project, your
files, skills, documents and dependencies. For each message, two short model
walks through that tree start together and pick what fits, or nothing. Each sees
the top of the tree and the best word matches, and opens only the branches that
it needs, so the cost does not grow with the amount of knowledge. The
implementer and the reviewer get their own selection, made from the handoff.

The bundled library holds only universal guidance. Guidance for a language,
framework or domain is an ordinary Piton package that the project installs,
pins and commits like any other dependency:

```sh
piton tether --list                       # the guidance packages and their declarations
piton tether guidance:rust                # rust, computational-geometry, graphics, wgpu, egui,
piton tether guidance:wgpu                #   interface, historical-interfaces, desktop, web, typescript, python, go, databases,
piton tether --reinstall                  #   networking, security, audio, games, ai
piton remove guidance-wgpu
```

A package installs into `tethers/guidance-<name>` and its version is the Piton
version and a content fingerprint. Piton Chat recommends a matching package in a
session note, but never installs one. A project writes its own guidance with the
`project-guidance` keyword (`use @piton/guidance`), and links it to declarations
with `appliesTo: [@{Geometry.BooleanOperations}]`. When a task names such a
declaration, the guidance comes with that message, not in the system prompt.
Project guidance is advice. It is never work, it grants no tool and it cannot
override the user or the harness.

Alt-G (or `/inspector`) opens the context inspector beside the conversation.
It shows what the last request of each context held, measured from the
serialized request: the core and role instructions, the selected guidance, the
packages, the project guidance, the retrieved guidance and the conversation,
each with its state (core, selected, retrieved, pending, compacted, excluded,
available), the reason it was chosen and its size. Tab moves the focus into it.
Space or Left and Right fold a group, Enter opens the text, `v` switches to the
library browser, `r` changes the role, `/` filters and `[` `]` change the width.

The harness reports the status of each handoff from facts (completed, changed
but not checked, failed, returned) and records completed work in
`.piton/baseline.json`; a final message of the model is not a status. The
status line shows the context, `/spec context` shows the exact task of the last
handoff, `/spec diff` the specification changes, and `/changes` separates
specification from implementation edits. A clean build or passing tests do not
prove each prose requirement. Only you can turn the workflow off: `spec_first =
false` in a profile of your user file, or `--profile reference`; a project file
cannot.

**Brief and research.** Before the author writes, the harness turns your message
into the prompt that an expert would write: what you want, what the specification
must settle, how to do this work well, and what is assumed. A word that nobody
can define yet, such as *cozy*, becomes a topic. The harness looks each topic up
in the knowledge of Piton Chat and of the project first. Only what is missing is
researched on the web, and the result is kept in `guidance/research` of your
specification, where each later request finds it. A project thus researches a
topic once. At the end the harness compares the specification with the brief and
gives the author what is still open, once. The model decides for each message
whether it needs all this, and a small, clear request skips it. **Spec → Before
writing…** turns off the research or everything.

**Strategies.** Each request for a specification, a solution, a feature or
another change starts with two extra model calls. The first one questions the
request and defines three strategies. The second one judges them in a separate
context. You see the choice and the reason against each other one, and the
author works from it. A question that only needs an answer gets none of this.
`strategies = false` in a profile of your user file turns it off.

**Context.** A long conversation is summarized when it fills 75 % of what the
model holds; Settings changes the part. Piton Chat asks the provider how much
that is: Anthropic, OpenRouter and vLLM say it in their model list, and Ollama,
LM Studio and llama.cpp for the model that is loaded. DeepSeek and OpenAI do not
say it. For a model that nobody knows, write `context_window` in its form.

**Profiles.** A profile is a set of harness choices: the prompt parts (inline
or from a file), the tool wording, the harness features (project card,
localization, edit context, command digest, repetition notes, spec first, brief, strategies), reasoning,
sampling, limits and mode. Profiles inherit from each other.

```sh
piton chat --profiles                         # the built-in and your profiles
piton chat --profile reference                # the earlier prompt and tool wording, for comparison
piton chat --profile deepseek --dump-request "fix the parser"   # the request body, offline, redacted
```

`default` is the current harness, `reference` keeps the earlier prompt with
the new features off, `minimal` is the base prompt with little context (no
project card, localization or session notes), and `explicit` adds direct
guidance for models that propose instead of act, or stop early. No profile is claimed to be better: compare them
on your own tasks. A profile can change what a tool description says, never
what a tool can do or what the permissions permit. Each session records a
manifest (profile, model, inference settings, prompt sources, a hash of the
tool definitions) and never a credential.

**Permissions.** `read-only` reads and searches. `edit` (the default) also
edits files in the project and asks before commands. `full` runs commands
without asking. Paths outside the project and sensitive files always ask.
The question takes `y` (once), `s` (this session), `p` (save a rule for the
command) or `n`. `allow_groups` permits `inspect`, `build`, `test` or `serve`
commands; the last three run the project's code. A grant for `python`, `node`,
`bash` and similar programs covers only the exact command. **Commands are not
sandboxed** in any mode. Their environment does not get the configured API
keys, and key values are redacted from what the model sees.

**Interface.** A full-screen terminal interface (Ratatui and Crossterm). Enter
sends. A message sent during a turn waits above the composer; the model gets it
with the next tool results, and Up in an empty composer takes it back to edit.
Shift-Enter or Ctrl-Enter add a line; Ctrl-Z and Ctrl-Y undo and redo;
a large paste shows as one token. `/` completes commands and their arguments,
`@` completes files, directories and declarations. Alt-X opens the palette,
Ctrl-F searches the conversation, Ctrl-Up and Ctrl-Down select an entry (Enter
expands it, `y` copies it, `c` copies its code), and Ctrl-O expands everything.
The view stays where you scrolled while output arrives. The mouse
wheel scrolls, a drag selects and copies through OSC 52; `/mouse` gives
the mouse to the terminal. Esc closes and cancels first, then interrupts a
turn; `/suspend` gives the shell back. `NO_COLOR` turns the colours off. Each turn ends with a line of facts such as
`1 specification file changed · 2 files changed · checks 1 passed · 6 requests · 31s · $0.0140`.

**Workstation.** The conversation fills the screen between a menu bar (Session,
Project, Edit, Spec, Implementation, Test, Options, Help) and a status line. F10
or Alt and the underlined letter open a menu; arrows move, Enter runs, Esc
closes; in a menu, the marked letter runs an item, and an action such as Build
has the same letter in each menu. Everything else opens as a dialog over the
conversation. F2 help (F1 too), F3 browse the specification, F4 its changes, F5
build the specification, Ctrl-F5 build the implementation, F6 spec writing on or
off, F7 run the tests, Ctrl-F7 add a test, F8 the results. Alt opens and Ctrl
does: Alt-G guidance, Alt-C changes, Alt-A activity, Alt-U usage, Alt-X all
commands; Ctrl-N new session, Ctrl-R resume, Ctrl-Shift-I import, Ctrl-comma
settings, Ctrl-Q quit. Ctrl-Shift-I and Ctrl-comma need a terminal with the kitty
keyboard protocol (kitty, WezTerm, foot, Ghostty); the menus have them everywhere.
In the composer, Ctrl-A selects all and Ctrl-C, Ctrl-X and Ctrl-V copy, cut and
paste. Del is the only key that deletes in a list.
One registry serves the menus, the keys, the slash commands and the palette, so
each action has one name. There is one theme, Modern Turbo; its colours are Piton
data in `ChatThemes.pi`.

| Command | Shows or does |
|---|---|
| `/model`, `/profile`, `/reasoning`, `/mode` | pickers; the session continues |
| `/settings` | everything you can set, by section or by search; a change is saved at once, comments kept |
| `/usage`, `/context`, `/prompt [role]`, `/tools`, `/request`, `/permissions` | views of what the model gets and what it cost, by role |
| `/inspector [context\|library]`, `/guidance`, `/roles` | the context inspector (Alt-G); the guidance library and selections; the model of each role |
| `/changes`, `/diff`, `/undo` | the session's edits, apart from your earlier changes |
| `/spec [name\|diff\|context\|compare]`, `/copy [code]`, `/search` | outstanding work or a declaration; compare it with the code; copy; search |
| `/import [progress\|pause\|resume\|cancel]` | bring an existing project into the specification; Project → Import |
| `/sessions`, `/rename`, `/new`, `/clear` | the session browser: resume, rename, delete |
| `/config`, `/reload` | edit the user file in `$EDITOR`; read it again |

Sessions are JSON Lines files under `~/.local/share/piton/chat` (or
`PITON_CHAT_DATA`), readable only by you, with no credentials in them. A
resumed session trusts an earlier read only if the file has not changed.
`log_requests = "<dir>"` in the user config writes each request body, redacted,
for debugging; nothing is logged without it.

## Packages

Dependencies are vendored and managed. `piton tether <git-url>` clones a
repository, removes every trace of git from it, and copies the packages it
offers into `tethers/`, where it is committed with the project and read from disk like
any other source. Nothing is fetched at compile time.

A repository says what it offers with `piton-package` anchors from
`@piton/packaging`, listed under `packages` in its `piton.config.pi`. A project
never installs its own packages; `packages` is for other projects that tether
it.

```piton
use @piton/config
use @piton/packaging

export piton-config MyProject:
    root: ./spec

    packages:
        - {MyPackage}

    dependencies:
        - https://github.com/piton-lang/piton-rs
            tag: 1.0

piton-package MyPackage:
    name: my-package
    root: ./spec
```

Each package installs under `tethers/<name>`. Names are flat, with no `/`;
names like `@piton/belay` are kept for the packages bundled with the compiler.
Pins are strings, so `tag: 1.0` means the tag `1.0`, and a dependency gets one
pin at most. A repository that offers no packages is installed whole, under the
name its URL implies. An installed package is imported by name rather than by
path, and the rest of the path resolves as usual:

```piton
from my-package import MyAnchor
from my-package/nested/Thing import Other
use my-package
```

Dependencies are flat: one version of a repository is installed for the whole
project. When two packages want different versions, the newest commit wins and
a warning says so. `.piton/tether.lock` records the URL and commit each package
came from and a hash of its files, which is what lets `tether --reinstall` and `remove`
tell an untouched package from an edited one. An edited package is never
overwritten — `piton untether` is the way to keep the edits, and it moves
the package to `<root>/untethered/` and rewrites every import that named it.

## Layout

```
crates/piton-core      values, text, diagnostics, naming rules
crates/piton-syntax    lexer, parser, lossless CST, formatter
crates/piton-compile   modules, inheritance, evaluation, types, reachability
crates/piton-emit      JSON, YAML, and Markdown renderers
crates/piton-belay     the Belay framework and its three target adapters
crates/piton-lsp       the language server
crates/piton-query     inference-free query, provenance, graph, diff, impact, fingerprints
crates/piton-source    source indexing, search, checked edits, managed processes
crates/piton-dev       associations, baseline, context documents, the MCP server
crates/piton-chat-provider Piton Chat: the model APIs, endpoints and keys
crates/piton-chat-web  Piton Chat: web search, web fetch, the page cache
crates/piton-chat-core Piton Chat without a terminal: the agent loop, tools, guidance, import
crates/piton-chat      Piton Chat: the terminal interface and the `chat` entry
crates/piton-cli       the `piton` binary
crates/xtask           repository automation, run as `cargo xtask <task>`
editors/               syntax definitions and language-server wiring
packages/              the Vite and Astro plugins, which have to be JavaScript
```

The parser produces a typed AST *and* a lossless rowan tree. The AST is what the
compiler lowers; the rowan tree is what the editor walks, and it reproduces every
byte of the source including comments and trivia. Expression interiors —
everything inside `{...}` — are parsed with chumsky, since that is the only
context-free corner of the grammar; the layout outside them is driven by lines
and indentation.

## Publishing the grammar

The tree-sitter grammar is developed here, in `editors/tree-sitter-piton`,
because this is the only place it can be checked against the language: the
compiler's keyword list is the source of truth, and a test reads the grammar
back to make sure the two agree. Editors that consume tree-sitter grammars
expect one repository per grammar, so it is published as a copy:

```
cargo xtask publish-grammar             # to piton-lang/tree-sitter-piton
cargo xtask publish-grammar --dry-run   # prepare the commit, push nothing
```

The published history is kept rather than restarted. The remote is cloned, its
contents are replaced with the grammar directory, and the result is one commit
naming the revision it came from — so a reader of either repository can line
them up. Replacing rather than adding means a query deleted here is deleted
there.

It refuses to publish when the grammar directory has uncommitted changes, since
the commit it writes would name a revision that does not contain them;
`--allow-dirty` overrides that. `--tag` also pushes a tag, and `--remote` aims
somewhere else, which is how the task is tested against a local bare repository
instead of the real one.

If the tree-sitter CLI is installed the parser is generated into the publish,
so consumers need no toolchain. If it is not, the task says so and publishes
the grammar alone.

## Editor support

`editors/` covers every editor the specification names — VS Code, Zed, Helix,
Emacs, Neovim, Vim, Sublime Text, Kate and JetBrains — each with a syntax
definition in its own format and the wiring to run `piton lsp`.

Highlighting is the part that can be done from the text alone. Everything else
needs the resolved program, so it comes from the server. That split is what the
specification asks for: Zed, Helix and Emacs are listed as
`["tree-sitter", "lsp"]`, VS Code as `["textmate", "lsp"]`.

Nine syntax definitions describing one language is nine chances to disagree with
it, so `crates/piton-syntax/src/language.rs` holds the keyword lists and
`crates/piton-syntax/tests/editors.rs` checks every definition against them.
That test is not decoration: it caught `pass` missing from five of the nine.

Some editors can't do everything natively. Helix has no way to express the
"dedent on a blank line" Enter rule. Zed, Kate and JetBrains get that rule from
the server's on-type formatting instead. JetBrains has no native highlighter
yet: it uses the VS Code TextMate bundle plus the LSP4IJ plugin.

## Consuming a specification from a build

`packages/vite-plugin-piton` makes `import spec from './app.pi'` work in Vite,
and `packages/astro-piton` adds the same to Astro. They are the only parts of
this repository that are not Rust, because a Vite plugin has to be JavaScript
to be loaded by Vite.

Neither reimplements the language. Both spawn the `piton` binary, so there is
one compiler and one set of diagnostics, and a build that succeeds is one
`piton check` agrees with. A second implementation in TypeScript could disagree
with the first, and the disagreement would show up as a build that passes while
the checker fails.

Hot reload needs to know more than Vite can see. Vite tracks the imports it
finds in JavaScript; it cannot see one `.pi` file importing another, and a
package can keep a file somewhere the importing text never names. So
`piton compile --dependencies` wraps a result with every source file the
compilation read, and the plugin watches all of them. That flag exists for
these packages and is the whole of what they need from the compiler beyond
rendering.

Those packages cannot be exercised from a Rust test, so what is tested here is
the seam: `crates/piton-cli/tests/packages.rs` reads the command line the
plugin writes and checks the compiler still accepts it, and checks that the
adapters named in the plugin are the adapters the compiler has. A renamed flag
fails in this suite rather than in someone else's project.

## The language server

`piton lsp` implements diagnostics, completion, hover, go-to-definition,
go-to-implementation, type hierarchy, find-references, rename, document and
workspace symbols, semantic highlighting, inlay hints, code actions, code
lenses, formatting (including on-type formatting for the Enter rules), folding,
selection ranges, and a compiled-output preview. There is no signature help.

Every one of them answers from the *resolved* program rather than from raw
syntax. Hovering a user keyword finds the anchor it aliases and says so.
Go-to-definition on an inherited property lands on the base that actually
supplies the value. Go-to-implementation runs the other way, from an abstract
anchor to everything that extends it, and the type hierarchy keeps going in both
directions. Find-references on an anchor includes the places that reach it
through keyword sugar. Inlay hints show the inferred type and name the base a
value was inherited from or the declaration it overrides. Completing a module
path offers installed packages by name, not by the relative path to
`tethers/`.

Type hierarchy is registered dynamically rather than declared in the initialize
response, because the `lsp-types` version in use has no field for it. A client
that does not support dynamic registration simply never asks.

## Decisions

The specification leaves some questions open. Each choice below is implemented
as described and is covered by a test.

**Only `@{...}` produces a reference document.** A `${...}` is a string, so it
does not create a file and nothing links to one.

**Braces that do not contain a valid expression are an error.** To write braces
in prose, escape them: `\ {...} \`.

**An anchor body that holds something other than properties** — a stray code
fence, say — gets a warning naming what will not be emitted.

**Word splitting does not break up runs of capitals.** `whatIsAType` renders as
`What Is AType`. Acronym splitting is an open decision in the specification.

**Continuation lines are indented.** A multi-line value inside a list item or map
entry is indented so it stays within its item.

**Scoped instructions outside `instructionRoot` are an error.** The
specification lists their placement as undecided, so the build says so
(`instruction-placement-unspecified`) rather than guessing. For guidance that
belongs to the whole project, use `project-instruction`: it always compiles to
the root `CLAUDE.md` or `AGENTS.md`, wherever its source lives.

```piton
use @piton/belay

export project-instruction Repository:
    description: Guidance for all work in this repository.
    prompt: Run the tests before each commit.
```

**A reference to a construct links to its own output.** `@{...}` on a skill,
command or agent links to its native file, like its `SKILL.md`, rather than to
a copy in the reference tree.

## The specification is the framework

`@piton/belay` is not written in Rust. The four constructs are the `.pi` files in
`spec/scope/belay/anchors`, and the three adapters are the files in
`spec/scope/belay/adapters`. They are embedded into the compiler at build time
and served from a virtual filesystem, so the specification's description of a
skill *is* the skill a project gets. Add a property to `Skill.pi` and every
skill in every project is required to define it, immediately. There is no
second copy.

Those files also hold the prose that documents each construct, so the package
index re-exports the constructs and adapters by name rather than re-exporting
the files wholesale: `from @piton/belay import Skill` works,
`import SkillBehavior` does not. The index adds what has no spec file of its
own: the `belay-config` anchor and the special imports.

A project picks targets by listing adapter anchors in its `belay-config`:

```piton
use @piton/config
use @piton/belay

from @piton/belay import ClaudeCodeAdapter, CodexAdapter

export piton-config MyProject:
    root: ./spec

    plugins:
        - {Belay}

belay-config Belay:
    codeRoot: ./src
    instructionRoot: ./spec/instructions

    adapters:
        - {ClaudeCodeAdapter}
        - {CodexAdapter}
```

`crossDiscovery` (`allow` or `separate`) and `instructionByteLimit` are the
other two fields. `instructionRoot` used to be called `shapeRoot`; `piton
migrate` renames it, and the two special imports below, in an older project.

### Location exports

`@piton/belay` also exports five paths a generated artifact may need to point
at:

| Export | Resolves to |
| --- | --- |
| `BELAY_AGENT_ROOT` | The directory of the target being compiled — such as `.claude`, `.codex` or `.github` |
| `BELAY_PROJECT_ROOT` | The project root |
| `BELAY_INSTRUCTION_ROOT` | The configured `instructionRoot`, or the project root |
| `BELAY_CODE_ROOT` | The configured `codeRoot` |
| `BELAY_COMPILED_INSTRUCTIONS` | The target's *compiled* instruction directory, under its reference root |

None of them can be decided while evaluating: the agent root depends on which
adapter is being compiled, and all five are written relative to the file that
carries the use. So evaluation leaves a marker and Belay substitutes a path per
file, per target — which is why the same source produces `../..` in a skill and
something else in a reference document.

```piton
use @piton/belay

from @piton/belay import BELAY_CODE_ROOT

export skill Example:
    description: Explains where the code lives.
    useWhen: Explicitly invoked
    prompt: The implementation is under ${BELAY_CODE_ROOT}.
```

### Reference documents

Everything the build reaches that is not a construct goes into the target's
reference root, one Markdown file per source module, with each anchor as a
heading. `@{Button}` becomes a relative link with a fragment, like
`[Button](../../reference/components/Button.md#button)`, and
`@{Button.color}` links to the property's heading.

## Determinism and safety

A build plans every file for every adapter, validates the whole plan, and only
then writes. The plan checks that generated links point at files the plan will
write, that names normalize to valid identities, that a command keeps its `x-`
prefix, that descriptions fit the target's limits, and that no output escapes the
project root. Identical shared guidance is written once; conflicting writes to
one path are rejected.

Output order is stable and content is compared before writing, so identical
source produces identical bytes. Each build records what it wrote in
`.piton/manifest.json`, and cleanup only removes paths from that manifest — a
file Belay did not write is never deleted. The manifest's `targets` records the
date each target's platform documentation was last checked.

## Testing

```
cargo test --workspace
```

The suite covers the language semantics against the examples in the
specification, parses the whole specbase and checks the lossless tree reproduces
it byte for byte, compiles it, compares generated artifacts against the
checked-in `.claude` tree, drives the language server's features over the real
sources, and runs the CLI end to end against a fixture project that exercises all
four constructs and all three adapters.

The package tests build real git repositories in a temporary directory and
tether them into real projects, because cloning, un-gitting, the lock file and
the refusal to overwrite an edited package are exactly the parts that cannot be
faked. They are skipped when git is not installed.
