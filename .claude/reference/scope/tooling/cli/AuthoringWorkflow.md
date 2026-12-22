# Authoring Workflow

## Description

How a message of the user becomes a specification. The specification describes the software, and Piton Chat only writes it: one agent, the author, works with the user. The harness keeps the order and the checks, not the prompt.

## Author

The conversation with the user is the only context. Its tools read and search the code, query Piton, read guidance, research the web and change .pi sources. It has no command tool. The edit tool refuses a path that is not a .pi source, a deletion of piton.config.pi, and a path whose real location, after symbolic links, is outside the project or not a .pi source.

## Conversation

- A message does not have to change the specification. A question, a review, a request for ideas or advice, and a discussion get an answer, and no file changes.
- A request for a specification, a solution or a change starts from its [RequestBrief](./RequestBrief.md#request-brief).
- A question about a possible change, such as can we, should it, what if or how could we, is a question. The answer can propose the change and offer to write it. The user says yes before it is written.
- A request in the form of a question, such as can you add a search field, is a request.
- When a message asks and requests, the author does both. When it is not clear which one it is, the author answers and offers.
- This holds while the specification has errors or an import is open too. The answer names such errors, and does not correct them.

## Mandatory

- A project without piton.config.pi gets a minimal specbase with the first change that the author makes to the specification, or with the start of an import, also when it holds files: piton.config.pi and an index.pi in spec/, or in specification/ when spec/ holds other files. A file that the change itself writes stays as it is.
- To open Piton Chat, to ask a question or to discuss an idea writes nothing in the directory. The home directory and the file system root get no specbase.
- A project whose configured entry file is missing is broken, not blank: the harness writes nothing into it, and names the file and the repair at the start. The author can create it.
- Only the user can turn the workflow off, with the profile feature spec_first from the user file or the command line. The agent then edits code and runs commands in the conversation, which is conventional coding. A project file cannot do this.

## Validity

- Work on the specification is finished only when the specification has no errors. The errors are those that [Check](./Check.md#check) reports for the project, also those of the configuration and of the plugins that the project enables. The harness has no smaller check of its own.
- The result of each change of a .pi source gives the errors of the whole specification, because a change in one file can break another. The files that changed come first.
- When the author ends a turn that changed the specification, and it has errors, the turn goes on: the author gets the errors and corrects them, also those that the turn did not cause.
- The turn stops when the number of errors did not fall in 3 such rounds. The end of a turn that leaves errors tells the user how many there are and shows the first.
- Each message tells the author about the errors that exist, and the tool piton_check gives them at any time. The user does not have to paste them. A turn that changed nothing does not start the work, but its answer says that the specification does not build.
- While the author corrects errors in this way, the interface says that the specification does not build yet, and how many errors are left.

## Formatting

At the end of the turn, the harness applies [Format](./Format.md#format) to the .pi files that the author changed, and to no other file. A file with an error stays as it is. /undo still reverts an edit after the format. The author is told to read a formatted file again before the next change of it.

## Completion

- A turn that changed the specification is complete when the specification has no errors and [RequestCoverage](./RequestCoverage.md#request-coverage) ran. The answer says what changed, what the author decided and what is open.
- The changes stay outstanding, as [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle) says. No note asks for their implementation.
- When the user asks for an implementation, the author finishes the specification and names /build, which gives it to a coding agent as [BuildHandoff](./BuildHandoff.md#build-handoff) says. The model has no tool that starts one.
