# Code Comparison

## Description

Piton Chat compares the implementation of a project with its specification. It is a run of the engine of [CodebaseImport](./CodebaseImport.md#codebase-import), with the same state, evidence, questions and decisions. Code that no declaration covers is imported. Code that declarations cover is checked against them. The specification is the authority, and only the user decides that the code is right instead.

## Routes

- Implementation, then Compare against spec, compares the whole project.
- The user can also ask in the conversation, for the whole project or for one subject.
- A comparison goes on in the state of an earlier import. An adopted area whose evidence did not change is not checked again.

## Survey

- The survey finds the areas of the code as an import does. For each area the author also names the declarations that already describe it, from the whole specification and not only from the work of an import. The harness refuses a name that is no declaration.
- An area without such declarations is uncovered and is imported, see [ImportAdoption](./ImportAdoption.md#import-adoption).
- An area with such declarations is covered and is checked. The check also imports what of that area no declaration says.

## Check

- The author compares the named declarations with the evidence of the area. The comparison of [ImportAdoption.fidelity](./ImportAdoption.md#fidelity) applies, so the texts and values of the code that no declaration says are found without a model.
- A declaration that the code fulfils is adopted, with its places. Its record keeps the result of earlier tests: only a declaration that was outstanding gets the record of an adoption.
- Where the code and a declaration disagree, or the code lacks what a declaration says, the author records a difference. A difference is a question of [ImportQuestions](./ImportQuestions.md#import-questions) that names its declarations and says what each side does. The declaration stays as it is, needs no item in `undecided`, and is not adopted while the difference is open.
- The user answers a difference. When the specification is right, the code must change: the declaration stays outstanding, and the next implementation changes the code. When the code is right, the author changes the declaration and adopts it. A detail can also become free.
- A comparison changes only the specification and its state. It never changes the code.

## Handoff

- A difference that the user did not decide for the code is work for an implementer, since the specification is the authority. Each one goes with its declarations and the text of the difference, because the specification alone does not show what the code does wrong.
- Build in the Implementation menu sends them in its prompt, see [BuildHandoff.prompt](./BuildHandoff.md#prompt).
- In the conversation, the author names the differences that wait and says that Build gives them to a coding agent. Piton Chat does not change the code itself.
- A difference ends when its declarations are recorded as implemented after it was found, such as by a build that the user records as complete. The report and the progress no longer show it.

## Report

- At the end, Piton Chat shows the result without a further request: the areas that were checked and imported, the declarations that agree with the code, the open differences with their declarations, the declarations that the code must still fulfil, and the coverage of entry points and observable outcomes. When differences are open, it says that Build gives them to a coding agent.
- The progress of an import shows the same, also while the comparison runs.

## Implementation

- crates/piton-chat-core/src/import/compare.rs
