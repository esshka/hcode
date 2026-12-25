# Design

## Context

See `proposal.md`. Two projects, macOS, 10 processors, builds warm. "Old" and "new" in seconds, one measurement for each:

| Call | One crate | 7 crates |
| --- | --- | --- |
| A changed test, and `test` | 2.2 to 2.8 → 2.1 | 5.5 to 6.6 → 2.1 to 2.3 |
| The same, but broken | 4.0 → 2.6 | 9.7 → 2.9 |
| `eval` | 1.6 to 2.2 → 1.0 to 1.2 | 4.4 → 1.0 |
| A search in 20,000 files | 1.1 to 1.3 → 0.5 | |

## Goals / Non-Goals

**Goals:** less waiting, with the same checks.

**Non-Goals:** a different build directory or other build options. They would build everything two times.

## Decisions

### 1. Only the package of the test, and then the workspace

`cargo test --workspace` links the tests of each crate that uses the changed one, and macOS checks each new program at its first start. With `-p`, a package can miss a feature that a different one turns on. Then the build fails, and the workspace is next.

### 2. The library or the programs

A file in `src` belongs to a crate if its first file has `mod name`. With `#[path]` or `include!`, or if no crate has it, all of them build.

### 3. `strict` stops at the first broken program

One new failure is sufficient for the decision. If all failures are old ones, all programs run again, so that a new failure in a later one is not hidden.

### 4. `rust-analyzer` starts at the first call

It needs 5 to 10 seconds. Without its first reading of all files, it is ready in 1 second, but the first question takes 6 seconds. *Alternative:* start it with the server. This saves more, but takes 1.4 GB in each open session, and runs build scripts of a project that nobody touched.

### 5. The root of a project is a value of its manifests

The key is the path, the time, and the size of each `Cargo.toml` above the file. A change of one of them is a new question to Cargo.

## Risks / Trade-offs

- [A test passes in the workspace and fails alone, because of features] → It fails with the old code too, so it does not take the script back.
- [The list of broken tests is not complete in `strict`] → The answer says so.
- [Old failures in the first program] → One more run of the tests.
