# Strategy Comparison

## Description

The choice of a strategy before the author works. For each request for a specification, a solution, a feature or another change, one model call questions the request and defines three strategies, and a second call judges which one is best. The harness makes both calls, so the author cannot skip them.

## Moment

- It runs for each message of the user, after the discovery of [InstructionLibrary.assistance](./ChatGuidance.md#assistance) and the brief, and before the first request of the author, also in [SpecificationOnlyMode](./SpecificationOnlyMode.md#specification-only-mode).
- A question about how to do something asks for a solution.
- A message has nothing to choose when it is a clear and small request, asks for a fact, discusses, greets, chooses among offered options, or continues work whose strategy stands. It gets no strategies. The discovery says which kind a message is. Without its answer, the first call says it.
- An import, whose steps are fixed, gets none.

## Strategies

- The first call sees the message, its brief, the recent conversation, and the knowledge and the items of the project that the discovery chose.
- It questions the request first: what it takes for granted, what conflicts with the specification, and the need behind the words.
- Each strategy has a name, an approach, what it gains and what it costs. The three differ in a decision that matters, not in wording or size, and each one does all that the user asks and keeps each explicit constraint.

## Assessment

- The second call is a separate context. It sees the same facts and the three strategies without a sign of which one the first call prefers.
- It names the best one, why it wins, why each other one loses, and the parts of the others that improve it. It judges the fit to the request first, then the existing specification, risk, simplicity and later change.
- When only the user can decide between two of them, it says the question.

## Result

- The author gets the chosen strategy, the doubts about the request and the other two in short form with the message. It works from the chosen one. It leaves it only for a fact that the calls did not have, and says so.
- A strategy is no requirement. The words of the user win, and the specification records the decisions, never the comparison.
- The user sees the three names, the choice and its reason before the author starts. The reply of the author says what it chose.
- The status line names the comparison while it runs.
- The session records each comparison, and a resumed session keeps it.

## Failure

- An answer that is not valid is asked for once more. After a second failure a notice says that no strategies were compared, and the work goes on.
- Esc ends the comparison with the turn. A spent cost budget starts none.

## Cost

- Both calls use the model and the reasoning of the author. The usage shows each of them apart.
- The value strategies of the profile turns it off with false. It is on without a value.

## Implementation

crates/piton-chat-core/src/strategy.rs
