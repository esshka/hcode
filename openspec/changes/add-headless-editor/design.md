# Design

## Context

See `proposal.md` for the reason and `specs/` for the behavior. The repository has no code yet.

Facts that shape the design. All measurements are from 2026-12-24, on this computer (macOS, `rustc` 1.100.1), with a copy of `anchor-mcp` (about 350 KB of Rust):

| Fact | Result |
| --- | --- |
| Modules of `anchor-mcp` 0.6.0 that `hcode` needs | Public: `store::Workspace`, `doc::Doc`, `edit::{plan, apply, find_symbol}`, `syntax::check`, `lang`, `deny`, `render` |
| `anchor_mcp::batch::edit` with edits made from a line diff, on random texts | Not exact if the file has mixed line ends or no newline at the end |
| `rust-analyzer`, start until ready | 3 to 6 s, with built dependencies |
| Rename of a method, first and second call | 531 ms and 2 ms: 7 files, 14 edits |
| Rename of a module | Gives the text edits and a file move |
| Rename on text that is not on the disk, with a new file | Correct, also for a short struct literal (`title: name`) |
| Errors that `rust-analyzer` finds in unsaved text | 2 of 5: it missed an unknown method, an unknown name, and a use after a move |
| `cargo check`, first and after one change | 17 s and 0.4 s. With all targets and one error: 1.6 s |
| One wrong call in the library, with `--all-targets` | Two messages for the same place, with different text |

