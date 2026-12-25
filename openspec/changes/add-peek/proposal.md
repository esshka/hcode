# Proposal

## Why

`test` says that something is wrong, but not why. The agent then guesses, or adds prints, runs the tests, reads the output, and removes the prints again. That is four steps, and a print can stay in the code by accident.

## What Changes

- Add the step `peek`: values of the code while the tests that reach it run. The code is the same after it.

## Capabilities

### New Capabilities

- `value-probe`: see values of running code without a change that stays.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** a new module `peek.rs`, and `cargo test` for one test in `testing.rs`.
- **Dependencies:** `tempfile`, which `anchor-mcp` brings already. It was only for the tests before.
