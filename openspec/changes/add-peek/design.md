# Design

## Context

See `proposal.md`.

## Goals / Non-Goals

**Goals:** the value that the agent wants, in one call, with no trace.

**Non-Goals:** breakpoints, changes of values, and values of code without a test.

## Decisions

### 1. A probe in the code, not a debugger

A probe uses `Debug`, so a value looks as the project wants it, and each expression of the language works. *Alternative:* `lldb`. It shows the memory of Rust types, needs an installation and permissions, and cannot call most methods.

### 2. The probe writes to a file

The path is in an environment variable, so a program that a test starts writes there too. With stdout, a program that speaks a protocol would break, and that is exactly the kind of code in `hcode`.

### 3. The probe is on the line of the code

It adds no line, so messages of the compiler and of a panic have the correct numbers.

### 4. The project itself, not a copy

This is the same decision as for the compiler check. The commit and the way back are the same code, and the build is warm.

### 5. No change in the same script

What stays after a script with a change and a `peek` would not be clear. The check mode `report` and `undo` do it in clear steps.

## Risks / Trade-offs

- [The server is killed during a `peek`] → The probe stays in the code. Git shows it, and its name `HCODE_PEEK` is easy to find.
- [A probe changes the time of the code] → A test about time can fail with it.
- [`peek` without a value moves the value] → The compiler finds it, and the answer names the other form.
