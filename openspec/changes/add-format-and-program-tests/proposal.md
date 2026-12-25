# Proposal

## Why

Two things from real work. The agent had to run `cargo fmt` after each change, because its text did not have the correct format. And `test` said that no test reaches a function, although a test did: it starts the program, or a macro calls the function.

## What Changes

- A Rust file that had the format of `rustfmt` before a script has it after the script.
- `test`, `context`, and `map` find tests that start the program of the project.
- They also find tests of methods that only a trait or a macro calls.

## Capabilities

### New Capabilities

- `code-format`: formatted files stay formatted.
- `program-tests`: tests that reach code without a direct call.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** a new module `format.rs`, and the search for tests in `links.rs`.
- **Programs:** `rustfmt`. It is a part of the usual Rust installation. `--no-exec` turns it off.
