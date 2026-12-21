# Cargo Build

## Description

A Rust build-script library that turns resolved Piton values into native constants when the application compiles. The application then has no Piton runtime, no parsing of the specification and no lookup at run time. It is the Rust counterpart of the Vite plugin.

## Principles

- Piton resolves, the application types. The compiler gives resolved values through [Compile](../cli/Compile.md#compile) with its dependencies option. The library adds no Piton semantics, and the core compiler knows nothing of colours, frameworks or any domain.
- The build script of the application decides the native form of each value, such as a hex colour as three bytes. The library gives typed access, Rust literals and file helpers, never domain types.
- It is a build dependency only. Its one dependency is a JSON parser.

## Interface

- Load a Piton file and get its resolved exports, with typed access by a dotted path such as Palette.blue. A missing value or a value of the wrong type is an error that names the path, the file, and the keys that exist there.
- Write a generated file only when its content changed, so that an unchanged result never touches the file.
- Turn names and values into Rust constants, type names and literals.

## Incremental

- The build script reruns only when a file that the values come from changes. The library tells Cargo each dependency that the compiler reports, and the program that it runs.
- The output is deterministic: the same specification gives the same bytes, in the order of the source.
- A change of prose in a dependency reruns the build script, which then writes nothing when the generated code is the same. A change of a file that the values do not come from does not rerun it.

## Snapshot

A clean checkout must build without Piton installed. With a snapshot path, each build that has Piton writes the resolved values, the dependencies and a fingerprint of each dependency to that file, when they changed. The project commits the file. A build without Piton reads the snapshot and checks each fingerprint against the files. A difference fails the build with the file that changed and the command that refreshes the snapshot, so a changed value never leaves stale constants. The snapshot is the same in each checkout: its paths are relative to the package, also for a dependency outside it, and a fingerprint does not see the difference between CRLF and LF line ends.
A build script can also read the snapshot first. Then Piton runs only when the PITON environment variable names it, or when the snapshot is missing or stale, and that refresh gives a warning that names the cause and the program. A project that builds Piton itself uses this: the Piton on the path can be older than its specification.

## Errors

A specification that does not compile fails the build with the diagnostics of the compiler. Piton that cannot run, without a snapshot, fails it with how to install Piton or name the program in the PITON environment variable.

## Implementation

crates/piton-build

## Example

examples/orbs
