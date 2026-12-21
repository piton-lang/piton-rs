# Import Adoption

## Description

What the specification of an import keeps of the existing software, and how the import ends without a change of that software.

## Fidelity

- The specification keeps limits, defaults, observable order, failures, messages, stored formats, public interfaces and the algorithms whose exact result matters. It names the build requirements, the assets and the services that nobody can rebuild from prose.
- Existing behaviour is the default. What looks like a defect or a contradiction is open, see [ImportQuestions](./ImportQuestions.md#import-questions).
- A decision of the user wins over the evidence and survives a new analysis. It preserves a behaviour, leaves a detail free, or asks for a change. A detail that is free is not specified as a value. A wanted change stays outstanding work after the adoption.
- The specification never refers to the implementation that it came from. That covers its repository and the address of it, its source files, folders, symbols and tests, and the fact that it exists. It reads as if it was written before the code. A technology, a command, or a file that a user, an operator or another program uses is part of the product and stays.
- The state of the import keeps the places. The harness does not adopt a declaration of the import that links to a source file, names the path of one or the address of the repository, or explains a requirement by the existing software. Links that the project had before the import stay.
- Before an adoption, the harness compares the literals and the errors of the cited code with the declarations and shows what is not there, also a backtick that belongs to a text. For a component it compares the texts that a person reads. While another open area has the same component, that area waits for the comparison. [ImportJudge](./ImportJudge.md#import-judge) can sort what is not there.

## Adoption

- An import ends with an adoption, and no import starts an implementation or a repair. The harness refuses both while it runs, also for a late or a repeated call.
- During an import only .pi sources and the state of the import change.
- The specification must have no errors, see [Check](./Check.md#check). The author names for each declaration the places of the code that have the behaviour, in the call and not in the specification. The harness checks each place and its connection, as for a satisfied declaration in [ImplementationLifecycle.grounding](./ChatExecution.md#grounding).
- A declaration with such evidence becomes adopted: its current form is the implemented form, and its record says that it came from the code and that no test confirmed it. One without evidence stays unconfirmed, with the reason.
- An adopted declaration stays adopted when only its links to source files or tests change. Any other change needs a new adoption.
- The author corrects a wrong declaration where it finds the error, also in an area that is adopted, and adopts it again. The declaration stays in its own area.
- An import is not complete while a declaration that it wrote, in any of its turns, has no adoption. The harness names each one, and the author adopts it or gives the reason. The progress counts them. An import that was called complete with such declarations opens its review again.
- A declaration of an import is never outstanding only because it is new. An earlier obligation stays. A later change of an adopted declaration is ordinary outstanding work with its ordinary scope.
- When a cited file changed after the author saw it, the adoption of that area is refused and names the file.

## Durability

- The state is saved after each step. An import pauses after the current area, stops at once on a cancel, and resumes in another session.
- A resume goes on with the areas that are left. An adopted area is looked at again only when its evidence changed.
- An area that failed keeps its reason and does not stop the others.
- A specification that exists is extended, not replaced. A change by hand wins: the author reads a file again before it edits it. A specification with errors must be corrected first.
- The state names the project. A state of another project is not used.

## Implementation

crates/piton-chat-core/src/import/turn.rs
