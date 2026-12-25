# Proposal

## Why

A coding agent needs many calls for one code change: read, edit, rename, compile, repair. Each call costs a new model request, and a bad edit stays on the disk until the agent finds it.
Sculta shows a better shape for 3D work: one short script in one call, a strict check, and an automatic rollback. `hcode` brings that shape to code.

## What Changes

- Add `hcode`, a headless code editor for agents: one Rust binary with a CLI and an MCP server. It has no screen and no key bindings.
- Add a small pipe language, `hcode-pipe`. One script selects code, changes it, and shows the result: `sym("Store::load") | rename("load_doc")`.
- Make each script one transaction. All changes reach the disk, or none do.
- Check Rust changes with the compiler by default. If a change adds an error, `hcode` puts the old files back and returns the error.
- Add Rust `rename` and `refs` that know the meaning of the code, through `rust-analyzer`.
- Add a transaction history with undo in the MCP server.
- Use the `anchor-mcp` 0.6.0 library for symbols, syntax checks, safe writes, and deny rules. `hcode` does not copy that code, and `anchor-mcp` does not change.
- Add a benchmark against `anchor-mcp` alone. Its result decides if the project grows.

What `hcode` takes from each editor:

| Editor | Idea | In `hcode` |
| --- | --- | --- |
| Vim | A verb works on a text object | `sym("f") \| body \| replace(...)` |
| Emacs | The editor is a set of commands that a program can call | One script language for all functions |
| IDEA | Safe refactors, wider selection, find usages | `rename`, `up`, `refs`, compiler check |
| VS Code | Many cursors, language servers | A verb on many matches, `rust-analyzer` |

Not in this change:

- Semantic functions for languages other than Rust. Symbol edits and syntax checks work in the 10 languages of `anchor-mcp`.
- Extract, inline, move, and change-signature refactors.
- Variables, functions, and loops in the language.
- A test runner, a debugger, a formatter, a WASM build, a user interface, and a plugin system.
- An undo history that stays after a restart.

## Capabilities

### New Capabilities

- `edit-script`: the pipe language: how a script selects, narrows, changes, and shows code.
- `workspace-transactions`: all-or-nothing writes, dry runs, undo, protection of the work of others, and file limits.
- `semantic-refactoring`: rename and references that follow the meaning of Rust code.
- `change-verification`: the syntax check and the compiler check, and the rollback after a new error.
- `agent-interface`: the MCP tools, the CLI, and the size of their answers.

### Modified Capabilities

None. The project has no specs yet.

## Impact

- **Code:** all new. The repository has only OpenSpec files now.
- **Dependencies:** `anchor-mcp` (Git, pinned to commit `ccc17d5`), `rmcp`, `schemars`, `clap`, `serde`, `serde_json`, `ignore`, `regex`, `similar`, `tokio`. `anchor-mcp` already brings all of them. Rust 1.90 or later, the minimum of `anchor-mcp`.
- **Programs on the computer:** `cargo` for the compiler check, `rust-analyzer` for `rename` and `refs`. Both run build scripts and macros of the project.
- **License:** MIT, the same as `anchor-mcp` (assumption). Sculta is GPL-3.0, so `hcode` takes ideas from it and no code.
- **Similar projects:** `poly-lsp-mcp`, `minas`, `dyad`, `symforge`, and others already give agents symbol edits or rename. `poly-lsp-mcp` also reverts edits that add errors. The part to prove is the full task in one script. The benchmark measures it.
