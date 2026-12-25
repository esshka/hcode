# Proposal

## Why

To know what `f(3)` gives, the agent must write a test, run it, read the failure, and remove the test. `peek` does not help if no test reaches the code. The user asked for a REPL on 2026-12-25.

## What Changes

- Add the step `eval`: the value of new code, in the module of the selection. The files are the same after it.
- With `eval` in the script, `peek` does not need a test.

## Capabilities

### New Capabilities

- `code-evaluation`: run code in a module without a test that stays.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** `peek.rs` makes the temporary test. The run and the way back are the ones of `peek`.
- **Dependencies:** none.
