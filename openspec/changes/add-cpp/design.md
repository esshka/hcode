# Design

## Context

See `proposal.md`. C++ has no `cargo`: each project has its own build. `compile_commands.json` is the one form that most tools know.

## Goals / Non-Goals

**Goals:** a wrong change of C++ does not stay, and the check is fast.

**Non-Goals:** `rename`, `refs`, `context`, and `peek` for C++, and builds without CMake.

## Decisions

### 1. The compiler decides, not the grammar

The grammar has false errors for correct code. If there is a compile command, the syntax check is off for C++. Without one, it is the only check, and the answer says so.

### 2. `-fsyntax-only` for the files that see the change

A full build of the game takes minutes, and one file takes 1 to 2 seconds. The search for `#include` compares only the last part of a path. So it can find too many files, but not too few. *Alternative:* `clangd`. It starts slowly, and it does not report errors in files that are not open.

After an error, only the files with errors compile again with the old code. The compiler reads each file alone, so an error in one of them never hides an error in a different one. For the same reason, a repair in one file does not excuse a new error in another.
### 3. The script names the tests

Without `clangd`, nothing tells which test reaches a function. `NOTHING RAN` for each change would teach the agent to ignore it. So `test` alone is an error that shows the correct form.

### 4. `sym` selects the definition

A method is in the header and in the source file. An error for each method would cost one more call each time. If the declaration must change too, the compiler says so.

### 5. `test` ends in the second after its build

`make` on macOS compares full seconds. A file that changes in the second of a build looks built, so the next test would run the old program.

## Risks / Trade-offs

- [`clangd` without its index gives too few uses, and no error] → `rename` for C++ must wait for the index. This is a different change.
- [The linker finds errors that the check does not see] → `test` builds the project.
