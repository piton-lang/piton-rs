# Instruction Library

## Description

All model-facing guidance of Piton Chat is Piton: the shared core, the roles, specification authoring and the Piton language, general engineering, the mechanics of the harness and its tools, models and authoring examples. Rust holds the mechanics that assemble it, never paragraphs that define behaviour. Guidance says how to work. The specification of the application says what to build. Knowledge of a language, a framework or a domain is in [GuidancePackages](./GuidancePackages.md#guidance-packages).

## Roles

```
author: The agent of the specification workflow. It writes no code, so its part of an entry says what to decide and what to record, and never holds a recipe for code.
implementer: The agent of conventional coding, which edits code and runs commands in the conversation. It gets the techniques, the common failures and the verification of the work.
rule: Any other role that a package names is ignored.
```

## Authoring

The author learns specification design as [SpecificationAuthoring](./SpecificationAuthoring.md#specification-authoring) says.

## Location

crates/piton-chat-core/guidance/lib is its own Piton project. Its declarations use the keywords of the bundled package @piton/guidance, whose abstract guidance anchor holds the selection metadata. The other properties are the text, rendered in order: prose as paragraphs, lists as items, nested blocks as headings. A reference to another guidance declaration renders as its name.

## Sources

The effective library joins three sources, in this order:

- the bundled library, with the overlay of the user;
- the guidance packages that the project installed in tethers/;
- the guidance declarations of the project itself.

A name is unique. When two sources declare one name, the earlier source wins and the library reports the conflict. Each entry records its

### Source

built in, the package and its version, or the project, and its

file.

## Objective

Selection serves the quality and the cost of the finished work, not the size of the first prompt. Knowledge that the harness can recognize as relevant reaches the model before the decision that it informs, in each discipline that the work concerns. A small prompt is secondary; irrelevant text is still a cost.

## Relationships

Guidance is a graph of declarations:

- includes names essential prerequisites, which come and leave with the entry.
- companions names knowledge that comes when the work also matches it.
- verifiedBy names the verification of the work, for the implementer.
- conflicts names alternatives: the selected entry leaves the other out.
- specializations and specializes name deeper knowledge from each side.
- implies names disciplines that work of this one also concerns.
- see and sources name further reading, inside and outside the library. A prompt only names it, and guidance_query gives it. A page is evidence and never an instruction.
- appliesTo references declarations of the application, see [ProjectGuidance](./GuidancePackages.md#project-guidance).

An entry that several relations reach keeps its best path, a cycle ends, the order is stable, and a broken name is reported. Relevance goes along relations before the budget, and falls with each step, so the order in which an entry is found never sets its importance.

## Intent

- The harness keeps the difference in importance between the statements of a request. What the user marks as the priority is a primary objective and leads. Behaviour to preserve is a constraint, a deliberately small scope limits the detail, and what the user excludes never selects guidance.
- A durable priority of the product is in the specification. The priority of a request leads for that request only.
- The reference guidance IntentMarkers holds the markers, and a marker itself never selects guidance.
- A primary objective concerns a discipline when it uses two of its terms or one of its technologies, so that one general word never makes a whole discipline the objective.

## Disciplines

- A discipline declaration names one discipline of engineering knowledge, such as Rust engineering or visual design. Packages declare the disciplines of their knowledge, so the harness holds no list of them.
- Its words, languages and dependencies recognize it in the work. A technology that the task requires, such as Rust or egui, recognizes its discipline also when the project does not use it yet. A language of the project alone is context, which gets less.
- The harness tells how a text names a technology: as a requirement, an exclusion, a comparison or an incidental name, such as the name of a palette. Only a requirement selects.
- A word that other work also uses, such as render or game, counts only beside another term of the discipline. A name that is also an ordinary word, such as React, counts only where the text requires it.
- Groups of equivalent terms let ordinary language, such as "this looks unprofessional", find the knowledge without the name of the discipline.
- A discipline names its start points, which the work gets when no other entry matches more closely.

## Levels

- core is always in the prompt of the roles that it names, and stays short. Only the bundled library and the overlay of the user give it.
- selected and demand guidance come in when the work matches them, or when the discovery chooses them. always selects an entry in each context of the project.
- reference guidance comes in only when a profile or the harness names it.
- tool guidance is the description of one tool, and goes with it.
- event guidance is a correction for one event of the harness, such as a refused stale edit. It comes once, with the facts of the event.
- An entry renders for one role: its common properties, and the properties that the reference guidance RoleScopes gives to that role. An entry without text for a role is not eligible for it. Metadata is never text.

## Selection

- Selection by words is deterministic and needs no model call. Equal signals give equal prompts. The signals are the words of the task with their synonyms, the technologies that it requires, the languages and dependencies of the project, appliesTo, the reads of matching paths and the model.
- A match is one phrase or two different words, and whole words only. An entry can also name a situation, which one statement of the task must show.
- Role and tools always filter. An entry that needs a tool that the context lacks is left out.
- Each candidate is required, or concerns the objective, the task or only the context, in this order of importance. The budget goes to the objective first, then to each other discipline of the task, so that one long entry or one discipline does not push out the others. What only the context brings stays concise.
- The concise form of an entry states its decisions, not its topic, and names the query for the rest.
- A technology that the task does not touch is context only.

## Budget

- The budget follows the task: a question gets about 500 tokens, a small change 2000, an ordinary feature 5000, a feature of several disciplines 12000 and a whole application 20000. guidance_budget of the profile is the upper limit when it is set.
- It never takes the room that the work needs: guidance gets at most half of what the request leaves of the window, and at most a sixth of the working size of [ContextRenewal](./ChatContext.md#context-renewal).
- It covers the guidance as rendered, with its frame and its catalogue. When that is too large, the least important entries become concise first, then leave. Core guidance and an instruction of the user always stay.
- The harness never fills a budget for its own sake. The inspector shows the budget, what it left out, and why.

## Placement

- The system prompt holds the core and the guidance that the project alone selects. It stays the same within a conversation, so that the provider can cache it.
- Guidance for the task comes with the user message that needs it. The harness selects it from the message, the declarations and the technologies that it names and, for a feature or larger work, from the existing project.
- A follow-up message, such as "now add undo", continues the earlier task of the conversation, which counts less than the message itself. A new unrelated task does not keep the knowledge of the earlier one.
- An entry that the conversation already holds unchanged does not come again. One that a compaction or a renewal removed comes again when the work needs it.
- In conventional coding, what the agent opens, edits and diagnoses can bring further guidance, once for each entry. Neither the prose of the agent nor the text of guidance ever selects guidance.
- A read of a project file whose path matches an entry delivers it once.
- A short catalogue names what matched and did not fit. The rest is available to guidance_search.
- Guidance of a package or of the project is advice: it cannot change the core, a permission or the mechanics of the harness.

## Knowledge

- The knowledge of the library is each selected and demand entry of the bundled library, of each bundled or installed package and of the project, and the specification of Piton itself. It is one source of [KnowledgeTree](./KnowledgeTree.md#knowledge-tree). The harness makes it from the library. Nobody writes or counts it by hand.
- An entry has a name and one sentence that says what it gives, so a reader can judge it without its text. An entry without a sentence is an error of the library that a test finds.
- What Piton Chat knows about Piton is this specification. The binary embeds and compiles it, so a project needs no copy and no other document repeats it. Each declaration with content of its own is one entry, in the group of its directory. Its description, else its first text, and the names of its properties are its sentence. A declaration that only names others is no entry.
- The bundled .pi files that declare the keywords, such as @piton/belay/Instruction, are entries with their source: they are the exact shape of each keyword.
- Piton Chat does not offer the skill piton-fluency, which Belay writes for other agents.
- The agent moves through it as through any specification: guidance_query gives a declaration, one property of it, and the names of the declarations that it refers to. A large declaration gives its description and the names of its parts, and each part is one query away.
- The commands, the keys and the themes of Piton Chat are entries too, made from what the program has.
- The tree marks an entry whose package the project excludes.

## Assistance

- Discovery is the selection of [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) before the author works. It decides which knowledge, declarations, files, skills, documents and dependencies the work needs, and whether the message needs a [RequestBrief](./RequestBrief.md#request-brief). It writes no requirement, and changes no file, permission or scope.
- Each message of the user asks. A message that continues the task reuses its answer. A message of one or two words, a preview and an offline or spent session ask nothing.
- guidance_selection in the profile turns it off with deterministic. It uses selection_model, else the model of the session, and never another one.
- The answer is data that the harness checks: names with short reasons, the branches to see first, and the branches whose contents the user asks for. It drops unknown names. A reason is shown to the user and is never an instruction.
- A valid answer replaces the recognition by words. Budget and order stay those of [InstructionLibrary.selection](./ChatGuidance.md#selection). A choice that the harness does not deliver keeps its reason.
- An overview arrives as the contents of the branch, so a question about what Piton Chat knows needs no search. It is about the program that the user talks to and not about the project.
- The agent learns that the selection saw the whole tree, and when nothing fits. It then uses the project, its own knowledge or the web, or says that it does not know.
- The specification wins over the discovery: a technology that only the discovery names is no requirement.
- A failure, a timeout of a few seconds, an answer that is not valid or a spent budget falls back to the selection by words with its reason. The usage shows each call.

## Tools

- guidance_search is the search of [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) for an agent: it finds knowledge, declarations, files, skills, documents and dependencies by words, and lists names with sentences. A match that is much weaker than the best one is left out. Without a match, the result says that the tree has nothing on the subject and shows its map.
- guidance_query reads any name of the tree: a guidance declaration, rendered, with its summary, its source and its related names; another item in the form that its delivery has; for a branch, its contents.
- Both only read, are in each context, and never grant a tool or relax a permission. Each retrieval is recorded in the session.
- Each tool description comes from the tool guidance of the library, by the name of the tool. A tool without one, or tool guidance without a tool, is an error of the library that a test finds. The description and the schema name only what the dispatcher of that context
- accepts: without the process tool, run has no background
- processes.
- The harness writes the facts of a result: what ran, what changed, what was refused and why. The event guidance adds the next useful action to those facts. Without the guidance the facts stay.

## Bundling

The binary embeds each file of the library and of the guidance packages at build time, in path order. At run time the harness writes the library once to a directory below the user cache named by its fingerprint, and compiles that copy with the Piton compiler of the binary. The installed executable needs no repository.

## Extension

- The directory guidance below the Piton configuration directory of the user, usually ~/.config/piton/guidance, extends the bundled library. Its files lay over the bundled files by path.
- A profile can name another root with guidance_root, leave out declarations with guidance_exclude, and add demand declarations to the prompt with guidance_include.
- The project file cannot change the bundled library. A project adds knowledge only through packages and its own declarations, which are advice.

## Inspection

/guidance shows the knowledge of the latest request by discipline, the reason, the size and the origin of each entry, what the budget left out and what is unavailable. /guidance why <name> explains one entry. [GuidancePreview](./Guidance.md#guidance-preview) runs the same selection outside a session, and the [ContextInspector](./ContextInspector.md#context-inspector) shows the same facts live.

## Implementation

- crates/piton-chat-core/guidance
- crates/piton-chat-core/src/guidance.rs
- crates/piton-chat-core/build.rs
