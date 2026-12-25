# Proposal

## Why

In C++, the agent sees that a test fails, but not why. To look at a value, it must add a print, build, run, and remove the print. The user asked for the features of Rust.

## What Changes

- `peek` works for C++. The script names the test.
- `eval` works for C++, in a program that CMake builds.

## Capabilities

### New Capabilities

- `cpp-values`: values of running C++ code, without a change that stays.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** `cpp_peek.rs`, `peek.h`, and `cmake.rs` are new. The run and the way back are in `verify.rs`.
- **Dependencies:** none. In the project, C++17 is necessary.
