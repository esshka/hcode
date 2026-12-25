# Design

## Context

See `proposal.md`. The base is the change `add-headless-editor`.

## Goals / Non-Goals

**Goals:** less reading before a change, and commands that stay.

**Non-Goals:** `context` for other languages, conditions and loops in commands, commands for all projects of a user, and commands that start programs.

## Decisions

### 1. `context` asks the language server for each name

For each name in the code, `rust-analyzer` gives the definition. The smallest symbol around it is the type or the function. This follows the meaning, so two methods `load` of different types do not mix. *Alternative:* find names as text in the outline of all files. It is faster and works in all languages, but shows wrong code for common names.

### 2. Tests: from use to use

The search goes from the uses of the symbol to the functions around them, and to their uses. `rust-analyzer` assigns a shared file such as `tests/common/mod.rs` to one test program only. For functions below a directory `tests`, the search thus also compares names. This can list a test too many, which is better than a missing one.

### 3. Commands are text, put in place before the script runs

The parser has two parts now: `syntax.rs` reads calls with values, and `script.rs` gives them a meaning. Between them, `commands.rs` puts the steps of a command in place of its name. The rest of the program does not know commands, so all checks and limits apply without more code.

### 4. The commands live in a file of the project

`.hcode/commands.hc` is written by the same transaction as other files. Undo, Git, and a review by a person work without more code. *Alternative:* the settings directory of the user. Then a command would not travel with the project that it is for.

### 5. The list of commands is not in the server instructions

A project that is not trusted could put text for the agent there. `help` gives the list when the agent asks for it.

## Risks / Trade-offs

- [Agents do not use `def` without a reason] → The tool text names it in one line. Its value shows only in long work, not in the benchmark.
- [A command of a project that is not trusted changes code] → It runs only by name, inside the roots, and the answer shows each changed place.
- [`context` needs `rust-analyzer`, 3 to 6 s at the first use] → The server keeps it for the session.

## Measurement

2026-12-25, Claude Sonnet 5.6, 3 sessions for each cell, all 24 results correct. "Old" is `hcode` without `context` and `def`. "First" shows only signatures of called functions. "Now" is this change. The cost is in thousands of new input tokens with an equal cache, median and range.

| Task | Old | First | Now |
| --- | --- | --- | --- |
| add a feature | 60 (40 to 66) | 55 (49 to 57) | 43 (41 to 45) |
| change one function | 29 (29 to 33) | 28 (23 to 30) | 29 (29 to 29) |
| find a bug | 27 (20 to 29) | not measured | 26 (26 to 38) |

- Tool calls, old and now: 5 and 4, 5 and 3, 4 and 3.
- In the first version, agents wrote `find("word") | context` and `sym("module::name")`, and both were errors. They also read the called functions in a second step.
- "Now" was changed after a look at the first two tasks, so "find a bug" is the only fair test. It shows fewer calls and no lower cost.
- The cost in USD was misleading: sessions without a cache for the first request cost up to 1.7 times more.
- No agent used `def`. These tasks are too short for it.
