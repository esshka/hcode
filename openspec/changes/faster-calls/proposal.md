# Proposal

## Why

The user asked on 2026-12-25 for a much faster `hcode`. A log of each program that it starts showed the waste: one script with `test` asked Cargo 298 times for the root of the project, and a test of one crate built and started the tests of all crates.

## What Changes

- `test`, `peek`, and `eval` build only the package and the program of the test.
- In the mode `strict`, `test` stops at the first test program with a new failure.
- `rust-analyzer` starts in the background at the first call of a session.
- `hcode` keeps the root of a Cargo project, and runs `rustfmt` and the search in files in parallel.
- After a C++ build, the wait for the next second starts at the end of the build, and Ninja has none.

## Capabilities

### New Capabilities

- `speed`: what a call must not wait for.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** `testing.rs`, `verify.rs`, `servers.rs`, `check.rs`, `format.rs`, `overlay.rs`, `cpp.rs`, and the new `par.rs`.
- **Dependencies:** none.
