# Design

## Context

See `proposal.md`. The base is `add-context-and-commands`.

## Goals / Non-Goals

**Goals:** a map that is never old, tests that are few and correct, and no silent loss.

**Non-Goals:** a graph of the full project, a map on the disk, tests in other languages, and a guard for changes outside `hcode`.

## Decisions

### 1. The map stores names, not links

`memory.rs` has only the names in focus, the checksums of shown code with the number of the call, the history, and the test results. The links come from `rust-analyzer` at each `map`. *Alternative:* a stored graph. It is faster to read, but it can be old, and an old map is worse than none.

"Changed by you" comes from the history, so an undo removes it without more code.

### 2. A focus follows a rename by its position

If a name is missing after a transaction and the file has the same number of symbols, the symbol at the same position is the new one. If not, the map says `GONE`. This is simple and can lose a focus, but it does not show a wrong one without a sign of the new name.

### 3. The search for tests goes up to 12 levels and 500 symbols

With 4 levels, a core function of `anchor-mcp` had 5 tests. With 12, it has 88. The search takes about 0.3 s. If it stops at a limit, the answer says so. With more than 60 changed symbols, all tests run.

### 4. Only the needed test programs are built

The path of a test tells its program: `--test=name`, `--lib`, or `--bins`. The names go to the test program as filters. The result lines then show which tests really ran, so a wrong guess gives `did not run` and not a success.

### 5. A failure is compared with the old code

As in the compiler check, the old files come back first, and the failed tests run again. A stored result from an earlier run is not used, because others can change files.

### 6. The guard warns and does not reject

A name in the text of the script is the sign that the agent wants the change. This is a guess, so a rejection would stop correct work.

## Risks / Trade-offs

- [A failed test needs two builds] → In a copy of `anchor-mcp`, a script with a failure took 70 s, and one without 43 s with the first build.
- [A test that fails sometimes takes a good script back] → The answer names the test. `report` keeps the change.
- [`rust-analyzer` does not see calls through macros] → The documents say it, and `test("all")` is there.
- [An agent writes the name of a lost test in its script by chance] → Then there is no warning.
