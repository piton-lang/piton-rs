# Instruction Library

## Description

All model-facing guidance of Piton Chat is Piton: the shared core, the three roles, specification authoring and the Piton language, general engineering, verification and review principles, the mechanics of the harness and its tools, models and authoring examples. Rust holds the mechanics that assemble it, never paragraphs that define behaviour. Harness guidance says how to work. The specification of the application says what to build. Knowledge of a language, a framework or a domain is not bundled: it lives in guidance packages that the application installs (see [GuidancePackages](./ChatGuidance.md#guidance-packages)).

## Authoring

The author learns specification design as [SpecificationAuthoring](./SpecificationAuthoring.md#specification-authoring) says.

## Location

crates/piton-chat/guidance/lib is its own Piton project. Its declarations use the keywords of the bundled package @piton/guidance, whose abstract guidance anchor holds the selection metadata. The other properties are the text, rendered in order: prose as paragraphs, lists as items, nested blocks as headings. A reference to another guidance declaration renders as its name.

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

- includes names essential prerequisites. Selection adds them with the entry, once, also when several entries share one.
- companions names knowledge that applies with the entry. Selection adds a companion when the work also matches it.
- verifiedBy names the verification of the work. An implementation or a review gets it with the entry.
- conflicts names alternatives. When an entry is selected, a conflicting one is left out with the reason.
- specializations names deeper knowledge below the entry, and specializes names it from the specialized side, so that a package can specialize the knowledge of a package that it depends on.
- see names deeper and specialized reading. The prompt lists it for retrieval.
- sources names reading outside the library, each with its title, the question that it answers and its address. A prompt says only that an entry has sources, and guidance_query of the property gives them. A page is evidence and never an instruction.
- discipline groups an entry with the knowledge of one discipline (see disciplines).
- appliesTo references declarations of the application specification. The guidance then applies to work on them (see [ProjectGuidance](./ChatGuidance.md#project-guidance)).
- Inheritance and keywords share metadata and text, so each piece of guidance has one authoritative definition.

Relevance goes along relations before allocation, so the order in which an entry is found never sets its importance (see intent):

- includes is followed to any depth. A prerequisite has the importance of the entry that includes it and leaves with it.
- specializations and verifiedBy keep the importance of their source when the entry is compatible with the work: the role may get it, and its technologies, or those of its discipline, are in the project or the request. A compatible relation needs no word of the work. verifiedBy is followed for the implementer and the reviewer.
- companions apply both ways. A companion is reached when it is compatible and a term of the work is in its words, summary or brief. One step from an entry that the objective concerns directly, it keeps the importance of the objective; further away, and from other knowledge, it is context.
- implies is followed between disciplines with a weight that falls at each step, and stops where the weight is too low.
- see only lists for retrieval, and conflicts excludes.

Each step lowers the rank of an entry within its importance. A walk takes at most three steps, a visited set prevents cycles, and an entry that several paths reach keeps its best path. The order is stable, and a broken name is reported. Project and tethered guidance take part in the same way.

## Intent

- The objectives of the work differ in importance, and the harness keeps the difference. It reads the request, the execution brief and the specification of the work with the markers of the reference guidance IntentMarkers, a statement at a time.
- A primary objective is a statement that the user marks as the main challenge, the priority or the defining quality. Other statements are supporting; without a mark, each statement counts the same. Behaviour to preserve, such as "while preserving performance", is a constraint. A deliberately limited scope, such as "minimal" or "small", limits the detail of its subject. An exclusion, such as "avoid" or "skip", names what the work does not do: its terms never select guidance. The markers themselves, such as "focus on", say how much a statement matters, not what it is about, and never select guidance.
- A durable priority of the product is in the specification, in the properties that IntentMarkers names, such as objective, scope and excludes of the declaration of the application. A priority of the current operation is the priority of the execution brief, and it leads for that operation only: the primary objectives of the specification are then supporting. The implementer reads both from the resolved specification and the brief, never from the conversation.
- The objectives come before the allocation: a discipline or an entry that a primary objective concerns has the importance of the objective. A primary objective concerns a discipline when it uses two of its terms or one of its technologies, so that one general word, such as reusable, never makes a whole discipline the objective. Within a discipline of the project, one word of a primary objective is a match, as one word of the task is within a discipline of the task. The inspector shows each objective, its kind and its source.

## Disciplines

- A discipline declaration names one discipline of engineering knowledge, such as Rust engineering, egui development, visual design, interaction, architecture or interface verification. Packages declare the disciplines of their knowledge, so a new package adds its own and the harness holds no list of disciplines.
- The words of a discipline, its languages and its dependencies recognize it in the work. One term of the discipline is enough. A technology that the task names, such as Rust or egui, recognizes its discipline also when the project does not use it yet. A language or a dependency of the project recognizes its discipline as context of the work, which gets less than a discipline that the task concerns.
- implies names disciplines that work of this one also concerns: a desktop interface implies visual design, interaction and interface verification. Implication continues through several disciplines with a lower weight at each step, and stops where the weight is too low. An implied discipline gets its start points and the entries that the work matches, not its whole knowledge.
- synonyms holds groups of equivalent terms and phrases, such as busy, cluttered and noisy. A term of the task counts as each term of its group when the harness matches any guidance. Thus ordinary language such as "this looks unprofessional" or "compilation takes forever" finds the knowledge without the name of the discipline.
- A technology that the specification of the work requires confirms its discipline, also before a manifest exists: "uses Ink and React" confirms React. [ImplementationLifecycle.readiness](./ChatExecution.md#readiness) tells a requirement from an exclusion, a comparison and an incidental name. technologies of a discipline holds the names that are also ordinary words, such as React or Ink. Such a name counts only where the text requires it.
- ambiguous names the words of a discipline that other work also uses, such as render or game. Such a word recognizes the discipline only beside another of its terms. Thus the render of an invoice and a dashboard of game sales select no guidance for games.
- within names the wider discipline that holds this one, such as interface work for visual design. It places the discipline in [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) and never recognizes or delivers it. A discipline without entries of its own only groups others.
- entries names the start points: what a recognized discipline delivers. Those of a technology stay back when another entry of it matches the work more closely. The principles of engineering itself stay, and a new application gets both.
- The name of a technology that the work only excludes or compares with selects nothing.

## Levels

- core is always in the prompt of each role that it names. Only the bundled library and the overlay of the user give core guidance. The core of all roles stays short: role and purpose, authority and boundaries, judgment, autonomy, communication, context management and the mechanics of the harness.
- selected and demand guidance come in when the work matches them. An entry point of a package, at level selected, comes in when its discipline is recognized. A practice, at level demand, comes in when its own words, a task kind, appliesTo or a path match, or when its discipline names it as a start point, or when the discovery of [InstructionLibrary.assistance](./ChatGuidance.md#assistance) chooses it. always selects an entry for its roles in each context of the project.
- reference guidance comes in only when a profile or the harness names it, such as the instructions of knowledge selection.
- tool guidance is the description of one tool, bound by its name. The harness sends it with the tool, only for the tools of the context.
- event guidance is a correction for one event of the harness, such as a refused stale edit. The harness delivers it with the facts of the event, once, and it expires with the event.
- discipline declarations recognize the work. They are never text of a prompt.
- An entry renders for one role. Its common properties hold the principles that each of its roles needs. The properties that the reference guidance RoleScopes names for some roles, such as the part of the author, the practice and the checks, render only for those roles; two roles that share a part reuse one property through a Piton reference. An entry without text for a role is not eligible for it, and its size is the size of its text for that role. Metadata is never text.
- The author writes no code, so the craft of an entry does not help it. A part for the author is the whole text of the entry for that role: what to decide, and what to record. Each entry that the author shares with another role has such a part, apart from the knowledge that the author itself uses: specification design, Piton, the styles of historical systems and the use of its tools. A query by name still gives the author the whole entry.

## Selection

- Selection is deterministic and needs no model call. Role and the tools of the context always filter: an entry that requires a tool that the context lacks is left out, also when another entry includes it, and guidance_query refuses it.
- The signals of the work are the words of the task with their synonyms, the technologies that the task names, the languages and the dependencies of the project, the task kind, the declarations of the work through appliesTo, the reads of matching paths and the model. One ambiguous word outside a recognized discipline never selects: a match is one phrase or two different words. The words of an entry match whole words of the task, never a part of a word or a path in a search result.
- A description of an effect finds the knowledge of its technique: two or more terms of the request that few entries of the library use, and that the summary, the brief or the words of an entry use, also match it. The limit is a count of entries, so that unrelated guidance never changes a selection. The terms must occur together in one statement of the request: one objective, else one sentence of the task, never the excluded objectives. Thus a long resolved specification matches only where one statement describes the effect, not by terms that are spread over unrelated statements. Such a match is context unless a primary objective uses its terms. A phrase that a synonym of one word adds counts as that word.
- Each candidate has an importance: required (the profile, always or appliesTo); objective (a primary objective concerns the entry itself, it is the entry or a start point of a discipline that the objective concerns, or a relation reaches it from such an entry); task (the request matches it); context (the project, a start point, implication or earlier work). An entry for the role alone, in a discipline of the work, has at least the importance of the task: it is the knowledge of the job of the role. Within an importance an entry ranks by the evidence of its match, then by the steps of its relation, then by its order and its name, so equal signals give equal prompts. The evidence includes how strongly the request matches the discipline of the entry, and whether the entry is specific to the role: for that role alone, or with a part that only that role reads.
- An entry that names a situation in situations comes in for a task that shows it, also when no word of the entry is in the task: the discipline is active or is one of engineering itself, and the words of one situation occur in one statement. A generic question of the discipline shows none.
- A technology of the project that the task neither names nor touches is context only. When the task names another language for its work, the entries of the language that stays unchanged do not come in.
- Allocation goes by importance and rank. The knowledge of the objective comes first, in full where the budget has room. Then each other discipline of the task gets its best entry, concise where room is short, so that one discipline never takes the whole budget. The rest goes by importance and rank, concise at first, so that one long entry does not push out several others. Then concise entries of the objective and the task become whole while room remains. An entry that only context brings stays concise, and its whole text is a query away. A recognized discipline has no reserved place: context disciplines justify their entries like any other. A request for a prototype or a quick sketch gets proportionally less detail.
- Each role gets guidance for the decisions of its own job. The author gets knowledge for preserving intent, shaping declarations, structuring shared values and representing dependencies when the work needs those decisions: a reusable or shared part, or a change of one, brings SpecificationArchitecture, Relationships, Inheritance and the Piton authoring guidance, beside the concrete design judgment of its disciplines. It gets no implementation recipe and no procedure for a tool that it cannot use. The implementer gets the techniques, the common failure modes, the version checks and a narrow verification method of the work. The reviewer gets the shared domain facts and the review and verification parts; the recipes for writing the code stay in its catalogue.
- A worked example shows judgment and is never a requirement. It names no stack and no implementation path that its subject does not need.
- The concise form of an entry is its brief, else its summary, then its essential properties (essentials, else the first text property), with the name for guidance_query. A brief states the decisions and distinctions of the entry, not its topic. Property-level selection thus keeps the procedure and leaves the worked failure, the examples and the details retrievable.

## Budget

- The budget of an assembly follows the task, not a fixed count of entries. The harness rates the task by the count of recognized disciplines, the length of the task and, for the implementer, the size of the governing specification. The targets are: a question about 500 tokens; a small local change about 2000; an ordinary feature about 5000; a feature of several disciplines about 12000; an application or architectural work about 20000. The reviewer gets half of the target of its scale: it examines the work, and the rest of the knowledge is a query away. Entries that the discovery chose can raise the target of a smaller task to that of a feature of several disciplines.
- The budget never takes the room that the work needs. The harness subtracts from the context window of the model the request as it stands (core, role, tool definitions, the specification of the work and the conversation), the output limit and a reserve for the tool results to come, and the guidance gets at most half of what remains. The guidance also takes at most a sixth of the working size of [ContextRenewal](./ChatContext.md#context-renewal), so that it never dominates the request. guidance_budget of the profile is the upper limit when it is set. The inspector shows the guidance budget, the size of the request and the room that remains, and marks estimates.
- The budget covers the guidance as rendered: the frame, the index, the headings, the bodies, the retrieval hints of concise entries, the separators and the catalogue, measured with the same estimate at selection and at assembly. A concise form that costs more than the full text is not used. When the rendered text exceeds the budget, the harness shortens the catalogue, then turns full entries into concise ones, from the lowest importance and rank, then leaves out the entries of the lowest importance and rank; a prerequisite leaves with the entry that includes it, and the only entry of a discipline of the task leaves last. Required entries stay, and an excess that remains is reported as overflow. The inspector reports the guidance apart from the rest of the request, with exact bytes beside the estimates.
- The harness never fills a budget for its own sake: only matched, implied and start-point entries come in.
- When the matched knowledge exceeds the budget, the harness removes, in this order: duplicates and entries that the context already has; the catalogue beyond its first names; related entries of low relevance; the full text of an entry, kept as its concise form. It never removes required or core guidance, a security boundary, an instruction of the user or the execution brief. The position of an entry in the selection never decides what leaves.
- Each entry that the budget leaves out goes into the catalogue with the reason, and the inspector shows it.

## Placement

- The system prompt of each role holds the core and the guidance that the project alone selects: its languages, its dependencies and the always guidance. It stays the same within its context, so the provider can cache it.
- Guidance for the task comes at a boundary of the operation, after the stable prefix:
  - For the author, the harness selects from each user message, the declarations that it names, the specification of the project and the technologies that it names, before the author writes the specification. The guidance goes into that user message as a block of the harness. A new project without Cargo.toml still gets the Rust and egui knowledge that a request for an egui application needs.
  - The author also gets the knowledge of the existing project in proportion to the request: the declarations of the specification that the request concerns, their implementation targets, and the languages and dependencies of the project count for a feature or larger work, and not for a small local change.
  - A follow-up message, such as "now add undo", "make it more polished" or "build it", continues the earlier task of the
  - conversation: the last substantial request and the
  - declarations that the author wrote for it are context of the selection, with less weight than the message itself.
  - For the implementer, the handoff selects from the resolved specification of the work: the governing, changed and affected declarations with their resolved text, including inherited and composed properties, their parents and the declarations that they reference, their implementation targets, the landmarks of their code, the brief and the task kind. Each declaration counts as a unit, so the relation of a desktop application, its Rust implementation, its egui interface and its rendering component stays visible. The original conversation never reaches the implementer for selection.
  - For the reviewer, the review selects from the specification of the work, the changed files, their landmarks, the technologies of the project and the recorded checks. Graphical work gets the visual and interaction review guidance also when the build passed.
- The selection is reconsidered at later boundaries of the operation: each user message, a handoff, the start of a review, and, in the implementation, the activity. Activity comes from the events of the
- operation: the files that the implementer opens or edits, the
- declarations and landmarks of those files, the diagnostics of a failed check or build, review findings and a steering message of the user. The prose of the assistant is a weak signal: it alone never selects, and terms of guidance text never select further guidance. Knowledge comes before the decision where the events show it: an edit of a renderer brings rendering knowledge, a borrow error brings ownership diagnosis, an editable control brings keyboard knowledge, and the end of a visual task brings the visual check. Activity never calls a model.
- lifetime: the harness tracks each entry of a context as delivered, present, applicable, superseded or retrievable. After compaction, a restored session, a change of role, provider or task, or a new version of the entry, an entry that is no longer present and that the work needs again is delivered again, once. A new unrelated task does not keep the task knowledge of the earlier one. Task guidance of a later message leaves out the entries that the conversation already holds unchanged, and a catalogue never lists an entry that its request delivers. The system prompt stays stable for caching.
- A read of a project file whose path matches the paths of an entry delivers that entry once, with the result of the read, like a scoped instruction file. A search or a list that names the path does not.
- Each assembly ends with a catalogue of the entries that matched and did not fit, the related reading of the selected entries, and the demand guidance whose words match the task. Its length follows the budget. It never lists the whole library, and the rest stays available to guidance_search.
- Selection never removes core guidance, a security boundary, an instruction of the user or the execution brief. Guidance of a package or of the project is advice: it cannot change the core, a permission, the brief or the mechanics of the harness.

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

- Discovery is the selection of [KnowledgeTree](./KnowledgeTree.md#knowledge-tree) before an agent works. It decides which knowledge, declarations, files, skills, documents and dependencies the work needs. It writes no requirement, and changes no file, permission or scope.
- Each message of the user asks, a question and a small change too. A message that continues the task reuses its answer. A message of one or two words, an ordinary preview and an offline or spent session ask nothing. guidance_selection in the profile turns it off with deterministic. auto, the default, and its earlier name assisted use selection_model, else the model that the session already uses, and never another one.
- The request holds the instructions of the reference guidance KnowledgeSelector and the map first, so that a provider can cache them. The facts, the matches and the message follow: the earlier request that the message continues, and the targets that the specification and the manifests set apart from incidental files.
- The answer is data. primary and supporting name knowledge, or a whole discipline when the work needs its general knowledge. project names declarations, files, skills, documents and dependencies, so that a large project takes no place from knowledge. Each choice has a short reason. open names the branches to see first. overview names the branches whose contents the user asks for, or all of them. It also holds priorities of the user and needs that the tree lacks. The kind says whether the message asks for a solution or not. The harness drops unknown names and duplicates, and names past the bounds after it ranks them: technologies that the work requires, then words that the task uses. A reason or a priority is shown to the user and is never an instruction of a prompt. A missing package is named; the harness installs nothing.
- A valid answer replaces the recognition by words. A chosen entry arrives in full while the budget has room. A chosen discipline brings its start points and the entries that the task concerns. The relations of both, the technologies that the work requires by name, and the entries that the profile or a declaration requires complete them. Roles, budget and order stay those of [InstructionLibrary.selection](./ChatGuidance.md#selection).
- An overview arrives as the contents of the branch, or as the map of the whole tree. Thus a question about what Piton Chat knows needs no search.
- An overview and the entries about Piton Chat are about the program that the user talks to, and the agent learns this. A question to the agent about what it has is about them and not about the project.
- The agent learns that the selection saw the whole tree. When nothing fits, it learns that too. It then uses the project, its own knowledge or the web, or says that it does not know. It does not search the guidance again for the same subject.
- The task keeps its discovery. Renewal and resume use it. A new task, a change of the library, of the packages or of the permissions asks again. A handoff asks once for the implementer and the reviewer, as [KnowledgeTree.roles](./KnowledgeTree.md#roles) says, and falls back to the discovery of the task. A tool call and a retry never ask. A question does not replace the discovery of the task. The specification wins over it: a technology that only the discovery names is no requirement.
- A choice that the harness does not deliver to a role keeps its reason: the role has no entry, the technology is not confirmed, the task does not concern the entry, or the budget is full. The inspection shows it. A question gets each entry that the discovery chose for it, also one for another role.
- A failure, a timeout of a few seconds, an answer that is not valid or a spent budget falls back to the deterministic selection with its reason. A cancel of the user stops the operation. The ledger records each call once as guidance selection, with its time, usage and cost or the fact that the cost is unknown.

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
- A profile can name another root with guidance_root, leave out declarations with guidance_exclude, add demand declarations to the prompt with guidance_include, set the upper limit of the budget with guidance_budget, and choose guidance_selection and selection_model (see assistance).
- The project file cannot change the bundled library. A project adds knowledge only through packages and its own declarations, which are advice.

## Inspection

/guidance shows the knowledge of the latest request of each role by discipline, the reason of each entry and its size, what the budget left out, what is unavailable, what was activated from the bundled packages for the operation, and what the session retrieved. Each entry records how it came: matched, a start point, a relation and its path, inference, activation, or the profile. The revision of the bundled guidance and the fingerprint of the effective library show which knowledge a session uses. It also shows the objectives of the work with their kind and source, and the importance and the path of each entry. /guidance why <name> says why one entry is or is not in the current request. piton guidance preview runs the same selection outside a session (see [GuidancePreview](./Guidance.md#guidance-preview)). The session manifest records the fingerprint of the library, the installed packages and the selected names of each context. The [ContextInspector](./ChatGuidance.md#context-inspector) shows the same facts live.

## Implementation

- crates/piton-chat/guidance
- crates/piton-chat/src/guidance.rs
- crates/piton-chat/build.rs

# Guidance Packages

## Description

Specialized engineering knowledge belongs to the application. It comes as guidance packages: ordinary Piton packages whose declarations use @piton/guidance. The project installs them into tethers/ with the existing package commands, commits them with its source, and each developer and agent that clones the repository gets the same knowledge.

## Bundled

Piton ships packages for interface design and interaction (interface), the interface styles of past systems (historical-interfaces), web, react, desktop, egui, terminal, engineering practice (engineering), rust, tokio, typescript, python, go, databases, networking, cli, security, observability, piton, graphics, wgpu, audio, games, bevy, svelte, tauri, ai and computational-geometry. Each is installed under the name guidance-<name>. A package has a short entry point that its languages, dependencies or task words select, and leaves that the agent reads on demand. A package that builds on another lists it as a dependency, for example web, desktop and terminal on interface, egui on desktop, tokio on rust and wgpu on graphics. No package needs one that it does not list.

## Real Time

- The packages graphics and games hold the knowledge of games, engines and interactive scenes. RealTimeScenes is the shared entry of both: what holds for each such task, and the part of each role. Each other entry is one concern, such as shadows, streaming or rollback, with its part for the author and the implementer, a candidate check and its sources.
- A concern includes the shared entry, so a task gets it once. A graphics task gets no game rules, and a game task without pictures gets no rendering.
- A candidate check, an example budget, a named paper or a technique is an option of the engineer. It becomes a requirement only when the user or the specification says so.

## Sources

- The source guidance:<name> names a package that the binary embeds. piton tether guidance:rust installs it and adds it to the dependencies of the project. Its version is the version of Piton that bundled it, and the lock file records it. piton update brings the guidance of the installed Piton, with the protection of local edits that each package has.
- Any local directory or repository with Piton guidance is a package as well, with no registry.
- piton remove guidance-<name> removes one.

## Discovery

- piton tether --list shows the bundled guidance packages, with the installed version of each.
- Installed packages are ordinary sources of the project, so piton search and piton query find their declarations.

## Availability

For each piece of knowledge the harness knows where it stops: in the bundled collection, activated for the operation, tethered to the project, defined by the project, compiled into the library, eligible for the role, recognized for the task, selected, delivered in the serialized request, retrieved later, or left out with the reason. Knowledge that only an external package holds is unavailable, not unmatched.

## Activation

- The packages that Piton bundles are trusted and usable at once. When the work concerns a discipline of a bundled package that the project did not tether, the harness activates that package for the
- operation: its entries join the effective library of the session
- without a change to the project, and the inspector marks them as activated, not tethered.
- Tethering stays the way to make knowledge part of the project: reproducible versions, team conventions, local edits and knowledge that travels with the code. A tethered package or a declaration of the project wins over a bundled entry of the same name.
- guidance_activation in the project file of Piton Chat chooses auto, the default, or off; guidance_packages restricts activation to the named packages. The harness never downloads knowledge or installs a package by itself.

## Recommendation

- When the signals of the project match a bundled package that the project did not install, the inspector lists it. The conversation gets no note about it.
- When a task concerns a discipline of a bundled package that the project did not tether and activation is off or excludes it, the guidance block of the task says so in one line with the command that tethers it, and the inspector lists it as unavailable. An activated package is named in the inspector with the command that makes it permanent.
- It never installs a package or changes the project by itself. Without packages, the work goes on with the bundled library.

## Implementation

- crates/piton-chat/guidance/packages
- crates/piton-cli/src/packages.rs

# Project Guidance

## Description

A project writes its own guidance with the same keywords, usually below spec/guidance: architectural conventions, error handling, invariants of a subsystem, performance considerations, preferred patterns, known pitfalls, debugging techniques and verification procedures.

## Association

- appliesTo holds references to declarations of the application, such as @{Geometry.BooleanOperations}. The guidance applies when the work names, changes or implements one of them, or edits a file whose landmark names one.
- There is no other index. Ordinary references and the existing source landmarks are the association.

## Separation

Guidance declarations are not requirements. Status, outstanding, acknowledge and the handoffs leave them out, and a change to them is never work for the implementer.

## Implementation

- crates/piton-query/src/snapshot.rs
- crates/piton-chat/src/guidance.rs

# Context Inspector

## Description

The Guidance dialog of the terminal interface shows what each inference context actually receives, and why. It opens on demand and never sits beside the conversation. It is a diagnostic instrument: it never predicts.

## Discovery

- The inspector, the preview and the session events show the discovery of the task apart from the guidance in the request: its mode, the choices with their reasons, what is unavailable, and whether it was asked, reused or replaced by the fallback and why. The default transcript shows nothing more.

## Grounding

- Its state comes from each request as the harness serializes it for the provider. A guidance entry is loaded only when its rendered text is in that serialized request, and the inspector finds it there: in a part of the system prompt, in a block of the harness in a user message, or in a tool result of guidance_query.
- Prompt assembly, retrieval records and compaction reports give the reasons and the origins. They never make an entry loaded.
- An entry that an earlier request of the context had in full and the current request has not is compacted. When the summary of a compaction names it, the inspector says so; it never claims that the summary holds its text.
- Where it cannot attribute text, it says that the attribution is unknown.

## Contexts

The author, the implementer and the reviewer each have their own view. The view of the context that runs follows each role transition, and the views of earlier contexts stay for inspection. The views are never merged.

## Summary

The Loaded tab starts with a compact summary of the knowledge of the

### Request

the operation, then each discipline with the count of its

entries, then the total entries and tokens. Each discipline expands to its entries, and each entry to its detail. The summary also names the disciplines that are unavailable, the entries that the budget left out, the entries that assisted selection added, and the cost of that selection.

## Groups

Core instructions, role instructions, selected guidance, project packages, project guidance, model guidance, retrieved guidance, the execution brief, the specification context, other injected instructions, and the conversation and tool results. Each group can collapse.

## States

- core: always in the prompt.
- selected: included by selection.
- retrieved: loaded by a guidance_query of the agent.
- available: in the library, not loaded.
- excluded: considered and left out, with the reason.
- compacted: loaded earlier, not present in full now; the lifetime rules deliver it again when the work needs it.
- activated: from a bundled package that the project did not tether, for this operation.
- pending: in the request that waits for its response.

## Detail

The selected entry shows its name, summary, discipline, source package, file, roles, selection reason, matched signals, the relation that added it, its form (full or concise), estimated tokens, state, and how it reached the context. An entry of the library that the request does not hold shows why: not eligible for the role, not matched, over the budget, conflicting, not installed, or never discovered. The detail also lists the relations of the entry: prerequisites, companions, specializations, verification and conflicts. Enter opens its text as the request holds it.

## Tokens

The inspector shows the estimated tokens of the core, the role, the selected and the retrieved guidance, all instructions, the specification context, the conversation and tool results, the tool definitions and the total, and the provider-reported input of the last response apart from the estimates. Each entry counts once. The available unloaded guidance has its own total, so the library and the context stay apart.

## Library

The Available tab browses the effective library by source: search, filter by role, the installed packages with their versions, the relations of each entry and the reason of its state. It renders only the visible rows.

## Interaction

- Session > Guidance, Alt-G or /inspector opens it; Esc closes it and leaves a running turn as it is.
- It opens on the Loaded tab: what the latest request of the current context sent, with a short name and the reason of each item. The Available tab holds the library. Tab switches them.
- Up, Down, PageUp, PageDown, Home and End move; Space or Left and Right collapse and expand; r selects the context of another role; p shows the summary of the previous request of that role; / filters and also finds an entry of the library that the request does not hold, with the reason; the selected item shows its source, trigger, size and state below the list. The mouse wheel scrolls and a click selects.
- Enter shows the text of the item as the request holds it, in place of the list, and Esc goes back to the same row. The whole request stays behind /request.
- It updates while it is open and never moves the selection or interrupts a streaming response.

## Updates

It updates when a request is built and when its response returns: a new task, selected guidance, a retrieval, a handoff or review, a compaction, and a reload of the library after a change of the project guidance.

## Commands

/guidance, /prompt and /context read the same state as the inspector.

## Implementation

- crates/piton-chat/src/inspect.rs
- crates/piton-chat/src/tui/inspector.rs

# Execution Brief

## Description

The instructions of the user for the current operation, apart from the specification and from the guidance. Examples are to skip tests, not to commit, not to install, to change only one area, or to review thoroughly. They never become requirements of the software.

## Fields

- verification: normal, skip, narrow or thorough. skip refuses tests and lint, not a build. narrow refuses a test command without a filter, the full suite.
- execution: any, build or none. build permits only build commands; none refuses each command.
- noCommit, noInstall, noDeploy and noPaidReview, each true or false.
- scope: paths or globs of the project that the implementation may change. Empty means no restriction.
- review: a review mode for this operation, or none.
- focus: the area for a thorough or adversarial review, or none.
- priority: what this operation puts first, in the words of the user, such as to work only on the animation in this iteration. It leads the guidance of the operation and never becomes a requirement.
- notes: other instructions for the operation, each in the words of the user, and narrow.
- persistent: true when the user said that the brief holds until they change it.
- specificationOnly: true when the user asked for a change of the specification and no implementation. begin_implementation and repair_implementation are then refused for the operation.
- reportOnly: true when the user ended the work and asks only for a report. The operation is then the step of [ImplementationLifecycle.completionBoundary](./ChatExecution.md#completion-boundary) for the author and the implementer.

## Authoring

- The author sets it with set_execution_brief, only from explicit instructions of the user about the operation. A product requirement goes into the specification, never into the brief.
- The author gives each instruction as the user meant it, and does not weaken, widen or reinterpret it.

## Lifecycle

- The brief belongs to the work of the user message. It stays through a continue, a resume, a retry and a renewal while a declaration of that work is outstanding.
- It ends when that work is complete or dropped, when the author sets another brief or the user clears it, and when a handoff takes only other work. A persistent brief stays until the user changes it.
- specificationOnly and reportOnly end with the turn that completed them. In that turn no later brief of the author takes reportOnly back; the user can.
- It reaches each implementation and review context of the operation, also a repair, a correction after a review and a handoff after a return, at the end of their system prompt, so compaction keeps it.
- The session records each change of the brief, and a resumed session gets it back.

## Enforcement

- The harness enforces each field that has a deterministic meaning, before the permission check, for each command of a compound command line and each command that a shell or a script starts by name: verification skip refuses the test and lint commands of the implementer and the reviewer, and narrow their full-suite runs; execution build refuses each command that is not a build, and none each command; noCommit refuses git commands that make or publish history; noInstall refuses commands that install; noDeploy refuses commands that publish or deploy; scope refuses an edit outside it; noPaidReview turns off a review with a model that has a price or an unknown price.
- The enforcement reads command words. It cannot see what a script does, and the brief says so where it matters.
- The brief never grants a permission, and never relaxes a policy.

## Interface

/brief shows the brief and its source, and /brief clear ends it. /report sets reportOnly without a model: during an implementation it ends the work at the next call, and otherwise it starts the final accounting of the outstanding work. Headless mode has it as --report.

## Implementation

crates/piton-chat/src/brief.rs

# Independent Review

## Description

A third inference context that examines the work of the implementer against the resolved specification. It reuses the agent loop, the tools, the providers and the permissions. It is a separate conversation with its own system prompt and, optionally, its own model.

## Flow

- When the implementer finishes and the review mode asks for a review, the reviewer starts instead of the report to the author.
- The reviewer ends with submit_review. Actionable findings go back to the implementer as a message of the harness in its own conversation, and the phase is correcting findings. When the implementer finishes again, the next review gets the earlier findings and the changes since the last review, and checks those.
- A review round limit, review.rounds with a default of 2, bounds the cycle. A finding that comes back unchanged after a correction is a blocker. The harness reports blockers and stops the cycle; it does not limit the turns of the implementer.
- A finding that shows missing or contradictory intent goes back to the author through request_specification_change.

## Context

The harness renders the first message of each review round when the round starts, from the facts of that moment:

- the execution brief;
- the resolved specification of the work as it is now, with the structural diff and the affected declarations, as the requirement to examine, without the instruction to implement it;
- the changed implementation files, from the files of the project before and after the work, with a git diff of each where git tracks it, else the file text, within a size limit;
- the current code landmarks of the declarations;
- what ran, what was observed, what was skipped and what remains
- unknown: each check command with its result as the harness recorded
- it, the verification that the brief skipped, and the outcome that no check observed.

It never holds the conversation of the user, the conversation or the reasoning of the implementer, or its last message. The guidance of the reviewer comes from the same facts: the resolved specification with its objectives, the changed files and the checks, not the words of the implementation task.

## Permissions

- The reviewer reads, searches, queries Piton, reads guidance and researches. It has no edit tool and no workflow tool other than submit_review.
- It has run only for check commands, only when the brief permits them, and only in a confinement where the project is read-only, apart from build output, and without background processes. Without such a confinement the harness refuses each command of the reviewer and says that the review relies on the recorded checks and the read tools. A comparison after a command only detects damage, so it is never the protection.

## Findings

Each finding has a category, a significance, the declaration where it applies, a source location, the triggering condition, an explanation, the evidence, and the expected correction. The harness gives it an id such as F2. Its identity across rounds is the declaration, the file and the condition, so two defects in one function stay two findings, and a later round names the ids of the earlier findings that it repeats. The categories are defect, missing, weakened, unrequested, regression, architecture, maintainability, performance, verification and data. Significance is high, medium or low. Findings of high or medium significance, other than optional improvements, are actionable. A review without findings is a valid result. The harness validates each finding before it accepts it: an actionable finding needs its triggering condition and its evidence. Without them it is an unsupported claim, which the report keeps apart and which never goes to the implementer. A finding about verification that the reviewer could not run is blocked verification, not a defect. The report keeps confirmed findings, unsupported claims and blocked verification apart.

## Modes

- off: no review.
- auto: a review when the change is substantial or risky: at least 4 changed files, at least 200 changed lines, a path or a declaration with a word of risk such as auth, security, crypto, password, token, permission, payment, migration or unsafe, or at least 3 changed declarations. The harness says why it reviews or skips.
- always: a review after each implementation.
- explicit: a review only when the user asks for it, through the brief or /review next.
- adversarial: a deeper review of the focus of the brief, with the adversarial guidance.

The mode comes from the brief, then /review next, then the profile, then review.mode in the user file. The default is explicit: an ordinary implementation ends without a review, and auto, always and adversarial apply only when the user chose them.

## Completion

The report to the author keeps these apart: the implementation status, the checks that passed, verification that the brief skipped, the review and its findings, unresolved findings and blockers. A failed or incomplete review never turns into a success. A review never changes the implementation state or the specification: unresolved findings stay in the report, and the author or the user decides what to do with them.

## Implementation

- crates/piton-chat/src/review.rs
- crates/piton-chat/src/agent.rs
