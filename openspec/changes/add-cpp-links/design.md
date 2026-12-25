# Design

## Context

See `proposal.md`. Measured with Apple `clangd` 21 on a project with 182 compile commands.

| Case | Uses found |
| --- | --- |
| Before the index is ready | 76 of 82, without an error |
| After it: 17 to 26 seconds at the first start, 0.5 later | 82 |
| A header changed, and `clangd` started again | 0 of 1 in a small project, without an error |

## Goals / Non-Goals

**Goals:** all uses or an error.

**Non-Goals:** the tests that reach C++ code, `peek`, `eval`, and builds without `compile_commands.json`.

## Decisions

### 1. Wait for the end of the index

`clangd` reports the progress of its index, also if nothing is new. It starts the index after the first open file, so the file of the question is open first.

### 2. A new start for each state of the files

`clangd` does not look at files that change on the disk. Before each question, `hcode` compares the times and sizes of the files with those at the start. *Alternative:* open each changed file in the server. This does not help the files that include it.

### 3. Remove the old parts of the index

After a change of a header, `clangd` reads one file that includes it, and not all. If the type of a parameter changes, the uses in the other files belong to a function that does not exist now. So `hcode` removes each part that is older than a file that it includes, as `make` does.

### 4. Only `rename` can follow a change in one script

The index has the files on the disk. After a change in the same script, `refs` could miss uses, and nothing would find it. For `rename`, the compiler check finds it.

### 5. Other files stay closed

For `rust-analyzer`, all files of an answer are open. `clangd` compiles each open file, which takes seconds. Here, the text on the disk is the text of the script, so the positions are correct.

## Risks / Trade-offs

- [A new time with the old text, for example after `undo`] → One start of 0.5 seconds for nothing.
- [The options of the compiler change, and no file does] → `clangd` can keep old parts. The compiler check does not.
- [The database is in the main directory] → The index is there too, in `.cache`. Git must ignore it.
