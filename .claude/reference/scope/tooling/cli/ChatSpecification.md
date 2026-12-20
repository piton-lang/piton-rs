# Specification Tools

## Description

The tools of Piton for the specification of the project, in the interface of Piton Chat. No model takes part in them. The user sees what the specification says, finds what is wrong with it, and gives that to the author with one key.

## Commands

- /spec browse opens the browser.
- /spec changes shows what [Diff](./Diff.md#diff) finds since the last commit, in the conversation.
- /spec check lists each error of the project that [Check](./Check.md#check) reports.
- /spec unused lists the declarations and the files that [Reach](./Reach.md#reach) does not reach.
- /spec format applies [Format](./Format.md#format) to each file of the specification. The result is an edit of the user, which /undo takes back.
- /build spec runs [Build](./Build.md#build) and says how many files it wrote, or gives its errors.
- The Spec menu has each of these.

## Browser

- Lists the declarations by file, with the details of the selected one. Enter shows the declarations that relate to it.
- r reads the whole declaration as [Query](./Query.md#query) resolves it, c copies it with all that it uses, as [Slice](./Slice.md#slice) gives it, and e opens its file in the editor of the user. i puts a reference to it into the composer.

## Findings

- The errors and the unused parts are lists by file. Enter opens the file in the editor of the user, at the line when it is known.
- f gives an error list to the author, which corrects every error.
- f gives an unused list to the author as a question: which parts to connect and which to delete. The author changes nothing before the user answers.
- A list without findings is one line in the conversation.

## Availability

- Without a specification the commands say that there is none yet.
- A command that writes files, and f, wait until the author ends.

## Implementation

crates/piton-chat/src/tui/spec.rs
