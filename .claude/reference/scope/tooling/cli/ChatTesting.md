# Chat Testing

## Description

The flow of [Testing](../../testing/index.md#testing) in Piton Chat: the user writes the tests and runs them, and each failure goes to the one that can correct it.

## Command

- /test opens a run of every test. /test with names or files runs only these.
- /test write opens the dialog for a new test. A text after it is the start of the statement.
- /test list opens the list of every test.
- /test failed runs the tests again that did not pass.
- /test fix opens the corrections of the last run, and /test results opens its results.
- /test stop ends a run. The Test menu has the same actions.

## Writing

- The user writes the test. The dialog has the statement and what it is judged against: the specification, the implementation or both. Nothing is chosen to start with, since [Testing](../../testing/index.md#testing) has no default, and the user picks one before the test can be saved.
- The user saves the test, or saves it and runs it. The run then starts at once with the agent that a run would select, because the user asked for it and it is one session.
- The test keeps the exact words of the user. Its name comes from these words, without a model.
- A model chooses only the file, from what the statement is about and the files of the specification, in one small request. Without a valid answer the test goes to tests/General.pi. The answer names a specification file and cannot change another one.
- A test that does not compile with the exact words is not saved, and the dialog keeps the text.
- The conversation shows the new test as an edit of the user, so /undo reverts it.
- The author writes tests only when a message asks for them, and then gets the guidance for tests.
- A test states one outcome that a person can observe and that can be false. It comes from a requirement and adds none. The risk decides what to test: rules, edges, failures and promises to the user.
- A test that only says again what a declaration says is for the code, not for the specification. A test of the specification asks about its consistency, its completeness or a consequence of several declarations.

## Managing

- The list has each test by file, with its statement, what it is judged against and its last result in the session. The user can search it, and edit, run, add and delete tests from it.
- An edit uses the dialog of a new test, with the name too. It changes only these parts of the declaration. The file, the tags, the context and the references in a statement stay.
- A test with a list of statements has a field for each one, and an empty field leaves it out.
- A test whose form the dialog cannot show opens in the editor of the user.
- An edit that gives the specification an error is not saved. Thus a name that another declaration uses cannot go.
- A changed test loses its last result. An edit and a deletion are edits of the user, as a new test is, and the list opens again after them.

## Running

- [TestCommand](../../testing/command/index.md#test-command) runs the tests with the settings of the project, and Piton Chat reads its events. Nothing judges a test in another way.
- Before a run, a dialog says how many tests there are and which agents can judge them, because each test is a session of that agent and can cost money. The agent of the project settings is selected, or else the first one on the computer.
- The run goes on in the background, and the user can still write. Esc on an idle composer stops it.
- The conversation shows the run as one entry that changes while it goes on: how many tests ended and the time, then each test with its state. A test that runs shows its time and what its agent does now, and a failure shows its reason. A long run shows only these and counts the others, and Enter expands it. The entry stays as the record of the run.
- The status line also shows how many tests ended, because the entry can scroll away.

## Results

- The results list the tests that did not pass first, each with its file, its reason and its explanation. A test that nobody could judge is apart from a failure.
- They stay for the session. A result says so when a file of the specification changed after it.

## Fixing

- The corrections use the [TestFixPrompt](../../testing/command/FixPrompt.md#test-fix-prompt) of each failure. The user gives all of them or the ones against one side.
- Failures of the specification go to the author as a message of the user.
- Failures of the code go through the destinations of [BuildHandoff](./BuildHandoff.md#build-handoff).
- A failure against both goes by the side that failed. When both sides failed, the author corrects the specification first.
- No correction changes a test. When the test itself is wrong, the user says so to the author.
- After a correction, the interface offers /test failed. It starts no run on its own, and no cycle of runs and corrections.

## Implementation

crates/piton-chat/src/tui/testing.rs