Published results agree on one point: edits by position fail without a sign when the file moves, and edits by content fail with an error ([Look Before You Leap](https://arxiv.org/html/2609.11957v1): a shift of one line damages 99.1% of files with line-number edits). Edits by symbol name were the most reliable format in one small test ([AST Edits](https://geometricagi.github.io/2026/04/02/ast-edits.html)).

## Goals / Non-Goals

**Goals:**

- One call for one task: select, change, rename, and check.
- State is data. A script makes a new state from an old one. Only the edges read the disk, write it, or start programs.
- Small enough to measure soon.

**Non-Goals:**

- An index on the disk, a file watcher, or a daemon. `rust-analyzer` watches files itself.
- A general interface for language servers. There is one server now. A second language decides the form of the interface.
- Speed for very large repositories. `sym(name)` without a path searches all files.

## Decisions

### 1. One crate, with a pure core

```text
script text ──parse──> Vec<Statement>
Overlay (old Docs, new Docs) + Statement ──exec──> Overlay + output
Overlay ──commit──> disk ──check──> keep, or commit in the other direction
```

| Module | Content | I/O |
| --- | --- | --- |
| `script.rs` | The parser: text to statements, with positions | No |
| `overlay.rs` | `Overlay`: for each path, the `Doc` at the start and the `Doc` now | Reads through `Workspace` |
| `select.rs` | Sources and selection steps | Reads through `Overlay` |
| `change.rs` | Change steps: a selection and a text to a new `Doc` | No |
| `exec.rs` | Runs the statements over the overlay | No direct I/O |
| `seen.rs` | What the agent saw, as one checksum for each symbol | No |
| `report.rs` | The text of an answer, with its size limit | No |
| `commit.rs` | Writes an overlay, takes it back, the history | Yes |
| `lsp.rs` | The JSON-RPC client | Yes |
| `rust.rs` | `rename` and `refs` with `rust-analyzer` | Yes |
| `check.rs` | `cargo check` and the comparison of errors | Yes |
| `session.rs` | One call from start to end: the only place with changing state | Yes |
| `mcp.rs`, `main.rs` | The server and the CLI. No logic | Yes |

*Alternative:* a workspace with a crate for each part, as Sculta has. There is one binary and no second user, so the borders cost more than they give.

### 2. A script language, not more JSON tools

A pipe script puts dependent steps in one call: the second statement works on the result of the first. A JSON list of edits, as in `anchor_edit`, cannot do that, because all its anchors refer to the files before the call.
The words come from names that models know: Unix pipes, Rust raw strings, `find`, `replace`. The parser is written by hand: the grammar has only statements, steps, text, and numbers.

Changes by line number are not in the language. `span(first, last)` and `find(text)` select by content, so they fail with an error if the file changed.

*Alternatives:* a Lua or Rhai interpreter gives loops and variables, but models then write programs, and the security border is larger. Vim or Emacs commands are short, but a wrong key changes code without an error.

### 3. Selections and overlay

A selection is a list of `{path, bytes, kind}` in file order, where `kind` is symbol, body, text, lines, or file. It is valid for one overlay state. A change step makes new `Doc` values and ends the statement, so no selection becomes old.

Changes of symbols and full lines go through `anchor_mcp::edit::plan` and `apply` on the current `Doc`, so the rules for indentation, comments above a symbol, and shared declarations are the same as in `anchor-mcp`. Changes of a text match are direct byte splices.

A search first looks for the text of the name in each file, and parses only the files that contain it.

### 4. Commit with the write functions of `Workspace`, not with `batch::edit`

`batch::edit` cannot write all results exactly (see Context). `Workspace::{lock, load, replace, create, remove, rename}` take full `Doc` values, are exact, compare the disk before the write, and use an atomic rename. `commit.rs` locks all paths in order, compares each file with the `Doc` from the start of the script, does the syntax check, and then writes. After an error, it takes back the earlier files.

A commit is a function of two states, so an undo is a commit from new to old. No second mechanism is necessary. The history is a list of `(old, new)` pairs in memory, 100 entries.

*Alternative:* make `write_all` public in `anchor-mcp`. That removes about 50 lines here, but needs a release there. Do it if a third user needs it.

### 5. The server knows what the agent saw

`anchor-mcp` asks the agent to send a version with each edit. `hcode` keeps the checksum of each symbol when it shows all of it. One `Doc` for each path is not sufficient: a later look at a different symbol would hide that the first one changed. A `replace` or `delete` of a symbol compares the checksums, and rejects the script if they differ. If `hcode` never showed the symbol, the change is accepted, because the agent possibly used a different tool to read it. The answer then says how many lines were removed.

*Limit:* agents that share one server also share this memory.

### 6. `rust-analyzer` through a small client

The first `rename` or `refs` starts the server. The client asks for UTF-8 positions, waits for `experimental/serverStatus` with `quiescent: true`, and sets `checkOnSave: false`, so there is only one compiler run.

Before a request, the client sends the overlay text of each changed file (`didOpen`, `didChange`). For a rename, it also sends the text of each file in the answer that is not open yet, and asks again until there is no new file. Thus the positions always refer to text that `hcode` knows. The edits go into the overlay, not to the disk.

`anchor-mcp` has no symbols for struct fields and local names. For these, `rename` and `refs` also accept one text match that is the name: `sym("User") | find("name") | rename("title")`.

The messages are plain `serde_json` values. Five methods are necessary, so a crate with all protocol types gives little.

### 7. The compiler check runs after the write

`cargo check` reads the disk, and `rust-analyzer` misses too many errors to replace it. So the sequence in the mode `strict` is:

1. Commit. Run `cargo check --workspace --all-targets --message-format=json`.
2. No errors: complete. This is the usual case, with one run.
3. Errors: take back the commit and run the check again. This gives the old errors.
4. If there are no new errors, or if one or more old errors are gone, commit again and report. If not, stay with the old files and report the new errors.

No stored result of an earlier check is used, because other programs can change files between calls.
An error is one entry for each code and place, so the two messages of a library and its tests count one time. For the comparison, its key is the path, the error code, and the text of the source line, not the message or the line number.

*Alternative:* check in a copy of the project. Then no other program sees the broken state, but it needs a second build directory and a copy step. Use it if the short broken state causes problems.

### 8. MCP server

`rmcp` over stdio, as in `anchor-mcp`. One `Mutex<Session>` puts the calls in sequence. Each call runs in `spawn_blocking`, so the protocol stays responsive. The programs that `hcode` starts never get its stdout. The description of `run` contains the short language reference. A test measures the 4,000 bytes.

### 9. The benchmark is a gate

`bench/live.py` follows the method of `anchor-mcp`: a real agent, a copy of a project at a fixed commit, and a hidden test for the grade. The arms are the built-in tools, `anchor-mcp`, and `hcode`. The tasks are the 5 of `anchor-mcp` and 3 that need meaning: a rename with equal names, a signature change with callers in tests, and a module rename.

The project continues to more languages only if `hcode` has no more wrong results than `anchor-mcp`, and has a lower cost or fewer calls on the 3 new tasks. If not, `rename` and the check are better as two functions in `anchor-mcp`.

## Risks / Trade-offs

- [Models do not know the language and write wrong scripts] → Few words, errors with the place and the valid steps, and a count of rejected scripts in the benchmark.
- [Agents ignore the server and use built-in tools, as `anchor-mcp` found] → Server instructions and a session reminder in the benchmark setup. A plugin comes after the gate.
- [The disk has broken code for the time of a check] → The time is short in projects with a warm build. `off` and `report` have no second state change. Decision 7 has the alternative.
- [`cargo check` and `rust-analyzer` run code of the project] → `--no-exec` starts neither. The README says it.
- [`look` is marked as read-only, but `refs` starts `rust-analyzer`, which runs build scripts] → The README says it, and `--no-exec` prevents it.
- [Code behind an inactive `cfg` or in some macros is not renamed, and the check does not see it] → The rename reports text matches of the old name that stay.
- [A client stops waiting before a long check ends] → The server still finishes the transaction: it keeps it or takes it back. The caller can give a shorter `timeout`.
- [The process is killed during a check in the mode `strict`] → The unchecked change stays on the disk, in full. Git shows it. A journal on the disk can come later.
- [`anchor-mcp` changes its Rust functions] → The version is pinned to a commit.
- [Many similar projects exist] → The benchmark decides early, before work on more languages.
