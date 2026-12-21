# Knowledge Tree

## Description

Everything that an agent of Piton Chat can look up is in one tree: its own knowledge, the specification of the project, the code, the skills, the documents and the dependencies. A small model request walks the tree before an agent works and chooses what the message needs. The cost of a choice follows the depth of the tree and not the amount of knowledge.

## Nodes

- An item has a name, one sentence that says what it gives, terms for the search, and content that the harness can deliver. A branch has a name, a sentence, the count of its items, and children.
- A name is unique in the tree, and it is the name that a tool reads: a guidance name, project/ and the name of a declaration, skill/ and the name of a skill, package/ and the name of a dependency, or the path of a file. A branch of files is the path of its directory, and a branch of declarations is project/ and the path.
- Each source gives its items in this one form. The map, the search, the selection, the delivery and the tools know no source, so a new source needs none of them changed.

## Sources

```
knowledge: The library of [InstructionLibrary.knowledge](./ChatGuidance.md#knowledge). A discipline is a branch, and within places a discipline below a wider one.
specification: Each declaration of the project, by directory. Its sentence is its description, else its first text. The specification of a project needs no baseline for this.
code: Each source file, by directory. Its sentence is the first sentence of its comment, the names of its main definitions and the declarations that its landmarks name. Its comments are terms for the search. Files that the project ignores or denies are not in the tree, and neither are hidden directories. When the project has more files than the scan reads, the sentence of the branch says so.
skills: Each skill with its description.
documents: Each Markdown file, in the same directories as the code, with its title, its first sentence and its headings.
dependencies: Each direct dependency with its version.
```

## Limits

```
branch: 50
map: 80
step: 160
matches: 24
steps: 4
```

## Shape

- A branch shows at most limits.branch children. A larger one splits by name into ranges, so no addition makes a long list. A branch with one child is that child.
- The sentence of a branch is the text that its author wrote: the summary of a discipline, the description of the index of a directory or the first sentence of its readme. Without one, the sentence names the largest children. A test requires a written sentence for each branch of the bundled knowledge.
- The map is the top of the tree with at most limits.map lines. The sources share the lines: each one opens before one opens more, and a smaller branch opens first. A small project thus shows its items at once and a large one shows directories.
- The order is stable, so equal knowledge gives an equal map and the provider can cache it.

## Search

- A search compares the words of a text with each item of the whole tree, on this computer and without a model. A rare word weighs more than a common one, and a name more than a sentence, and a sentence more than the terms. A source file comes before a test file, except when the text is about tests.
- The best matches stand beside the map, at most limits.matches, and each source can have a third of them. They guard against a wrong turn at the top: an item is reachable from its own words also when no branch above it suggests it.

## Selection

- A step shows the model the map and the matches, or the branches that it opened. The model answers with its choice, and names the branches that it wants to see before it decides. It can open several at once, and they share limits.step lines, so a step shows the branches below them too when lines remain. The selection ends when it opens nothing, or after limits.steps.
- Two equal walks start together, because one answer often leaves out what another has. The selection keeps the choices of both, those that both made first. When one fails, the other stands. An overview of certain branches wins over an overview of everything.
- Each step continues the same request, so a provider can cache the steps before it. The last valid choice of a walk stands when a later step fails.
- The rules of [InstructionLibrary.assistance](./ChatGuidance.md#assistance) apply: when it runs, what an answer can hold, and what a failure does.
- A choice of a branch that has no text of its own means its contents.

## Delivery

- Chosen items come with the message, each in the form that serves a first step: guidance as its selection says; a declaration with its resolved text; a source file, whole when it is short, else its outline with line numbers; a document, whole when it is short, else its headings; a skill, whole when it is short, else the instruction to load it; a dependency with the place of its source and its documentation.
- What does not fit the share of the message is named with the tool that reads it.
- Each chosen entry says whether it is whole. The agent learns that a whole entry needs no second read, and that the choice is a start and not a limit of its work.
- The contents of a branch for the user come with the branches below it, as far as limits.step lines reach. A branch that does not fit says how to read it.
- A file that comes whole counts as a read for an edit. An outline does not.
- The items are context and not work: no declaration or file enters the scope of the work because it was chosen.

## Roles

- The author gets the selection of each message.
- The implementer gets its own selection at a handoff, from the resolved specification of the work and the brief, and never from the conversation. The declarations that the task already holds are not repeated. A repair of the same work reuses it.
- The reviewer gets the items of the selection of the implementation with their state at the start of the review, and makes no request. [ImplementationLifecycle.independence](./ChatExecution.md#independence) stays.

## Freshness

- The harness compares the size and the time of each file before a selection, and reads again only the files that changed. The specification compiles again only when one of its files changed. The library enters again only when it changed.
- The tree builds in the background when a session starts. A message waits for it only briefly, and goes on with the parts that are ready.

## Implementation

- crates/piton-chat-core/src/tree.rs
- crates/piton-chat-core/src/selector.rs
- crates/piton-chat-core/src/deliver.rs
