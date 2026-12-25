# Design

## Context

See `proposal.md`.

## Goals / Non-Goals

**Goals:** no second step after a change, and fewer wrong `NOTHING RAN`.

**Non-Goals:** formatters for other languages, and an option to turn the format off for one script.

## Decisions

### 1. The old text decides

`rustfmt(old) == old` means that the project wants this format in this file. No setting is necessary, and a file with its own style never gets a large difference. The cost is two short runs for each file.

### 2. The format happens in memory, before the write

So the syntax check, the dry run, the guard, and undo see the final text. *Alternative:* `cargo fmt` after the write. It changes files that the script did not touch.

### 3. More tests are better than a missed one

The uses of a type are more than the uses of one method. The search then finds tests that do not need the change. That costs time, but a missed test costs a wrong change.

## Risks / Trade-offs

- [Code shown by an earlier statement has the line numbers before the format] → Line numbers are only for reading.
- [A test starts a different program of the package] → It runs too, without harm.
