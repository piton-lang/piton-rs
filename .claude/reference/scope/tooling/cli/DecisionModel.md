# Decision Model

## Description

An optional small model that answers narrow questions with a probability and writes no text. Jev of TypeSafe is one, and Kev is an open one that runs on the computer of the user.

## References

- https://docs.typesafe.ai/api.md
- https://github.com/jaredpalmer/kev

## Uses

- [ImportJudge](./ImportJudge.md#import-judge)
- [RequestCoverage](./RequestCoverage.md#request-coverage)

## Configuration

- It is off until the user file of Piton Chat names its address. A key and a model are optional, so a local server needs neither. A project file cannot set it.
- Its key is in the credential store of the providers and is bound to the address.
- Each text that goes to the address first loses what looks like a secret.

## Interface

- The interface calls it the decision model in each menu, dialog and message. Only the choice of a service names a product.
- One dialog turns it on and off for all uses. It offers Jev of TypeSafe, Jev through OpenRouter, and another server such as a local Kev. A hosted service needs only a key, because its address and its model are known.
- The dialog says which texts each use sends.
- The dialog opens from the Options menu, /judge, the settings and the preview of an import. From the preview it goes back there.
- A change applies at once. Then one harmless text goes to the service, and the user reads whether it answered.

## Authority

It only advises. It changes no declaration, grants nothing and decides no outcome. Without it, or when it fails or is too slow, each use goes on and says that nothing judged.

## Implementation

crates/piton-chat-core/src/import/judge.rs
