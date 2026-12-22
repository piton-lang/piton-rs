# Build Handoff

## Description

The way from a finished specification to software. /build gives work to a coding agent that the user chooses, with a prompt that stands on its own. Piton Chat writes the prompt and starts the agent. It changes no code itself.

## Command

- /build sends the whole specification, always. A text after it is the note for the agent, such as a thing to make sure of.
- /build done records the last build as complete. Only a build that went to the clipboard or to a file needs it, so no menu has it.
- /build spec compiles the specification instead, as [SpecificationTools](./ChatSpecification.md#specification-tools) says, and sends nothing.
- Build in the Implementation menu runs /build. Build in the Spec menu runs /build spec.
- The option build of piton chat prints the prompt on stdout, with a note if one is given, calls no model and starts nothing. Thus a script can give it to any tool.
- A specification with errors is never sent.

## Prompt

- The task is the whole specification as it is now. The agent reads it and makes the software agree with it. A list of parts would become the limit of the work, and the agent would miss how they connect.
- The outstanding declarations of [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle) follow as differences that the agent must make sure of, and the prompt says that they are not the limit. Each is a name with its file: a new one with its description, a changed one with the values and sentences that are new and those that are gone, because the agent cannot see the old specification. A first build has no differences.
- The open differences of [CodeComparison](./CodeComparison.md#code-comparison) follow, each with its declarations and its text: places where the code does not do what the specification says.
- The instructions are few. The agent leaves the specification and its tests as they are, builds nothing that nobody asked for, checks its work and reports what is missing.
- It names the tests of the project, when there are some, as statements that must hold.
- The note of the user comes last.
- It stays small enough for the argument of a program. A longer list gives the files instead of the names.

## Destinations

- A build asks one question: where to send it. A list has the destinations, with what goes above it, and Enter on one sends it. The last one used in the project is selected, so Enter alone repeats it. An agent that is not on the computer shows as not installed.
- n adds a note for the agent before the choice. Nothing else is asked.
- When differences of [CodeComparison](./CodeComparison.md#code-comparison) wait, the dialog names their count, and o switches between the whole specification and only the differences. Only the differences is a prompt that gives each one with its declarations, asks the agent to read them and what they depend on, and to change the code for them alone. Its record takes only their declarations.
- An agent of [AgentCli](../../belay/AgentCommand.md#agent-cli) that takes a first message and is on the computer. It starts in the project with the terminal, its fluency prompt and this prompt as its first message, and the user chooses its model there. Piton Chat comes back when it ends.
- A command of the user, from agents in the user file. The prompt takes the place of $PROMPT in it, or else comes last. A project file cannot set a command.
- The clipboard, or the file .piton/chat/build.md.

## Completion

- The end of an agent is no proof. The user then chooses between a run of the tests, a record that the build is complete, and neither.
- The record takes the whole specification in the form that it had when the prompt was made. What changed since then is outstanding. A build of failed tests records nothing.
- The record and the code that changed since the prompt go into one build commit, as [ImplementationLifecycle.history](./ChatExecution.md#history) says. A build without a record commits nothing, and its changes wait for the user.

## Implementation

crates/piton-chat-core/src/handover.rs
