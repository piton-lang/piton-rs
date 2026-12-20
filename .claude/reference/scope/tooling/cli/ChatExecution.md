# Implementation Lifecycle

## Description

Piton has three separate phases: the author describes the software, the implementer builds it, and [Testing](../../testing/index.md#testing) evaluates the result. Piton Chat runs the first two. Implementation state says which declarations someone recorded as implemented. It is a record of claims, not a judgement of correctness.

## State

- The implementation state holds, for each declaration, its resolved form as the code last implemented it. With .piton/baseline.json, the baseline is the state, and the scope and the acknowledgements of the developer stay as they are. Without it, the state is .piton/chat/ledger.json, which only Piton Chat writes.
- A state file is missing, valid, unreadable, malformed or of another version. Only a missing one starts a new state. Each other fault is an error that names the file and how to recover. The harness never replaces the damaged file, never reads the other state file instead, and refuses each handoff and each write of the state until it is recovered. Questions and edits of the specification still work.
- A new ledger records nothing as implemented. The declarations that a project with source code already has are unconfirmed: nobody recorded whether the code implements them. They are no outstanding work and no implemented work, and each display counts them apart. A declaration that changes after that is outstanding. Documentation, manifests and configuration are no source code: without source code the whole specification is outstanding.
- An earlier ledger that took the whole specification as implemented keeps as implemented only what an attempt or the user acknowledged; the rest is unconfirmed.
- A declaration is outstanding when its current resolved form differs from its implemented form: it is new, changed, changed through a relation, or removed.
- The ledger also keeps the end of the last attempts of each
- declaration: the time, the outcome (implemented, partially
- implemented, failed, interrupted or returned) and the reason. The outcome comes from the facts of the harness, never from the final message of a model.
- A declaration that [CodebaseImport](./CodebaseImport.md#codebase-import) adopted counts as implemented, and its last attempt says adopted. Nothing calls it tested.

## Scope

- A handoff implements the declarations that the request changed, with the declarations that they affect, and the outstanding declarations that the author names. All outstanding work goes to a handoff only when the request asks for it, such as "build it" or "continue".
- The author can name an unconfirmed declaration, or "unconfirmed" for all of them when the user asks to build the whole specification.
- A declaration whose resolved value did not change, such as one that overrides the changed value, is context of the work and not in its scope. piton status and the handoff use the same classification.
- Outstanding work outside the scope stays visible and stays outstanding. A handoff with nothing in its scope is refused with the list of outstanding declarations.
- A handoff after an interruption, a failure or a return resumes the outstanding declarations without a specification edit.

## Readiness

- Before the first handoff that uses new specification work, the author maps each explicit durable constraint of the request, such as a platform, a language, a framework, a format or an exclusion, to the declaration or property that holds it, with the required value. The harness checks what it can check structurally: the reference exists, and the resolved value affirms the required value. "Not Rust" does not affirm Rust. Whether other prose says enough is the judgement of the author.
- A required value of up to three words must stand in the declaration as it is. A longer one describes a requirement in words, so the declaration only needs each of its numbers and most of its significant words, in any order.
- The harness reads how the user names a technology: as a requirement, a prohibition, a comparison or an incidental name, such as the name of a palette. The latest statement of the user wins. A comparison and an incidental name ask for nothing. This holds for each request that changes the specification, also in an existing project, and only for the technologies that the request names. The names come from the disciplines of [InstructionLibrary](./ChatGuidance.md#instruction-library).
- A required technology needs a declaration that affirms it, and a prohibited one a declaration that excludes it. A declaration of the work that says the opposite is a conflict, and so is one that builds on another language than the user required and that the user never named. The refusal names both.
- The author cannot drop a requirement of the user. An exemption of one is refused until the user answered a question about it. Each accepted exemption needs a reason in words, and the harness shows it to the user.
- A handoff of a newly authored project is refused when the entry point of the specification reaches none of the declarations of the work. Declarations that only some roots reach get a note. Projects with an implemented state keep their structure.
- A refusal names only the missing or contradictory constraint. An unchanged valid specification needs no edit for a handoff.

## Accounting

- The implementer ends its work with report_implementation: groups of declarations of the scope, each with one state and one explanation. One group can hold many declarations, and one file can serve many. A later call replaces only the declarations that it names.
- implemented names the changed files that deliver the declarations. The harness checks that the content of each file differs from the start of the handoff, or that the file is gone. Lock files alone deliver nothing. A text document delivers only a declaration that names it or that is about documentation.
- satisfied needs no edit. It names at least one place in the current
- implementation: a symbol, a text that the file holds, a file that
- holds the resolved value of a property, or for a removal a file that no longer holds a text. A check can support a place, when it is a test that passed on the current files. A check alone, and a build, is no evidence. Thus work that a crash interrupted closes without an edit.
- A file or a place closes only the declarations that it has a connection with, see grounding.
- open names declarations that are deferred, disputed or blocked, with the reason.
- An unknown declaration, or one with two states, refuses the whole call. A group with evidence that does not hold leaves its declarations open, and the result says what is missing. The other declarations of the group keep their claim.
- An implementer that ends without an accounting, or with a claim whose connection is missing, gets one request for it in its conversation. Its final message closes nothing.

## Grounding

- The harness looks for a connection between each claimed declaration and the cited code, and never takes the explanation as one. For implemented it looks in the changed part of a file where it knows the earlier text, and for satisfied in the symbol or the configuration entry around the cited place.
- A connection is one of these: a Piton landmark of the declaration; an association of the declaration with the file or the symbol; a symbol, a file or a configuration key with the distinctive words of the name of the declaration; a distinctive resolved value, or a plain value beside the name of its property; or several distinctive terms of its text together in one symbol.
- Words that many declarations of the work share, words of the language and a text that any project holds are not distinctive. A file that exists, a changed file and a passed check are no connection by themselves.
- One mechanism can serve a group. When a symbol has a connection with one declaration of the group, a weaker one is enough for the
- others: a part of the name, or fewer terms together with a direct
- relation in the specification. A declaration without any stays open, and the rest of the group closes.
- No annotation is necessary in the source. A refusal names the declaration, what the harness looked at and the connection that is missing. The answer to it is a better place or the state open, never an edit that only serves the report.

## Completion Boundary

- The final accounting is a step of its own. It starts when the user ends the work with /report or through reportOnly of [ExecutionBrief](./ChatGuidance.md#execution-brief), and when the harness asks for an accounting.
- In that step the implementer has report_implementation, recall and the tools that only read the project, its specification and its outstanding work. The harness refuses each other call at the dispatch, whatever request, batch or draft it comes from. Thus no edit, command, process or repair runs, and no draft appears. Only the accounting and the state of the harness change.
- A failed check stays as it is, and nobody asks to run it again.
- The harness starts no review when the user ended the work. Review findings that go back to the implementer open the work again.
- A cancel is no accounting. It stops the operation and closes nothing. An implementation that did not enter this step can still correct errors, and no count of turns starts it.

## Acknowledgement

- At the end of the handoff the harness checks the evidence again and acknowledges the declarations that the accounting closes, each at its resolved form of the handoff. Every other declaration of the scope stays outstanding with its reason.
- A required check of the project that did not pass on the current files, errors in the specification, a change of the specification that the harness saw during the work, a return, a cancel, a limit, the progress monitor or an error acknowledges nothing. The next handoff can close the finished work without an edit.
- A failed check that is still outstanding keeps each declaration open that it can affect, with the check and the reason. See independence.
- No test is necessary by itself. A check that the brief skipped, or no check at all, does not prevent an acknowledgement; the report says what did not run.
- A repair acknowledges its governing declarations by the same rules.
- /outstanding drop <declaration> acknowledges one declaration without an implementation. Only the user can do it.

## Independence

- A failed check affects each declaration of the work, unless the harness can show that it does not. Different names of tests show nothing.
- It can show it for a test that ran and failed, where the scope of the test names its source files. The inputs of the test are those files and the files that they use, directly or through others, on the current revision. The harness reads the uses generously: a doubtful use counts as one.
- A declaration is independent when the files of its claim, with the files that they use, share none with the inputs of the failed test, and when it does not depend in the specification on a declaration that the failure keeps open. A file that only lists its modules is no use of them.
- A failed build or lint, a run over the whole project or package, a test without known source files, and a claim on a manifest, a configuration file or another file whose uses are not known give no independence. The reason names the shared file or what is not known.

## Reporting

- The report keeps four things apart: what the implementer claims, with its explanations and references; the connection that the harness found for each claim; which checks the harness saw on the final files; and that nobody assessed the behaviour. A connection shows where to look, not that the code does what each sentence says.
- The status comes from the state that the harness saved, after the save. It names this pass first and the earlier outstanding work after it. A final message that says more than the state never changes a name or a count, and the report marks it as the words of the implementer.
- The status of a handoff names what it implemented and, apart from that, how many declarations of its own scope and how many others stay outstanding. The count that this attempt acknowledged and the count that stays outstanding are two values. A targeted change that succeeded is not a failure because other work exists, and the project is not complete while outstanding work exists.
- piton chat --outstanding shows the same state without a session. It reads only: it never starts or advances a ledger or a baseline.
- The final message of the turn, the status line, the headless result and /outstanding use the same state. The outstanding list comes only from the implementation state, and the checks and their counts only from the records of [ExecutionReliability.checks](./ChatExecution.md#checks).
- Errors of the specification and declarations that the entry point no longer reaches show with the outstanding work, as in [Baseline](./Diff.md#baseline).
- Each message, resume and start of a session tells the author the outstanding declarations with the end of their last attempt, in one short harness note. piton_outstanding without targets gives the author the same list.

## Testing

- Implementation does not evaluate test declarations, and a test declaration never has to become a native test. Test declarations stay part of the specification, and queries and relations find them as before. `piton test` evaluates them against the specification, the code or both, as a separate operation.
- The implementer compiles, runs and checks its work as the task and the brief need. Its commands, their results and what it could not observe go into the report as facts. A missing screenshot or a missing test never blocks an acknowledgement.

## Implementation

- crates/piton-chat/src/ledger.rs
- crates/piton-chat/src/accounting.rs
- crates/piton-chat/src/readiness.rs

# Execution Reliability

## Description

Piton Chat never waits in silence. Each wait has a bound or shows what it waits for and since when, and a transient failure costs a retry, not the work.

## Waits

- A model request that gets no data for limits.stream_idle seconds, 90 by default, fails as a transient failure. limits.request_timeout, 1200 seconds, bounds the whole request.
- A permission question takes the screen: it closes an open menu or dialog, rings the terminal bell and asks the terminal for a desktop notification. The status line counts how long it waits.
- Esc reaches every model call of the harness, also the guidance selector and the reviewer of auto mode.
- A stopped command gets SIGKILL two seconds after SIGTERM, whatever it prints in between.
- A failure of the turn task itself, such as a panic, ends the turn as failed. The interface never stays busy without a turn.

## Retries

- Transient failures are a failed connection, a reset, a timeout, HTTP 408, 409, 429 and 5xx, an overload, a stream that ends early, a stream without data and a body that does not decode.
- The harness sends the request of a transient failure again, at most four times in a row, after 2, 4, 8 and 16 seconds, or after the time that Retry-After asks for, up to 60 seconds. The transcript shows each retry with its reason and its wait.
- The partial response of a failed request is dropped. Its tool calls never ran, so a retry repeats no side effect.
- Other failures, and a transient failure after the retries, end the turn. Its outstanding declarations stay outstanding, as [ImplementationLifecycle](./ChatExecution.md#implementation-lifecycle) says.
- A response that uses its whole output limit and calls no tool does not end the turn the first time. The harness asks the model once to stop the plan and start the work in small steps. A second such response in the same turn ends it, and the user sees the reason.

## Processes

- Each command of run starts in a process group of its own. A process that the command left in the background, such as a server started with `&`, stays in that group when the command ends.
- The harness stops such groups when the implementation context ends, and at a cancel, a timeout and the end of the session: SIGTERM, then SIGKILL two seconds later. A process that left its group, such as with setsid, and processes that Piton Chat did not start, are not touched.
- A process that must stay alive across calls starts with the process tool, which keeps it until the context ends or the model stops it.

## Permissions

- Every action goes through the same check of the mode, also a repair and the process tool. Full mode asks nothing.

## Drafts

- edit with the operation write creates a file. No other tool creates one, and the descriptions of edit and run say so with an example.
- A refused call that carries the whole content of a file, such as a call of a tool that does not exist or edit with a wrong shape, keeps that content as a draft of the session: an id, the path, the size and the refused call. The refusal names the correct call and the draft, and advises against a rewrite with run.
- The agent applies a draft only with an explicit edit whose write names the draft in place of the content. That edit takes every check of an edit: the context, the scope, the read and the revision of an existing file, and the permission. A refused draft is never applied without that call.
- The session keeps at most eight drafts of at most one megabyte each; the oldest leaves first, and an applied draft leaves. Drafts stay through a renewal and a resume, and the renewed context names them.

## Checks

- The status of a check is the status of its build or test process, not of a filter after it. For a check whose last pipeline starts with the check, run gets the status of each part of the pipeline where the shell reports it, and a failure of the first part is the failure of the check, whatever the filter returned.
- When the shell cannot report it, a check that exits successfully while its output shows a compiler error is ambiguous: it counts as failed, its diagnostic stays, and the result asks for the check without the filter.
- A command is read by its parts, not by the words in it: quoted text, heredocs, comments and the patterns of a search are data. Each part is a test, a build, a lint, a search, a capture, a launch, a write or another command. Only a test, a build or a lint is a check.
- The record of a check holds its purpose, its directory and packages, its filter, the command, the source revision, the outcome and the result id.
- A failed check stays outstanding until a later success covers it: the same purpose, directory and configuration, and a scope that is equal or wider. A narrow test never settles a wider one, a build never settles a test, and another command never settles a check. The active error of a renewal is this record.
- A change of a project input makes earlier evidence stale, also when a command made the change. A command that writes and then checks gives evidence for the state after its writes. Output of a check, such as a lock file, is no change.
- A change that no call of the implementer made, by an editor or a background process, makes earlier evidence stale too. The harness compares the files before it judges a command and at the end.
- The report names each kind of check with its last result and says when it is older than the last change. A passed build never renews an earlier test.
- A check that could not select its package, feature, target, script or test did not run. It is no failure and blocks nothing; the report lists it until a check of its kind passes.
- The project file .piton/chat.toml can name check commands of the project in [[checks]] with command, kind (test, build or lint) and required. A configured script counts as that kind of check. A required one must pass on the final files, unless the brief skips it.
- A compound command reports one status. A part of it has the outcome that the status or the summary of its runner proves; otherwise its outcome is not known, and it neither passes nor settles.
- When the implementer ends while a failed check is outstanding, the harness asks once for the smallest check that covers it on the current files. It never runs a command itself, and never asks for one that the brief skips or that [ImplementationLifecycle.completionBoundary](./ChatExecution.md#completion-boundary) prohibits. What stays open is named exactly in the report.

## Optional

- The implementer learns from the harness, with no command, which display, screen tool and capture commands the session has: the display variables, olo-screen and the capture and input commands that are on the path. A probe that needs a permission is not needed to learn them, and a capture waits until the work needs one.
- A search without a match, a refused edit, a reader that cannot show a file, a probe and a launch are no failed checks. They never become the next step of a renewal and never erase a capture or a check that worked.
- The record of a capture says whether the model saw the image, a program examined it, or the file only exists. A process that stayed alive is no confirmed render.
- An image that a command names but did not write, or an image older than the last change, is an earlier capture. The result says so before the agent trusts it.
- The launch, capture and input commands that worked, and the last capture with its time relative to the last change, stay through a renewal.
