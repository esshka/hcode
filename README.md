# hcode

A headless code editor for agents. An agent sends one small script. `hcode` selects the code, changes it, and runs the compiler. All changes of a script stay, or none.

```hcode
sym("Store::load") | rename("read")
find("retry(1)", "src/**/*.rs") | all | replace("retry(3)")
sym("Store::read") | body | show
```

```text
src/lib.rs: 15 go
src/store.rs: 4 Store::read
src/client.rs: 20 Client::get, 31 Client::put
check: passed, the code and its tests compile
src/store.rs
# Store::read
5|        1
```

If a script adds a compiler error, `hcode` puts the old files back and returns the error.

## Context

Before a change, an agent needs more than one function, but less than the files. `context` shows the code of a Rust symbol, the types and signatures that it uses, its uses, and the tests that reach it:

```sh
echo 'sym("Store::load") | context' | hcode look
```

The answer does not repeat types and functions that the agent saw already.

## Map

`context` puts its symbols on a map. `map` shows them in some lines, with what is still open: callers that the agent did not look at after its change, code that others changed, and tests that did not run. An agent that lost the start of a long chat finds its place again.

## Test

```hcode
sym("Store::load") | sub("first", "last")
test
```

`test` runs only the tests that reach the change, also through other functions. If one of them fails and passed before, the old files come back.

## Guard

If a script removes a test or a different symbol that it does not name, the answer starts with a warning. A lost test does not fail, so nobody sees it.

## Teach it

Steps that repeat can get a name. The command stays in the project, in `.hcode/commands.hc`, so you can keep it in Git and share it.

```hcode
// Sets the number of tries in all calls of retry
def set_retry(old, new) {
  find("retry($old)", "*.rs") | all | replace("retry($new)")
}
set_retry(1, 3)
```

`help` lists the commands of a project. A command can do only what a script can do.

## Install

You need Rust 1.90 or later. `rename`, `refs`, and `context` also need `rust-analyzer`. `hcode` is tested on macOS. The CI file has Linux too. It is not tested on Windows.

```sh
cargo install --path .
rustup component add rust-analyzer
```

**Claude Code:**

```sh
claude mcp add --scope user hcode -- hcode mcp
```

**Codex:**

```sh
codex mcp add hcode -- hcode mcp
```

**Other clients:** use the command `hcode` with the argument `mcp`. The server opens files only below its start directory. For more directories, use `hcode mcp --root . --root ../other`.

Agents often prefer their built-in tools. If yours does, add this line to `CLAUDE.md` or `AGENTS.md`: `Use the hcode tools to read and change code.`

## Tools

| Tool | Purpose |
| --- | --- |
| `look` | Runs a script that only reads |
| `run` | Runs a script that can change code |
| `undo` | Takes back the last scripts, up to 100, while the server runs |

[`docs/language.md`](docs/language.md) has the full language.

## Command line

```sh
echo 'file("src") | outline' | hcode look
echo 'sym("main") | show' | hcode run
hcode run --dry-run change.hc
hcode spec
```

The exit code is 0 for success, 1 for a rejected script, 2 for wrong options, and 3 if some files keep a new state (`FAILED`). The command line has no undo: use Git.

## Compiler check

After a change of a `.rs` file, `Cargo.toml`, or `Cargo.lock`, `hcode` runs `cargo check --workspace --all-targets`.

| Mode | New compiler errors |
| --- | --- |
| `strict` (default) | The old files come back, and the answer has the errors |
| `report` | The change stays, and the answer has the errors. For a refactor with more than one step |
| `off` | There is no check |

```sh
hcode run --check report change.hc
hcode run --check off change.hc
hcode run --timeout 60 change.hc
hcode run --no-exec change.hc
```

- Errors that the project had before do not count. A script that repairs an error always stays.
- The time limit is 300 seconds for each run of the compiler or of the tests. If the check cannot end, the mode `strict` puts the old files back.
- The check needs the new files on the disk. Other programs can see them for that time.

**This runs code of the project.** `cargo check` and `rust-analyzer` start its build scripts and macros, and `test` starts its tests. `rust-analyzer` starts at the first `rename`, `refs`, or `context`, also in `look`. For a project that you do not trust, use `--no-exec`, for the server too: `hcode mcp --no-exec`. Then there is no check, no `rename`, no `refs`, no `context`, and no `test`.

## What it protects

- If others changed a symbol after the agent saw it, a script cannot replace or delete it. The answer shows the new code.
- If others change a file during a script, or before an undo, `hcode` writes nothing.
- A new syntax error is rejected before the write, in 10 languages.
- The server obeys the `Read` and `Edit` deny rules of Claude Code. It does not write in `.git` or in the Claude settings.

## Limits

- `rename`, `refs`, `context`, `map` links, `test`, and the compiler check are for Rust only.
- `test` finds tests through function calls. It does not see calls through macros or function pointers. Before a release, use `test("all")`.
- If a test fails, the tests run again with the old code. In a large project, this takes time.
- The map and the test results end with the server.
- The guard sees only changes through `hcode`.
- `refs` and `context` leave out files that a deny rule blocks, and do not say so.
- `rename` does not change text in comments, documents, or code behind an inactive `cfg`. The answer lists where the old word stays.
- Agents that share one server also share its memory of shown code.
- If `hcode` is killed during a check, the new files stay. Git shows them.
- Cargo can change `Cargo.lock` during a check. An undo does not take that back.
- `undo` does not remove the empty directories of new files.
- Without a deny rule, the server can read `.env` below its root.

## Comparison with anchor-mcp

`hcode` uses the [`anchor-mcp`](https://github.com/esshka/anchor-mcp) library for symbols, syntax checks, and safe writes.

| | hcode | anchor-mcp 0.6.0 |
| --- | --- | --- |
| How an agent changes code | One script. A step can use the result of the step before it | A list of edits. All refer to the files before the call |
| How it proves that it knows the code | The server remembers what it showed | The agent sends the version of the file |
| Rename | By meaning, for Rust | By text, in each file |
| Compiler check with rollback | For Rust | No |
| Undo | The last 100 scripts, also many at once | The last edit of each file |
| Edits of single lines | By their text | By line anchors |
| If the code moved | Finds it by name or text | Also follows line anchors |
| Changed symbols against Git | No | Yes |
| Tools | 3 | 6 |

It is not known yet which one is better for agents. The benchmark in `bench/` will measure it.

## Development

`make check` runs all checks. [`AGENTS.md`](AGENTS.md) has the structure of the code.

## License

[MIT](LICENSE)
