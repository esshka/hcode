# Proposal

## Why

In C++, the agent finds uses by text. This finds other functions with the same name, and it costs calls. `add-cpp` left out `rename`, `refs`, and `context`, because `clangd` can give too few uses without an error.

## What Changes

- `rename`, `refs`, `context`, and the links of `map` work for C++ with a `compile_commands.json`.
- `peek`, `eval`, and the search for tests stay for Rust only.

## Capabilities

### New Capabilities

- `cpp-links`: who uses a C++ symbol, what it uses, and a new name for all of it.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** `rust.rs` is `servers.rs` now, with one server for each language. `clangd.rs` is new.
- **Dependencies:** the program `clangd`.
