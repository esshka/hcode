# Proposal

## Why

The user has a C++ game with 200 files. There, the agent had no symbols, and a wrong change stayed, because nothing compiled it.

## What Changes

- Symbols work in C++ files. The parser is in `anchor-mcp` (`BL-077` there).
- After a change of C++, the compiler reads the changed files and all files that include them. A new error takes the script back.
- `test("name")` runs one test. For C++, it is a test of `ctest`.

## Capabilities

### New Capabilities

- `cpp-projects`: symbols, the compiler check, and tests in C++ projects with CMake.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** a new module `cpp.rs`, the form of `test`, and the choice of a symbol in `select.rs`.
- **Programs:** the compiler of the project, `cmake`, and `ctest`. `--no-exec` turns them off.
