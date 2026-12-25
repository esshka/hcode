# Design

## Context

See `proposal.md`. C++ has no `Debug`, no standard test, and `if` and `for` without braces.

## Goals / Non-Goals

**Goals:** the same steps as for Rust, and no trace in the files.

**Non-Goals:** programs without their own `main`, builds without CMake, and the search for tests.

## Decisions

### 1. The text of a value comes from the type

`peek.h` knows numbers, strings, containers, `optional`, smart pointers, and all with `<<`. For other structs, `__builtin_dump_struct` of `clang` gives each field with its type, also private ones. If nothing fits, the text is the name of the type, and not an error.

### 2. A probe is before a statement, not before a line

In `if (a)` with `return b;` on the next line, a new statement before the line would be the body of the `if`, and `return` would always run. This compiles, so no check would find it. The tree of the grammar gives the statement, and a statement without a list around it gets braces.

### 3. The comma operator for an expression

`(At(1), (f(x)))` has the value and the type of `f(x)`. If `f` gives `void`, the comma of the language runs. A template function cannot take `void`.

### 4. `eval` runs in `main`

A variable that starts the code before `main` would run before other variables have a value. At the start of `main`, all have one. The function is in the file of the selection, so it sees `static` names. For a header, it is in the file of `main`.

### 5. CMake names the programs

The File API gives the programs, their files, and their libraries, for each generator. *Alternative:* the text of `link.txt` or `build.ninja`, which is different for each generator.

### 6. `#line 1` after the include

The probe needs `peek.h`. The two new lines are at the start of the file, and `#line` keeps all numbers in messages and in `assert`.

## Risks / Trade-offs

- [The programs in the build have the probes after a `peek`] → They write only if `HCODE_PEEK` is there, and the next build makes them new.
- [A hot loop] → After 10,000 values, a program writes no more.
- [The server is killed during a `peek`] → The probes stay in the code. Git shows them, with the name `hcode_peek`.
