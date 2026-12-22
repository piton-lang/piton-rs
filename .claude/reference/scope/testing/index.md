# Testing

## Description

A test is a statement about the project, written in plain English, that an agent judges true or false. "The Save button saves the document" is a test. It isn't run as code: `piton test` hands the statement to an agentic tool, which reads the specification, the code, or both, and says whether the statement holds.
Tests check what the specification and the implementation say, which a compiler can't. Compiling proves guidance is well-formed; a test asks whether it, or the code built from it, means what it should.

## Plugin

Testing is a plugin, described in [Plugins](../plugins/index.md#plugins), bundled with the

### Compiler

the test keyword is its Piton files, @piton/test, and

`piton test` is its command, written in TypeScript. Its source is in the compiler's repository at plugins/test, its Piton files in pi, its declaration in plugin.pi, and its code in src. It is the reference for writing a plugin, and nothing in it is special to being bundled. It requires Belay, whose exports give it the agentic tools and the fluency prompt each is launched with.

## Keyword

[TestKeyword](./index.md#test-keyword)

## Configuration

[TestConfiguration](./index.md#test-configuration)

## Command

[TestCommand](./command/index.md#test-command)

# Test Keyword

## Description

The test keyword comes from @piton/test, the test plugin's Piton files, which every project has, like @piton/config and @piton/belay. A file uses it with `use @piton/test`.
```piton
use @piton/test

export test SaveButtonSaves:
    expects: The Save button saves the document
    against: code
    tags: [editor, save]
```

## Shape

```piton
export abstract anchor Test as test:
    expects:: string:: string[]:: list
    against:: string
    context:: string:: null: null
    description:: string:: null: null
    tags:: string[]:: null: null
```

## Expects

Required. The statement, in plain English. It passes when the agent judges it true of what it reads, and fails otherwise. A failure comes with a short explanation of why, written in ASD-STE100 Simplified Technical English, and a prompt to give an agent to fix it.
It can also be a list of statements. Then the test's statement is that each of them is true: the agent judges them together, in one session, and the test passes only when every one holds. The request and the fix prompt give them as a list, one to a line, and the listing of tests shows each one beneath the test. An empty list, or a statement that is empty, is not a statement, and the test isn't well-formed.
```piton
export test SaveButtonSaves:
    expects:
        - The Save button saves the document
        - Saving keeps the cursor where it was
    against: code
```
A block that mixes text with a list is one statement that holds the list, not several statements. The agent gets its text, then each item of the list on a line of its own, as Markdown writes a list. Thus a statement can name the things it is about, each one from the specification.
```piton
export test TestsAreSeparate:
    expects:
        The tests for the following are in separate files from their
        implementation

        - {ArithmeticCrate.name}
        - {SolversCrate.name}
    against: spec
```

## Against

Required. What the statement is judged against: spec, code, or both. There is no default, so every test says it. Against both, the statement has to hold in the specification and in the code, so a test passes only when they agree with it.

## Context

Optional. A preamble that tells what the statement is about. It goes before the statement in the request to the agent, and before the statement in each fix prompt. A context is made to be used again: give it to an anchor that extends Test, and each test that uses that anchor gets the same preamble. It never changes what is being asserted.
```piton
use @piton/test
from @piton/test import Test

abstract anchor EditorTest extends Test as editor-test:
    context: The editor is the document view under src/editor.

export editor-test SaveButtonSaves:
    expects: The Save button saves the document
    against: code
```

## Description Property

Optional. Context for the agent, such as where to look or what the statement means by a word. It never changes what is being asserted.

## Tags

Optional. A list of words to select tests by, like `tags: [save, editor]`. Each is trimmed, and an empty one is dropped. They mean nothing to the agent and are not sent to it; they are only for choosing which tests a run includes, with an expression like `piton test --tags "editor not slow"`.

## Discovery

Every exported test anchor in the project's source root is a test, whether or not anything reaches it from the entry, so tests can live beside what they describe without the build writing them out. A test that isn't exported is not run, which is how one is kept without running it. Tests in installed packages under tethers/ are not the project's and are not run.
The test runner reaches every test, though nothing in the specbase leads to it. So the test plugin declares reach: true, and its reach hook returns each test it discovers, as [PluginReach](../plugins/Reach.md#plugin-reach) describes. `piton reach` and the language server count the tests as roots, so a test is never reported as unreachable or unused.

# Test Configuration

## Description

A project sets its defaults for `piton test` with a test-config anchor from @piton/test, the test plugin's settings, listed under plugins in piton.config.pi.
```piton
use @piton/config
use @piton/test

export piton-config Config:
    root: ./spec
    plugins:
        - {Tests}

test-config Tests:
    agent: codex
    model: gpt-6.1-sol
    jobs: 8
```

## Shape

```piton
export abstract anchor TestConfig as test-config:
    agent:: string:: null: null
    model:: string:: null: null
    jobs:: number:: null: null
    codeRoot:: string:: null: null
```

## Agent

Which tool judges the tests: claude, codex, opencode, muse, copilot, grok, pi, droid, qwen or kilo, tools `piton agent` launches. The other tools it launches have no known way to judge without changes. Claude when left out. Each runs in its own read-only mode where it has one; Muse has none, so a run that Muse judges warns that it can change the project.

## Model

The model that judges the tests, as the tool names it. The tool's own default when left out, and then the run lists the tool's models.

## Jobs

How many tests run at once, a whole number of at least 1. One runs them one after another. Four when left out.

## Code Root

The directory whose files are the code a test is judged against, relative to the config file. Belay's codeRoot when left out, and the project root when the project has no Belay either. A project whose code is in more than one directory, its crates and its plugins say, sets it to `.`; the project root then leaves out the source root, tethers/, the build output and the generated agent directories, as it does without Belay. A value that is not a path is an error, invalid-test-code-root.

## Precedence

A flag on the command line wins over the test, so a single run can be pointed at the code without editing anything, and a test that only makes sense against the specification can say so. Nothing gives a test a default, so the settings have no against.

## Errors

A value that isn't one of the choices is an error that names the choices, whether it is in a test or on the command line, and nothing is run. In the settings it is reported where it is written, with the source it points at: unknown-test-agent for agent, invalid-test-model for a model that is not a name, invalid-jobs for jobs, and invalid-test-code-root for codeRoot.
