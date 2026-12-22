# Import Questions

## Description

What an import does with a behaviour that only the user can decide: the code, the tests and the documents disagree, or the behaviour looks like a defect. The author records a question and goes on with the rest. It neither makes the defect a rule nor corrects it in silence.

## Specification

- The declaration has the behaviour in its property `undecided` and not in its rules. The item says what is open, and what the software does until the decision. It stands without the state of the import.
- The question names these declarations. The harness does not adopt a declaration of an open question that has no such item. A question about a document or a test alone names none.
- A coding agent builds what the item says for now, does not extend it, and names it as open in its report.
- A difference of [CodeComparison](./CodeComparison.md#code-comparison) has no such item: the declaration keeps what it says, and the question names it.
- The answer of the user removes the item. The declaration then says the decision as any other requirement.

## Weight

- Each question is a risk, a defect or a choice. A risk can harm security, privacy or data. A defect is wrong or contradictory for a user. In a choice each answer is acceptable, such as the order of equal entries.
- Each list of questions has the risks first, then the defects, then the choices, and shows the weight. The final report names the risks and the defects, and only counts the choices.
- The author does not ask about a choice that no user would notice. The declaration leaves it free.

## Implementation

- crates/piton-chat-core/src/import/state.rs
- crates/piton-chat-core/src/import/turn.rs
