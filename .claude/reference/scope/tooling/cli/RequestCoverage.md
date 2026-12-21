# Request Coverage

## Description

The comparison of the requests of the user with the specification that the author wrote from them. With the [DecisionModel](./DecisionModel.md#decision-model) on, it names each requirement that the specification seems to miss or to change.

## Moment

- It runs when the author ends its work on a changed specification that has no errors: before the first handoff, else at the end of the turn, also in [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode).
- Each message of the user is compared once. Messages that led to no change of the specification wait for the next change.
- An import and a message of one or two words are not compared.

## Questions

- The harness divides the messages into sentences and list items, each with the heading above it. Code blocks are left out.
- For each one the model says whether the specification states it, states a part of it, states something else in its place, or does not have it. It sees the specification, with the changed declarations first when not all of it fits.
- A sentence that the model surely takes as an instruction on how to work, a question or a remark is not a requirement.
- With more than one message, a later one wins over an earlier one.

## Result

- The author gets the list with the reason for each item, and the turn goes on once. It corrects the specification where the list is right, and tells the user what it leaves out and why.
- A handoff with such a list is given back once. The next call goes on, whatever the author decided, so the comparison never stops the work.
- The user sees the same list. When the model finds nothing, nothing is shown.
- When the model fails, a notice says that nothing compared the request, and the work goes on. Esc ends the comparison with the turn.
- The session records each comparison.

## Implementation

crates/piton-chat-core/src/coverage.rs
