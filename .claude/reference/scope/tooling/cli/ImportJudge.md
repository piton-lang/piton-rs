# Import Judge

## Description

The [DecisionModel](./DecisionModel.md#decision-model) can sort the texts which [ImportAdoption.fidelity](./ImportAdoption.md#fidelity) finds missing. It receives these texts, their lines of code and passages of the specification. The preview of an import names its address before the start.

## Questions

- Does a person who uses the software read this text?
- Does the specification already say this, in other words? The model sees the few passages of the whole specification that are nearest to the text. A passage with the exact text comes first, then those that share its rare words.

## Use

- The harness finds the texts and the model only sorts them. A text leaves the list of missing texts only when the model is sure.
- Each text that left the list stays visible with the reason, in the answer to the author and in the log of the session.
- The model never adopts, rejects or changes a declaration, and it resolves no calls.

## Absence

Without it, or when it fails or is too slow, the whole list goes to the author, and the answer says that nothing sorted it.

## Implementation

crates/piton-chat-core/src/import/judge.rs
