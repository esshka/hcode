# AGENTS.md

`hcode` is a headless code editor for agents: a CLI and an MCP server that run scripts in a small pipe language.

## Structure

```text
script text ──parse──> statements ──exec──> overlay (old and new files) ──commit──> disk ──check──> keep, or commit back
```

| File | Content | I/O |
| --- | --- | --- |
| `src/syntax.rs` | The form of a script: text to calls with values and positions | No |
| `src/commands.rs` | Commands of the project: `def`, `help`, and the text in place of a name | Through the overlay |
| `src/script.rs` | The meaning of a script: sources and steps with correct values | No |
| `src/overlay.rs` | The files at the start of a script, and the files now | Reads |
| `src/select.rs` | Sources and selection steps | Reads through the overlay |
| `src/change.rs` | Change steps, the line difference, and the syntax check | No |
| `src/exec.rs` | Runs the statements over the overlay | No direct I/O |
| `src/links.rs` | What symbols are, who uses them, and which tests reach them | Through `rust.rs` |
| `src/memory.rs` | All that the session knows from earlier calls: shown code, history, focus, test results | No |
| `src/map.rs` | The map of the symbols in focus | Through `links.rs` |
| `src/guard.rs` | What a change removed without saying so | No |
| `src/testing.rs` | `cargo test` for some tests, and its result | Yes |
| `src/verify.rs` | Write, check, test, and take back | Yes |
| `src/context.rs` | The step `context`: code, types, signatures, uses, tests | Through `rust.rs` |
| `src/seen.rs` | What the agent saw | No |
| `src/report.rs` | The text of an answer, with its size limit | No |
| `src/commit.rs` | Writes a transaction, takes it back, the history | Yes |
| `src/lsp.rs` | The JSON-RPC client | Yes |
| `src/rust.rs` | `rename`, `refs`, and definitions with `rust-analyzer` | Yes |
| `src/check.rs` | `cargo check` and the comparison of errors | Yes |
| `src/session.rs` | One call from start to end: the only place with changing state | Yes |
| `src/mcp.rs`, `src/main.rs` | The server and the CLI. No logic | Yes |
| `docs/language.md` | The language reference. `hcode spec` prints it | |
| `docs/tool.md` | The description of the tool `run`. Each session pays for its size | |
| `tests/it/` | The integration tests, in one program | |
| `openspec/` | The specs and the design, with the reasons | |

## Rules

1. Only `src/commit.rs` writes project files.
2. If there is doubt about a place, reject the script. A wrong change is worse than an error.
3. In the MCP mode, stdout is for protocol messages only. Do not print from the library.
4. The definitions of the tools have a limit of 4,000 bytes. A test measures it.
5. If you change a step, change `docs/language.md`, `docs/tool.md`, and the lists in `src/script.rs`.
6. Each source file has fewer than 700 lines.

## Check

`make check` runs the format, the linter, the size of the files, and all tests. The tests need `rust-analyzer`.
