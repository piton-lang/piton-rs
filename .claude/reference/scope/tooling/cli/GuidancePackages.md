# Guidance Packages

## Description

Specialized engineering knowledge belongs to the application. It comes as guidance packages: ordinary Piton packages whose declarations use @piton/guidance. The project installs them into tethers/ with the existing package commands, commits them with its source, and each developer and agent that clones the repository gets the same knowledge.

## Bundled

Piton ships packages for interface design and interaction (interface), the interface styles of past systems (historical-interfaces), web, react, desktop, egui, terminal, engineering practice (engineering), rust, tokio, typescript, python, go, databases, networking, cli, security, observability, piton, graphics, wgpu, audio, games, bevy, svelte, tauri, ai and computational-geometry. Each is installed under the name guidance-<name>. A package has a short entry point that its languages, dependencies or task words select, and leaves that the agent reads on demand. A package that builds on another lists it as a dependency, for example web, desktop and terminal on interface, egui on desktop, tokio on rust and wgpu on graphics. No package needs one that it does not list.

## Real Time

- The packages graphics and games hold the knowledge of games, engines and interactive scenes. RealTimeScenes is the shared entry of both: what holds for each such task, and the part of each role. Each other entry is one concern, such as shadows, streaming or rollback, with its part for each role, a candidate check and its sources.
- A concern includes the shared entry, so a task gets it once. A graphics task gets no game rules, and a game task without pictures gets no rendering.
- A candidate check, an example budget, a named paper or a technique is an option of the engineer. It becomes a requirement only when the user or the specification says so.

## Sources

- The source guidance:<name> names a package that the binary embeds. piton tether guidance:rust installs it and adds it to the dependencies of the project. Its version is the version of Piton that bundled it, and the lock file records it. piton tether --reinstall brings the guidance of the installed Piton, with the protection of local edits that each package has.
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

- crates/piton-chat-core/guidance/packages
- crates/piton-cli/src/packages.rs

# Project Guidance

## Description

A project writes its own guidance with the same keywords, usually below spec/guidance: architectural conventions, error handling, invariants of a subsystem, performance considerations, preferred patterns, known pitfalls, debugging techniques and verification procedures.

## Association

- appliesTo holds references to declarations of the application, such as @{Geometry.BooleanOperations}. The guidance applies when the work names, changes or implements one of them, or edits a file whose landmark names one.
- There is no other index. Ordinary references and the existing source landmarks are the association.

## Separation

Guidance declarations are not requirements. Status, outstanding, acknowledge and a build leave them out.

## Implementation

- crates/piton-query/src/snapshot.rs
- crates/piton-chat-core/src/guidance.rs
