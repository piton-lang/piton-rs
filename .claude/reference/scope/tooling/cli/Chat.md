# Chat

## Description

Piton Chat is a coding agent in the terminal that develops software from a Piton specification. It works in any directory. It is a separate part from the compiler, and the compiler never needs it.
It has one agent loop and one model. The specification-first workflow gives that loop two separate inference contexts. Before the author works on a request, the harness writes a brief as [RequestBrief](./RequestBrief.md#request-brief) says, and compares strategies as [StrategyComparison](./StrategyComparison.md#strategy-comparison) says. It has no other planner, no reviewer agent and no reflection loop. Each other behaviour is in the prompt, in the design of a tool, or in a deterministic check of the harness.

## Command Name

chat

## Positional Arguments

null

## Named Arguments

```
print: Run one prompt without the interface and print the answer. `-` reads it from stdin.
model: A configured model name or a model id.
mode: The permission mode: read-only, ask, auto or full.
profile: The harness profile, built in or from the user configuration.
profiles: List the harness profiles and what each one changes.
dump-request: Print the first request body for a prompt without a request to a model. Credential values are redacted. The summary goes to stderr.
resume: Resume a session by id, by id prefix, or the last one.
force: Resume a session of another directory.
ephemeral: Do not save the session.
demo: Use the offline demo provider. Nothing goes to a model. A message that starts with !read, !run, !write or !tool calls that tool, so the interface works without a model.
approve: With print, permit the actions and repairs that would ask.
json: With print, write each event as one JSON line.
spec-only: Only write the specification; start no implementation. This is the default, and the value off turns it off. See [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode).
build: Print the prompt of a build, with a note if one is given. See [BuildHandoff](./BuildHandoff.md#build-handoff).
sessions: List the saved sessions of the project.
show: Print a saved session as Markdown.
```

## Crates

Piton Chat is four crates. Each crate depends only on the crates above it in this list, and only piton-chat uses a terminal library.

### Piton Chat Provider

The model APIs, the endpoints and the keys of the providers. It knows nothing of the rest of Piton Chat.

### Piton Chat Web

Web search, web fetch and the cache of fetched pages. It uses the keys of piton-chat-provider.

### Piton Chat Core

The agent loop, the tools, the configuration, the guidance, the import, the sessions and the run without the interface. Each part is usable and testable without a terminal.

### Piton Chat

The terminal interface and the command entry of chat.

## Providers

It talks to the API of each provider directly, with one of three protocols. The Anthropic Messages API serves Anthropic, and Claude on Amazon Bedrock and on Microsoft Foundry. The OpenAI Responses API serves OpenAI and xAI, because OpenAI's chat API refuses tools together with a reasoning effort. The OpenAI chat API serves DeepSeek, OpenRouter, Gemini, Moonshot, Z.ai, MiniMax, Mistral, Groq, Cerebras, Qwen, and local servers such as Ollama. Each provider streams, and each stream becomes the same events. A transient failure is tried again as [ExecutionReliability](./ChatExecution.md#execution-reliability) says.
The harness notices when an agent repeats itself, as [ProgressAwareness](./ChatExecution.md#progress-awareness) says, and the session log records each handoff, as [ExecutionRecord](./ChatExecution.md#execution-record) says.
No credential is necessary to start. When the user chose no model and the credential of the default model is not set, the session starts with a model whose credential is set, and a note says so. When no credential is set, the session still starts. Each request then fails with a message that names /providers and the variable to set, and the user can choose another model.
The OpenAI serializer keeps the roles, the call ids and the order of the calls. The text blocks of one message join with a blank line. A tool error keeps its result id first.

## Inference

The harness sends only the parameters that the provider and the model accept. A setting that the model cannot take is dropped with a warning. Anthropic gets adaptive thinking with summarized display, and the effort in output_config. It never gets temperature or top_p. Opus and Sonnet cannot turn reasoning off, so an off choice keeps it on and warns. DeepSeek gets thinking enabled or disabled and reasoning_effort, and it gets no temperature in thinking mode. The Responses API gets max_output_tokens, a reasoning object with the effort and a summary, and store off, so the provider keeps no conversation. OpenRouter gets a reasoning object. Moonshot, Z.ai and MiniMax get the thinking switch, and Qwen gets enable_thinking. Gemini, Moonshot, MiniMax, Mistral, Groq and Cerebras get reasoning_effort. parallel_tool_calls goes only to the providers that accept it.
Signed reasoning goes back to Anthropic as it came. Unsigned reasoning never goes to Anthropic. Encrypted reasoning goes back to the Responses API as it came, and the thought signature of a Gemini call goes back with that call. Mistral gets its reasoning back as thinking parts. Groq, Cerebras and Gemini refuse or do not define a field for plain reasoning, so they get none. Every other provider of the chat API gets reasoning_content back. A model change to another protocol removes the reasoning of the earlier model, and a change to another provider removes what only the earlier provider can read, also in a resumed session. The harness never writes reasoning that a model did not write.
Each request has a timeout, and a stream stops after a time with no data. limits.max_cost stops a session at a budget. A model with no price has an unknown cost, so the budget cannot apply to it, and the harness says so.

## Loop

One loop. It sends the conversation, streams the answer, checks the permission of each tool call, runs the calls and adds the results. It stops when the model ends its turn or when the user interrupts. A turn has no limit of requests or handoffs; the cost budget, limits.max_cost, is the only stop. Calls that only read run in parallel, up to 8. A call to an unknown tool, or with input that is not JSON, gets an error result, and the loop goes on.
The harness knows a failed call by its tool, its input, the revisions of the files that it read and the first error line of its result, without times, ids or colour codes. A second identical failure gets the recovery for a repeated failure once, with both failures. A third proposal of the same call after that note does not run: its result says so and names a different observation. After three such refusals in one context, the context ends as blocked, with the failure, and the work can resume. A change of the input, of a file it read or of the error starts the count again. A refused call, a cancelled call, a transport retry and a background job that makes progress are not failures. No other limit stops the model.

## Tools

list, search, read, outline, find_symbol, edit, run, process and recall, then load_skill when skills exist, then the Piton tools when the project has specifications, then docs and the web tools of [WebResearch](./ChatResearch.md#web-research), and guidance_search and guidance_query of [InstructionLibrary](./ChatGuidance.md#instruction-library); the web tools only when web.mode is not off. Each description tells the model how the tool works and when to use it. The prompt does not repeat this.
edit is the one tool that changes files. It applies a set of changes whole or not at all. It refuses to change a file that the conversation did not read, or that changed after the read. A read of a range permits an edit of that range, not a write of the whole file. The source that find_symbol returns counts as a read of those lines. The result of an edit gives the added and removed lines and the current source of each changed part. When the text to replace is not there, the answer names the place where it starts to differ and shows the current lines there, so that the next try needs no read. A text that does not match, because the harness redacted a value in the read, gets a note that says so.
run starts a command in a process group. A timeout or an interrupt stops the whole group. A command can run in the background, and process reads or stops it. The model gets a digest of long output: the error lines with some context, and the tail. recall gives the full output. After a command, files that the command changed make the earlier reads of them stale, and the next message says so.
search looks only below its path, which can be one file. When a literal pattern with alternatives has no match, search reads it as a regular expression, and the result says so.
find_symbol can return the source of a symbol and the tests that name it. list, search and find_symbol do not show files that deny_read covers, and search and find_symbol do not show the text of a sensitive file.

## Permissions

The modes are read-only, ask, auto and full. auto is the default. Auto asks only when an action can do lasting harm outside the work. Each tool, also each Piton tool, goes through the same check.

- read-only permits reading and searching.
- ask also permits edits in the project, and asks before a command and before each other action.
- auto permits edits in the project, reads outside it, commands that the rule check does not find risky, acknowledgements and repairs.
- full permits all actions without a question.

In each mode except full, a sensitive file, such as a key, a .env file or the user configuration, asks, and an edit outside the project asks. A path is judged by the file that its links lead to. In ask mode a read outside the project and a compound command ask, and a session grant never covers a compound command. The name edit stays as a name of ask.
The question has these answers. y permits once. s permits the same kind of action for the session. p permits it always, and saves a rule in the user configuration: a command prefix in permissions.allow_commands, the folder of a path outside the project in permissions.allow_paths, a site in permissions.allow_sites, or acknowledge, repair or web-search in permissions.allow_actions. A sensitive file gets no saved rule. n denies. a switches the session to auto mode and f to full mode, at once and for the rest of the session. The waiting action is then decided again under the new mode: it runs when the new mode permits it, and else the question comes back with the reason. A choice of a mode is not offered when it would not change the decision. An answer with the current mode counts as a denial. A grant for a path outside the project covers its folder. A grant for a generic program, such as python, node, bash or a package runner, covers only the exact command, so one grant does not permit each script.
Command groups permit a kind of command without a question: inspect, build, test and serve. build, test and serve run the code of the project, and the harness says so. It never calls them safe. A group never covers an absolute path, a parent path or a path that deny_read covers.
In auto mode a rule check reads each command. The check splits a command at pipes, `&&`, `;` and `&`, keeps quoted text together, and checks each part and each output redirection. A command substitution, a subshell or a here document is unknown, because the check cannot see its result.
A part is safe when it reads, builds, tests or formats, runs project code (a script in the project, a package script), changes files in the project, commits, removes named files, or removes build output such as target or node_modules. A request to a local address is safe. A part is risky when it pushes, discards changes (reset --hard, clean, checkout of paths), deletes a branch or a stash, publishes, installs outside the project, changes the system (sudo, a package manager, systemctl), connects to another computer, sends data with curl or wget, pipes into a shell, reads a credential variable, shows the environment, removes the project or a parent, or names a sensitive path. A part is unknown when it names a path outside the project or a path that the shell expands, changes to a directory that it cannot see, installs packages into the project, downloads, stops processes, removes directories recursively, runs inline code, or uses a program that the check does not know. The highest class of the parts is the class of the command.
A safe command runs. A risky command asks, and the question gives the reason. An unknown command runs too. Where bubblewrap works, it runs in a confinement: the file system is read-only apart from the project and the temporary directory, and the network stays. Where bubblewrap does not work, it goes first to the reviewer model that permissions.auto_reviewer names, when there is one. The reviewer gets the last request of the user, the command and the reason, and answers ALLOW or ASK. It can only allow an unknown command, never a risky one. A failure, a timeout of 45 seconds or an unclear answer asks. The reviewer request counts in the usage and the cost of the session. The transcript and the session log show each unknown command that ran, and whether it ran confined. A configured prefix, an allowed group and a grant still permit a command with one part in auto mode. A denial tells the model why auto mode asked.
permissions.confirm_repairs makes each repair ask in auto mode too.
Each directory remembers the last mode that the user chose in it, and a new or a resumed session of the interface starts with that mode. The mode argument wins over it for one session and is not remembered. A non-interactive run does not use the memory. The memory is data of the user outside the project, so no project can set it.
Shift-Tab switches ask, auto and read-only. Full needs /mode full, so one key never turns off all the questions. A project can lower the

### Mode

read-only, then ask, then auto, then full.

A non-interactive run cannot ask. An action that would ask is refused; the refusal tells the model that no user can answer, and to finish what it can and report what needs approval. The end of the run lists the refused actions.
Commands run as the user. Outside the confinement of auto mode and of the implementation context they are not sandboxed, and Piton Chat never says that they are. The environment of a command does not hold the configured credentials. Output that holds a credential value is redacted before the model sees it.

## Configuration

The user configuration is `~/.config/piton/chat.toml`, or the file that PITON_CHAT_CONFIG names. It defines providers, models, prices, limits, permissions, appearance and profiles. It never holds a key. Its `[credentials]` table records only where the key of each provider is

### Kept

`keyring` or `file`.

A project can add `.piton/chat.toml`. It can name a configured model or profile, add instructions, deny reads and name the checks of the project ([ExecutionReliability.checks](./ChatExecution.md#checks)). It cannot add or change a provider, an endpoint, a credential variable or a credential store, and it cannot permit more than the user mode. An unknown key in it is an error. Thus a project can never send a key to another endpoint.
The settings view writes the user file. It keeps the comments and the order of the file, checks the result before it writes, and writes through a staging file. A file that is not valid gives a diagnostic, and the session keeps its settings.

## Credentials

A key comes from one of four places, in this order: a key for this session only, the system keyring, the credential file, and the environment variable of the provider. Anthropic also takes ANTHROPIC_AUTH_TOKEN as a bearer token.
A key is bound to the endpoint that it was stored for. A key for this session stays in memory and goes with nothing that the session writes. The keyring entry has the provider and the endpoint as attributes, and secret-tool reads and writes it through the Secret Service. The key goes to secret-tool on standard input, never as an argument. The keyring is a choice only on Linux when secret-tool reaches a Secret Service on the session bus. Chat asks once per run; without an answer it offers no keyring.
The credential file is opt-in. It is `credentials.toml` next to the user configuration, with mode 0600, and it holds the endpoint and the key of each provider. Before the first key goes into it, a confirmation says that it is plain text: any program of the user can read it, and a backup can copy it.
A key that goes into the keyring or the file replaces the other copies of the provider. When an old copy cannot be removed, the new key is still kept, and a warning names the problem.
A change of the endpoint of a provider removes its stored key. A stored key is redacted from tool output like a variable. A key never goes into a session, the manifest, a request log, the environment of a command or a diagnostic. A view shows only its last four characters.

## Management

/providers lists each provider with its protocol, its endpoint, where its key comes from (masked), and the result of the last connection

### Test

connected with a count of models, failed with the reason, ready,

or no key. a adds a provider, k enters a key, x removes the stored key, t tests the connection, m opens /models and d removes a provider. A built-in provider can be reset but not removed.
A new provider starts from a preset: each provider that [Chat.providers](./Chat.md#providers) names, a local server such as LM Studio, llama.cpp or vLLM, or a custom server. The endpoint of Claude on Bedrock names the region, and that of Claude on Foundry names the resource, so the form asks to check it. Its form has the name, the protocol, the endpoint, whether it needs a key, a key variable and extra headers. A key must not go over plain http to another computer, and a header must not hold a key. The key form has a masked field and a choice of the store. Paste into it removes white space and line breaks, and never saves the form.
A connection test lists the models of the provider: GET /v1/models for Anthropic and for Claude on Bedrock, and GET /models for the other providers. Claude on Foundry has no such list, so the test sends a request without a model, which cannot run: a refused key fails the test, and a refused request passes it. The result says that the model id is a deployment name. The list of Bedrock can hold models of other vendors, so only its Claude models are offered. It runs in the background with a progress view. Esc closes the view; the result still goes to /providers. A refused key, an endpoint that is not found and a server that does not answer each give a clear message.
/models lists the models by provider. a adds a model, f finds the models of the provider, s sets the default model of new sessions, p sets the model of a user profile, and d removes a model or resets a built-in one. Enter opens the form of a model: name, provider, id, context window, maximum output, reasoning efforts and default effort, whether reasoning can be off, temperature, top p, the four prices, a description and extra request fields as JSON. A value that the list of the provider does not give stays empty, and the model records it as unknown. Piton Chat never invents it. A found model that is configured already is marked, and a find never changes its settings.
The /model picker shows the models without a key with a mark, and actions for /models and /providers. A model without a key opens the key form of its provider, tests it, and then switches.
When the default model has no key at the start of an interactive session, a setup opens: a provider, its key, a test, and a model that becomes the default. Esc skips it. A working configuration never sees it, and --demo never does.
Each change goes to the user file through the settings writer, and the configuration loads again without a restart. While a turn runs, the agent keeps its configuration, and the change applies when the turn ends. A reload keeps the session, the model and the conversation.

## Profiles

A profile is a set of harness choices: the prompt parts, the tool wording, the features of the harness, reasoning, sampling, limits and mode. A profile can inherit from another profile. A prompt part can come from a file. A file that is not there is an error, never a silent fallback.
The built-in profiles are default, reference, minimal and explicit. reference keeps the earlier prompt and tool wording, with the new features off (spec_first too), so a user can compare the two. A profile can replace the description of a tool or a parameter. It cannot change what a tool can do or what the permissions permit.
A profile can also choose the guidance of [InstructionLibrary](./ChatGuidance.md#instruction-library), the model and reasoning of each role, and the review mode.
Each session writes a manifest: the profile, the model of each role, the inference settings, the prompt parts and their sources, the fingerprint of the guidance library and the selected guidance of each context, and a hash of the tool definitions. The manifest never holds a credential.

## Prompt

The system prompt has parts in this order: the core guidance of the role, the project card or the environment, the selected guidance with the catalogue of demand guidance, the skills, the project instructions, the instructions of .piton/chat.toml, the guidance for the model, the user instructions, the profile instructions, and in the implementation and review contexts the execution brief. The guidance comes from [InstructionLibrary](./ChatGuidance.md#instruction-library). The prompt view shows each part with its source.
The project card is facts from the repository: the languages, the manifests, the top level, the entry points and the declared commands. It holds no secrets. The date, the git branch and the git status go in a note in the first message, so the prompt stays the same and the provider can cache it.
AGENTS.md, CLAUDE.md and .piton/chat.md at the root go in the prompt. The same text in two files goes in one time. An instruction file in a subdirectory goes with the first result there, one time.
Before a user message goes to the model, the harness searches for the names in it: paths, files with line numbers and identifiers. It adds the definitions and landmarks that it finds as candidates. The model must still read them. A landmark is a comment of the form `piton: X.Y` that links code to a Piton declaration.
The prompt lists at most 12 skills with their descriptions, and [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) has each one. A skill loads when the model asks for it or when the selection chooses it. A change of mode becomes a note in the next user message.

## Specification First

Piton Chat is specification-driven. The specification (the .pi sources) describes the software, and the implementation realizes it. The harness keeps the order, not the prompt: intent goes into the specification, and the implementation comes only from the resolved specification. One agent loop runs three separate inference contexts: the author, the implementer and the reviewer of [IndependentReview](./ChatGuidance.md#independent-review). Instructions of the user about the operation travel in the [ExecutionBrief](./ChatGuidance.md#execution-brief), never in the specification. No model call approves a specification.

### Roles

Each role can have its own model and reasoning: roles.author, roles.implementer and roles.reviewer in the user file or a profile name a configured model. A role without one uses the model of the session. The providers and the credentials are the same for all.

### Mandatory

A project without piton.config.pi gets a minimal specbase with the first change that the author makes to the specification, or with the start of an import, also when it holds files: piton.config.pi and an index.pi in spec/, or in specification/ when spec/ holds other files. A file that the change itself writes stays as it is. To open Piton Chat, to ask a question or to discuss an idea writes nothing in the directory. The home directory and the file system root get none; there each handoff is refused. A project whose configured entry file is missing is broken, not blank: the harness writes nothing into it, names the file and the repair at the start, and refuses a handoff until the entry exists. The author can create it. A project file, a command or the deletion of specification files cannot turn the workflow off. Only the user can: the profile feature spec_first, from the user file or the command line (the reference profile), gives conventional coding.

### Specification Context

Each user message starts in the specification context. It holds the conversation with the user. Its tools read and search the code, query Piton, read guidance, research the web, change .pi sources and set the execution brief. It has no command tool. The edit tool refuses a path that is not a .pi source, a deletion of piton.config.pi, and a path whose real location, after symbolic links, is outside the project or not a .pi source.

### Conversation

- A message does not have to change the specification. A question, a review, a request for ideas or advice, and a discussion get an answer, and no file changes.
- A request for a specification, a solution or a change starts from its [RequestBrief](./RequestBrief.md#request-brief) and the strategy that [StrategyComparison](./StrategyComparison.md#strategy-comparison) chose.
- A question about a possible change, such as can we, should it, what if or how could we, is a question. The answer can propose the change and offer to write it. The user says yes before it is written.
- A request in the form of a question, such as can you add a search field, is a request.
- When a message asks and requests, the author does both. When it is not clear which one it is, the author answers and offers.
- This holds in [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode) too, and while the specification has errors or an import is open. The answer names such errors, and does not correct them.

### Validity

- Work on the specification is finished only when the specification has no errors. The errors are those that [Check](./Check.md#check) reports for the project, also those of the configuration and of the plugins that the project enables. The harness has no smaller check of its own.
- The result of each change of a .pi source gives the errors of the whole specification, because a change in one file can break another. The files that changed come first.
- When the author ends a turn that changed the specification, and it has errors, the turn goes on: the author gets the errors and corrects them, also those that the turn did not cause. This holds with and without [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode).
- The turn stops when the number of errors did not fall in 3 such rounds, or at the limits of every turn. The end of a turn that leaves errors tells the user how many there are and shows the first.
- The user can also say that the specification does not build. The author then finds the errors itself and corrects them in the same way. The user does not have to paste them.
- Each message tells the author about the errors that exist, and the tool piton_check gives them at any time. A turn that changed nothing does not start the work, but its answer says that the specification does not build.
- While the author corrects errors in this way, the interface says that the specification does not build yet, and how many errors are left.

### Formatting

When the work on the specification ends, the harness applies [Format](./Format.md#format) to the .pi files that the author changed, and to no other file. The work ends at a handoff, before the harness compares the specification, and at the end of the turn. A file with an error stays as it is. /undo still reverts an edit after the format. The author is told to read a formatted file again before the next change of it.

### Handoff

begin_implementation gives the work to the implementation context. The harness finds the work, not the model: the scope of [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle), the structural diff of the specification from its implemented state, and the declarations that the diff affects. The author names outstanding declarations to add, or asks for all outstanding work when the request asks for it. A name of an existing declaration, or a change of only formatting or comments, is not a change. The specification must have no errors, see validity. [RequestCoverage](./RequestCoverage.md#request-coverage) can give the handoff back once.
repair_implementation is the path for a defect of code that contradicts an unchanged specification. It names the governing declarations and describes the defect. The user approves each repair in read-only and ask mode, and in auto mode when permissions.confirm_repairs is set. A run without a person refuses such a repair, unless --approve permits it.

### Implementation Context

Each handoff starts a new conversation. Its only user message is the task that the harness makes from the resolved specification: the diff of the changed and affected declarations, the resolved declarations with related and dependent declarations, associations, code landmarks, and for a repair the defect. It never holds the messages of the user, the specification conversation, its results or a summary of them. Recall finds only the results of the same context.
Its tools are the file tools, edit for files that are not specification, run, process, recall, the Piton read tools, the guidance tools, docs, the web tools and request_specification_change. An edit of a .pi source, of piton.config.pi or below .piton/ is refused, also through a symbolic link. Commands run in bubblewrap with the specification root, piton.config.pi and .piton/ read-only. Without bubblewrap, the harness finds such a change after the command.
The session transcripts and the request logs hold the conversation, so the implementation context cannot read them. A read below them is refused, and in bubblewrap they are empty to commands. Without bubblewrap, a command can still read them.
Before each edit and after each command, the harness compares a hash of the whole specification (the specification root and piton.config.pi) with the hash at the handoff. A difference ends the implementation context, and a new handoff is necessary. Background processes of the context that run without a sandbox stop at its end.
The context ends when the model answers without a tool call, or when it calls request_specification_change. That call gives the work back with a problem, where the specification is incomplete, contradictory or not feasible, or with an improvement, where the specification lacks a structure that the implementation found: values that several components repeat, configuration inside prose, or data that could replace duplicated constants. The specification context then gets the result of the handoff from the harness. It gives the status, the files changed, the checks and their results, the problem or the improvement, and the last message of the implementer. The author settles a routine improvement that keeps the intent of the user without a question, and hands off again.

### Status

The harness gives the status of each handoff, not the model. The accounting of [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle) says which declarations the implementer claims, and the harness decides from the changed files, the evidence and the checks which of them close. The status names them, the checks on the final files and what stays outstanding. It failed when an outstanding check affects each claimed declaration or the specification changed during the work, and it is partial when independent declarations close beside a failed check. It is returned when the implementer gave the work back. A cancel or a stop of the monitor stops it. A check whose runner reports zero tests is shown as such. The final message of a model never makes a status.

### Completion

An implementer that ends without an accounting, a return or a blocker gets the recovery for a missing outcome once, with the facts. If it ends again without one, nothing closes. An author whose turn changed the specification and ends without a handoff gets the same recovery once, unless the brief says that the operation changes only the specification or the session is in [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode).

### Prompts

The guidance of each context comes from [InstructionLibrary](./ChatGuidance.md#instruction-library): the core of the role, the selected guidance and the catalogue. A profile can replace the core of a role with a file, as before.

### Interaction

The status line shows the context: specification, implementation, verification, review or correcting findings. The transcript shows each handoff with its scope and its status, and the calls of the implementer as they run. /spec context shows the exact task of the last handoff. /spec diff shows the structural changes from the default state of piton diff. /review shows the last review, its context and its findings, and sets the review mode and the model of the reviewer; /roles sets the model of each role. /changes puts the edits of the session in two groups: specification and implementation. The turn summary gives the status.
The status line, the turn summary, /status and the headless result use one status text from the facts, such as implemented Window · tests skipped at your request · 3 other declarations outstanding. Waiting for you appears only while a question or a permission waits for an answer. A narrow terminal shortens the detail, never the part that says what the user must do.

The profile feature spec_first turns this on. It is on in each built-in profile except reference. A profile that the project file selects cannot turn it off.

## Context

Each tool result has an id such as r4. A result that shows a later revision of a file supersedes the earlier results of that file, and its text says which ones. A result of the same revision supersedes nothing. When superseded results grow past limits.prune_superseded tokens, they become stubs.
After a compaction the next request holds the resume recovery once: the current task, the governing declarations and their revisions, the brief, the last decisive result and the next unresolved step. Guidance that expired before the compaction stays out of the summary.
Compaction reduces one conversation; [ContextRenewal](./ChatContext.md#context-renewal) replaces it when that serves the work better. Compaction starts at a high-water mark, the threshold of [ContextRenewal.budgets](./ChatContext.md#budgets), and works down to a low-water mark, the working size or half of the threshold where that is lower. The trigger takes the larger of the count that the provider reported and the local estimate; the report compares the local estimate before and after, so both sides use one estimator. The unit is an exchange, a call and its result, not a turn of the user, so a long autonomous turn compacts too. The recent exchanges stay as they are, and in an implementation or a review so does the first message, which holds the task. Older material goes from the cheapest step to the deepest until the low-water mark: superseded results; older reasoning that the protocol lets leave, whole; the guidance of earlier requests; the large arguments of older calls, such as scripts and the text of written files; older large results; then a summary of the older exchanges, which folds in an earlier summary. A call and its result always stay together. The summary marks what the assistant said as its claims, not as facts. Session notes do not go in it. Compaction asks no model, so it is deterministic. The recall tool returns the full text of a stubbed result by its id, as it was when that call ran, with the arguments of the call when a compaction replaced them; a resumed session keeps that.
A compaction that leaves less than a tenth of the threshold as room records why: what is protected and how large it is. It does not run again until the context grows by a tenth of the threshold. The hard limit, the window less the output reserve and a margin, forces a deep compaction that keeps only the last exchange, also after an ineffective one. The transcript reports a compaction that reclaimed a twentieth of the threshold or more, or one that could not reclaim enough, with what it replaced; it does not repeat a compaction that changed nothing. The context view shows the local estimate and the largest parts of the conversation.

## Usage

Each request records its input, output, cache read, cache write and reasoning tokens as the provider reports them, its time to the first event, its duration and its outcome. A count that the provider did not report is an estimate and is marked so. A model without a price has an unknown cost, never a cost of zero, and the total then says how many requests have an unknown cost. Web searches are counted apart, with their estimated cost. The usage view and the exit report break the requests, tokens, cached input, time and cost down by role: author, implementer and reviewer.

## Sessions

A session is a JSON Lines file below `~/.local/share/piton/chat`, or PITON_CHAT_DATA, in a directory for each project. Only its user can read it. It holds the messages, the tool results, the usage, the compactions, the manifest and the title, and never a credential. A damaged line is skipped when the session loads. There is no database. One instance at a time writes a session: a second instance that resumes it is refused, and the message says so.
The file grows with the new work, not with the size of the context. The record of an implementation is for inspection: it holds each message and result once, and the report of a compaction or a renewal without the conversation. A resume does not load it.
A resumed session keeps the result ids. It trusts a read only when the file has the same revision now. Else the read is stale, and the first message says which files changed. The session browser lists the sessions of the project first, then those of other projects. It can rename a session and delete one after a confirmation. It opens at once and fills as the sessions are read, also with files of many gigabytes. No list, search or resume holds a whole file in memory.

## Interface

The interface is a full-screen terminal application. It uses the alternate screen and restores the terminal on exit, on an error, on a panic of the interface, on SIGTERM or SIGHUP and around a suspension. A panic of a turn ends only the turn, as [ExecutionReliability.waits](./ChatExecution.md#waits) says. Its layout, menu bar, command registry, dialogs and themes are in [Workstation](./ChatWorkstation.md#workstation). State has words and marks, not only colours. Without a UTF-8 locale it uses ASCII marks.

### Layout

- The conversation fills the screen between the menu bar and the composer. Other views open on demand as dialogs.
- The status line follows [Workstation.status](./ChatWorkstation.md#status). An estimate has a ~ mark, and an unknown cost shows as unknown.

### Conversation

- User messages, answers, reasoning, tool calls, handoffs, notices and errors each have their own form. Answers render Markdown as they stream, with headings, lists, tables, quotations, links, and code blocks with syntax highlighting.
- Each tool call is one line with its state, its subject and its time. Reads and searches in a row group into one line. An edit shows its diff, side by side when the terminal is wide enough. A command shows its output with its colours: the tail while it runs, and the end when it failed.
- A handoff shows its scope, the changed and the affected declarations. The calls of the implementer show under it. Its outcome gives the status, the files changed and the checks, from the harness.
- Each turn ends with a line of facts: the status, the specification files and implementation files changed, the checks, the requests, the time and the cost.
- The view follows new output while it is at the bottom. When the user scrolled up, new output never moves the view, and a mark shows the count of new lines below. The position survives a resize.
- Ctrl-F searches the conversation, and the matches follow new output, a resize and an expansion. Ctrl-Up and Ctrl-Down move a selection between messages, tool calls and changes. Enter expands or collapses the selection, y copies it and c copies its code. Ctrl-O expands all.
- The mouse wheel scrolls, a click neither selects nor expands an entry, and a drag selects text and copies it. Copies go to the clipboard of the terminal through OSC 52. /mouse gives the mouse back to the terminal.
- Only the visible part of the conversation is drawn, and rendered lines are kept, so a long conversation stays fast.

### Composer

- The composer edits more than one line and grows with its text up to a limit. Enter sends. Shift-Enter, Ctrl-Enter or a backslash at the end of the text add a new line.
- It moves and deletes by word, selects with Shift, undoes with Ctrl-Z and redoes with Ctrl-Y, and copies, cuts and pastes the selection.
- A large paste shows as one short token, and the message contains all of it. Undo after Ctrl-C brings back the token with its paste.
- A tab becomes spaces, and the other control characters except the line break go, in the composer and in the conversation.
- Up and Down at the first and last line browse the prompt history of the project, and the draft comes back after it.
- After /, a fuzzy list completes the commands with their descriptions, and the arguments of /model, /profile, /reasoning, /mode, /resume and /spec. After @, it completes files, directories and declarations of the specification. Enter on a command runs it, unless it requires an argument. Tab only completes it.
- A message sent during a turn waits in a queue above the composer. In the specification context the harness gives the queued messages to the model with the next tool results, and the transcript shows each one when it reaches the model. The implementer never gets them. The messages that did not reach the model start the next turn. Up in an empty composer takes the last queued message back to edit it. A message that did not reach the model because the request failed goes back to the composer.
- Typing stays instant during output. Model output, tools, file scans and specification queries never run on the path of the keys.

### Control

- A permission question takes the place of the composer until the user answers it. It shows the action and the reason of auto mode, and takes one key: y allows once, s for the session, p always for a single command, a switches to auto, f twice switches to full, and n or Esc denies.
- The session settings change while a turn runs, never only between turns: the permission mode, the reasoning, the review mode, the cost budget, the brief and the settings of the user file. The harness applies each change at the next step, before the next request or permission check, and the model learns it with the next tool results. The views that show these settings open during a turn. A change of model or profile waits for the turn to end.
- Esc asks whether to stop a turn, and y stops it. A stopped turn keeps the text that streamed. Ctrl-C interrupts a turn, else clears the composer, else quits on a second press. /suspend gives the shell back until fg.

### Panels

The Session and Spec menus open these views as dialogs, and Esc closes them.

- Specification: the declarations by file, with the description, the resolved properties, the bases, the relations and the dependents of the selected one. Enter follows a relation, and i puts a reference into the composer. Marks show the declarations that changed in the session and those that wait for implementation.
- Changes: the edits of the session in two groups, specification and implementation, with their diffs. The changes of the user from before the session are apart.
- Activity: the turn that runs, the calls that run, the background processes, the handoffs of the session with their status, and the queued messages.
- Sessions: the Resume dialog. Enter resumes, Ctrl-E renames, and Delete deletes after a confirmation.
- Usage: the cost and the tokens first; the parts of the context, the compactions, and the measured and estimated counts on demand.

Alt-G opens the Guidance dialog (see [ContextInspector](./ChatGuidance.md#context-inspector)).
Alt-X opens the command palette, with a fuzzy filter. The slash commands do the same functions. Overlays show the pickers and views: the model picker by provider with the recent models, the context, the reasoning and the price; the profile picker; the reasoning picker; the settings by category; the prompt; the tools; the last request; the permissions; and the help. Esc closes an overlay first.
/config, the settings, and e in the prompt view open a file in VISUAL or EDITOR. The interface gives the terminal to the editor and takes it back after. /reload reads the configuration again and keeps the session.
The commands are /help, /model, /profile, /reasoning, /mode, /settings, /usage, /context, /prompt, /tools, /request, /permissions, /changes, /diff, /undo, /build, /test, /compact, /renew, /continue, /spec, /sessions, /rename, /new, /clear, /reload, /config, /status, /outstanding, /providers, /models, /mouse, /copy, /search, /guidance, /inspector, /brief, /budget, /review, /roles, /suspend and /quit. A complete command name runs as typed, also when a longer command starts with it, unless the user selected another command in the list.

### Undo

- /undo reverts every edit of the last request that changed files, and /undo again takes the request before it. /undo edit reverts only the last edit.
- It shows the files first and asks. It changes all of them or none: a file that changed after the edits of the request refuses it.
- The conversation stays, and the author learns which files went back.
- It covers the edits of this session that the interface shows, not the effects of commands.

### Build

[BuildHandoff](./BuildHandoff.md#build-handoff)

### Testing

[ChatTesting](./ChatTesting.md#chat-testing)

## Logging

`log_requests` in the user configuration writes each request body to a local directory, with credential values redacted. Nothing is logged without it.
