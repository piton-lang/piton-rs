# Test Events

## Description

`--json` is for a program that runs the tests. Stdout then has only one JSON object on each line, with a type, and nothing is coloured or animated. No menu shows, and the exit code is the same.

## Events

- tests: each test that the run includes, with its name, its file, its statements and what it is judged against, then the agent and the model. With `--list` it is the only event.
- started: the name of a test that starts.
- activity: the name of a test that runs and what its agent does now.
- result: the name and file of a test, its status pass, fail or error, its reason, its explanation, the result of each side when there are two, its time in seconds, and for a failure its fix prompt.
- finished: how many tests passed, failed and could not be judged.
