# Design

## Context

See `proposal.md`. `peek` can already put code into a file, run one test, read values, and take the code out.

## Goals / Non-Goals

**Goals:** the value of an expression in one call, also for private functions.

**Non-Goals:** variables that stay between calls, code that loads into a running program, and C++.

## Decisions

### 1. A temporary test, not a REPL

A test in the module sees private code, and Cargo builds it as the project wants. *Alternative:* `evcxr`. It keeps variables, but sees only public code of a library, and is one more program to install.

### 2. A step, not a source

The code needs a module for its names. `sym("f") | eval("f(3)")` says which one. A source without a place would have to guess.

### 3. At the end of the module

No line of the file moves, so the message of a panic has the correct number. In a module inside a file, only the lines after this module move.

### 4. The value has its own lines

The compiler shows the line of an error. So the agent sees its own code there, and not the probe.

## Risks / Trade-offs

- [The code changes files or a network] → `eval` cannot take that back. It is for `run` only, and off with `--no-exec`.
- [The server is killed during an `eval`] → The test stays in the code. Its name starts with `hcode_eval`.
- [Each call compiles the crate] → More values can go in one call.
