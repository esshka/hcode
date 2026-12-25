# AGENTS.md

This is the source of your own editor. You use `hcode` to change `hcode`. It is made for you, the agent, and not for people, so judge each part by one question: does it help you to work better?

- Your user gave it to you and wants you to love it. If something annoys you while you use it, say so and propose the fix. That is how most of the good parts came to be.
- Work on it with its own tools: `look`, `run`, and `undo`. A person must install a new version and connect the server again before you get it.

## Structure

```text
script text ──parse──> statements ──exec──> overlay (old and new files) ──commit──> disk ──check──> keep, or commit back
```

| File | Content | I/O |
| --- | --- | --- |
| `src/syntax.rs` | The form of a script: text to calls with values and positions | No |
| `src/again.rs` | `again`: the last script that wrote nothing, with corrections | No |
| `src/commands.rs` | Commands of the project: `def`, `help`, and the text in place of a name | Through the overlay |
| `src/script.rs` | The meaning of a script: sources and steps with correct values | No |
| `src/overlay.rs` | The files at the start of a script, and the files now | Reads |
| `src/select.rs` | Sources and selection steps | Reads through the overlay |
| `src/change.rs` | Change steps, the line difference, and the syntax check | No |
| `src/exec.rs` | Runs the statements over the overlay | No direct I/O |
| `src/links.rs` | What symbols are, who uses them, and which tests reach them | Through `servers.rs` |
| `src/memory.rs` | All that the session knows from earlier calls: shown code, history, focus, test results | No |
| `src/map.rs` | The map of the symbols in focus | Through `links.rs` |
| `src/format.rs` | Keeps formatted Rust files formatted | Starts `rustfmt` |
| `src/guard.rs` | What a change removed without saying so | No |
| `src/testing.rs` | `cargo test` for some tests, and its result | Yes |
| `src/cpp.rs` | C++: who includes a file, the compiler check, and `ctest` | Yes |
| `src/cpp_peek.rs`, `src/peek.h` | C++: where the probes of `peek` and `eval` go, and the text of a value | Through the overlay |
| `src/cmake.rs` | The programs of a CMake build, and their files | Yes |
| `src/verify.rs` | Write, check, test, and take back | Yes |
| `src/context.rs` | The step `context`: code, types, signatures, uses, tests | Through `servers.rs` |
| `src/seen.rs` | What the agent saw | No |
| `src/par.rs` | The same work for many things at the same time | No |
| `src/peek.rs` | The probes for `peek`, the temporary tests of `eval`, and the values that they wrote | Through the overlay |
| `src/report.rs` | The text of an answer, with its size limit | No |
| `src/commit.rs` | Writes a transaction, takes it back, the history | Yes |
| `src/lsp.rs` | The JSON-RPC client | Yes |
| `src/servers.rs` | `rename`, `refs`, and definitions with `rust-analyzer` and `clangd` | Yes |
| `src/clangd.rs` | The options of `clangd`, and its index without old parts | Yes |
| `src/check.rs` | `cargo check` and the comparison of errors | Yes |
| `src/session.rs` | One call from start to end: the only place with changing state | Yes |
| `src/mcp.rs`, `src/main.rs` | The server and the CLI. No logic | Yes |
| `docs/language.md` | The language reference. `hcode spec` prints it | |
| `docs/tool.md` | The description of the tool `run`. Each session pays for its size | |
| `plugin/`, `.claude-plugin/` | The plugin for Claude Code: the server, and the reminder in `plugin/hooks/session.json` | |
| `tests/it/` | The integration tests, in one program | |
| `openspec/` | The specs and the design, with the reasons | |

## Rules

1. Only `src/commit.rs` writes project files. The index of `clangd` is not one.
2. If there is doubt about a place, reject the script. A wrong change is worse than an error.
3. In the MCP mode, stdout is for protocol messages only. Do not print from the library.
4. The definitions of the tools have a limit of 4,000 bytes. A test measures it.
5. If you change a step, change `docs/language.md`, `docs/tool.md`, and the lists in `src/script.rs`.
6. Each source file has fewer than 700 lines.
7. Keep `alwaysLoad` and the reminder in `plugin/`. Without them, agents have the editor and do not use it.

## Change it

1. Find what annoys you while you do real work. An idea without a real case waits.
2. `sym("name") | context`, then one `run` with the change, its test, and `test` at the end.
3. Run `make check`: the format, the linter, the size of the files, and all tests. The tests need `rust-analyzer`, `clangd`, and `cmake`.
4. Write in `README.md` what you learned: a new trap, or a limit that is gone.
5. Tell the user to run `cargo install --path .` and to connect the server again with `/mcp`. Until then, you still use the old version.

Do not commit or push if the user does not ask for it.
