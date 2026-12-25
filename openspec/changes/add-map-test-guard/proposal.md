# Proposal

## Why

An agent loses its picture of the code in a long chat, does not know which callers and tests are still open after a change, and can remove a test without a sign. While `hcode` was built, an agent deleted a test by accident, and all other tests still passed. The compiler finds code that does not fit together, but not code that is wrong.

## What Changes

- Add `map`: the symbols that the agent works on, their links in the code as it is now, and what is still open.
- `context` leaves out types and functions that the agent saw and that are the same. `context("all")` shows them.
- Add `test`: run the tests that reach the change, and take the script back if one breaks.
- Add the guard: a warning if a script removes a test or a symbol that it does not name.

## Capabilities

### New Capabilities

- `code-map`: what the agent works on, and what is open.
- `affected-tests`: the tests that reach a change.
- `loss-guard`: a warning about code that disappears.

### Modified Capabilities

None in `openspec/specs`. `code-context` is in the change `add-context-and-commands`, which is not archived yet.

## Impact

- **Code:** new modules `links.rs`, `memory.rs`, `map.rs`, `testing.rs`, `verify.rs`, and `guard.rs`.
- **Programs:** `test` runs the tests of the project with `cargo test`. `--no-exec` turns it off.
- **Dependencies:** none.
