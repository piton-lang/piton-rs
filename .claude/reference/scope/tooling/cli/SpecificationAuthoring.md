# Specification Authoring

## Description

What the guidance of the author teaches about the design of a specification. A specification is a codebase, and the author engineers it.

## Readers

- The coding agent that builds the software has only the specification, so it holds all that the work needs.
- A person can navigate, understand and change it. The files and the anchors show the concepts of the application and their hierarchy, not necessarily the structure of its code.

## Parts

- Before the author writes anchors, it identifies the parts of the application, such as a client, a server or a worker, how they communicate, and whether they share a repository.
- A part exists only when a requirement makes it necessary.
- With two or more parts, each part has a folder below the specification root, and shared anchors have their own folder.

## Files

- A file exports one anchor and has its name. Other anchors in the file are private and belong directly to that anchor.
- An anchor that a second file needs moves to its own file.
- An index and a set of small records can export many anchors.

## Size

- An anchor is at most one printed page, about 100 lines of source, and usually much less. A longer one has more than one responsibility, so the author divides it by concept.

## Independence

- The specification comes before the code. The author does not write which source files or tests realize a declaration. The associations of the language stay available to a person who wants them.

## Ownership

- Each fact has one owner. Other anchors refer to the owner and write only what is special to them. A page refers to its data and its components.

## Inheritance

- Anchors that are types of one concept and repeat requirements share an abstract anchor. Anchors that only use the same thing refer to it.
- An abstract anchor keeps defaults, which a child can override, apart from rules, which are true for each child.

## Requests

- A request can add, change, remove or question requirements. The author keeps the full meaning of what the user asks for, and records a decision as open when the user wants it open.

## Refactoring

- The author refactors the area of its task when that area does not obey these rules, and leaves the rest as it is.

## Appearance

The author records the look of an application as [VisualSpecification](./VisualSpecification.md#visual-specification) says.

## Delivery

- The core of the author holds these rules, so each request has them. It also holds the whole reference of the Piton language.
- Each rule has one place in the library. A practice adds the method, the limits and the examples of a rule, and does not say it again.
- Each example obeys the rules, also with its data: a fact with its own identity has its own key and a typed value.

## Implementation

- crates/piton-chat-core/guidance/lib/roles/author.pi
- crates/piton-chat-core/guidance/lib/specification
- crates/piton-chat-core/guidance/lib/examples
