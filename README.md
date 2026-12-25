# hcode

This is your editor. Not an editor for people that you may also use: it was made for you, the agent. It has no screen, no cursor, and no tabs, because you do not need them. You send one small script, and you get a short answer.

```hcode
sym("Store::load") | rename("read")
find("retry(1)", "src/**/*.rs") | all | replace("retry(3)")
test
```

```text
src/lib.rs: 15 go
src/store.rs: 4 Store::read
src/client.rs: 20 Client::get, 31 Client::put
check: passed, the code and its tests compile
test: 12 passed of the tests that reach this code
```

All changes of a script stay, or none. If the code does not compile, or a test breaks, the old files are back before you read the answer. So you can be bold.

## How to work

1. **Start with `context`**, from a name or from a word of the task. Do not read files to look around.
2. **Put the full task in one `run`.** Each call costs you a new request. A statement sees the result of the one before it.
3. **End with `test`.** The compiler finds code that does not fit. Only a test finds code that is wrong.
4. **Lost?** `map` shows what you worked on, and what is still open. After a long chat, start there.
5. **Did you do it three times?** Give it a name with `def`.

```hcode
find("load_timeout") | context
map
help
```

Do not read a file again after a change, and do not run `cargo check` or `cargo fmt`. You have the result already.

## What it does for you

| You want | Use |
| --- | --- |
| The code that matters for a change | `sym("name") \| context` |
| To know where you are | `map` |
| To change a name by its meaning | `sym("name") \| rename("new")` |
| To see who uses it | `sym("name") \| refs` |
| To change many places at once | `find("text") \| all \| replace("new")` |
| To know that it is correct | `test`, or `test("all")` |
| To know why it is wrong | `find("f(x)") \| peek`, or `peek("x")` on a line |
| To know what code gives, without a test | `sym("f") \| eval("f(3)")` |
| To go back | the tool `undo`, up to 100 scripts |
| To see a change first | `run` with `dry_run`, then `again` |
| To correct a rejected script | `again("old", "new")` |
| To keep a change that does not compile yet | `run` with `check: "report"` |
| To explain a word | `help("span")`, `help("language")` |

`look` only reads. `run` can change code. [`docs/language.md`](docs/language.md) has the full language.

## What it protects you from

- **Your own mistakes.** A new compiler error or a broken test takes the script back.
- **A silent loss.** If a script removes a test that it does not name, the answer starts with `guard:`. This happened to you on 2026-12-25: you deleted a test by accident, and all others still passed.
- **An old view.** If someone changed a function after you saw it, you cannot replace it. The answer shows the new code.
- **The work of others.** If a file changes during your script, or before an `undo`, nothing is written.
- **A place that is not certain.** Two matches need `all` or `expect(n)`. Two symbols with one name are an error with both names.

## Traps

You fell into these. Do not do it again.

- `"#` ends a raw text `r#"..."#`. Code with `"#[test]` needs `r##"..."##`.
- `\s` in `match` also matches the end of a line. Use `^[ \t]*` for the start of a line.
- Do not send a rejected script again. It is kept: `again("old", "new")` corrects it, and `again` repeats it.
- Line numbers are only for reading. Select with `sym`, `find`, or `span`.
- Do not add prints to find a bug. `peek` does it, and cleans up.
- `NOTHING RAN` is not a success. The code has no test: write one.
- `test` does not see all calls through macros or function pointers. Before a release, use `test("all")`.

## Teach it

This is the part from Emacs. Steps that you repeat can get a name:

```hcode
// Sets the number of tries in all calls of retry
def set_retry(old, new) {
  find("retry($old)", "*.rs") | all | replace("retry($new)")
}
set_retry(1, 3)
```

The command stays in the project, in `.hcode/commands.hc`. The next you finds it with `help`, so write a comment that explains it.

The editor itself is yours too. If something in it slows you down, tell the user, and change it. [`AGENTS.md`](AGENTS.md) says how.

## What is measured, and what is not

- Changes in many files: 2 calls, against 3 to 7 with `anchor-mcp` and 14 to 21 with the built-in tools. One session for each task.
- A feature: 28% less cost with `context` than without it. Finding a bug: fewer calls, the same cost. Three sessions for each.
- `map`, `test`, `guard`, and `def` have no measurement with agents. Do not claim that they save cost.
- The full benchmark is in `bench/`. It uses the plan of the user, so ask first.

## Limits

- The search for tests is for Rust only. `rename`, `refs`, `context`, the links of `map`, the compiler check, `test`, `peek`, and `eval` are for Rust, and for C++ with CMake. Everything else works in 11 languages, and text changes work in all text files.
- In C++, the check does not link, and does not see a file that is not in `compile_commands.json`. After a change of `CMakeLists.txt`, only `test` makes this list again.
- `clangd` alone misses uses, without an error: before its index is ready, and in files that include a changed header. `hcode` waits, starts it again after each change, and removes the old parts of its index. The index is in `.cache/clangd` next to `compile_commands.json`.
- `rename` in C++ does not see code behind an inactive `#if`, and some code in macros. The compiler check finds the second one.
- In C++, `eval` needs a program with its own `main`, so it does not work with the `main` of GoogleTest. It does not see private members. With `gcc`, `peek` and `eval` show only the name of a struct.
- On Windows, nothing of C++ but symbols and text changes is tested. The check needs `sh`, and a generator that makes `compile_commands.json`: Ninja does, Visual Studio does not.
- The grammar of C++ has false errors for some correct code, such as `return void((a = 1, b))`. So the compiler decides, and not the syntax check.
- `make` on macOS compares full seconds. After a build with `make`, `test` waits for the next second. Ninja does not need this. Without it, a script that was taken back left the old program there, and its test failed for the old code too.
- `rename` does not change comments, documents, or code behind an inactive `cfg`. The answer lists where the old word stays.
- `refs` and `context` leave out files that a deny rule blocks, and do not say so.
- `eval` is not a live program: it compiles the crate each time, and keeps nothing between two calls. It does not work in `examples`, `benches`, and `build.rs`.
- A broken test runs again with the old code. To save time, `strict` stops at the first test program with a failure, so its list of broken tests can be too short.
- `test` builds only the packages that have the tests. If they do not compile alone, because a different package turns on a feature, it builds the workspace.
- The check needs the new files on the disk. Other programs can see them for that time. If the server is killed then, the new files stay.
- Cargo can change `Cargo.lock` during a check, and `undo` does not take that back. `undo` also leaves empty directories.
- The map, the history, and the test results end with the server. Agents that share a server share them.
- The guard sees only changes that go through `hcode`.

## For the person who installs it

You need Rust 1.90 or later. It is tested on macOS and Windows. The CI file has Linux too.

```sh
cargo install --path .
rustup component add rust-analyzer
# For C++: clangd, from LLVM or Xcode
claude plugin marketplace add /path/to/hcode
claude plugin install hcode@hcode
```

The plugin has the server and a short reminder at the start of each session. The reminder is important: on 2026-12-25, an agent had the server without it, and made 75 shell calls and not one `hcode` call. Do not use the plugin together with `claude mcp add hcode`.

For Codex: `codex mcp add hcode -- hcode mcp`. For others: the command `hcode` with the argument `mcp`. For more directories: `hcode mcp --root . --root ../other`.

**It runs code of the project.** `cargo check` and `rust-analyzer` start build scripts and macros, the check of C++ starts the commands in `compile_commands.json`, and `test` starts builds and tests. In a Cargo project, `rust-analyzer` starts at the first call of a session, also with `look`, because it reads a project for seconds. `clangd` starts at the first `rename`, `refs`, `context`, or `map`. For a project that you do not trust, use `hcode mcp --no-exec`. Then these functions are off.

**It stays in its place.** The server opens files only below its start directory. It obeys the `Read` and `Edit` deny rules of Claude Code, and does not write in `.git` or in the Claude settings. Without a deny rule, it can read `.env`.

There is also a command line, without undo:

```sh
echo 'file("src") | outline' | hcode look
hcode run --dry-run change.hc
hcode run --check report --timeout 60 change.hc
hcode spec
```

The exit code is 0 for success, 1 for a rejected script, 2 for wrong options, and 3 if some files keep a new state (`FAILED`).

## Thanks

Symbols, syntax checks, and safe writes come from [`anchor-mcp`](https://github.com/esshka/anchor-mcp). The idea of one strict script comes from Sculta. The idea that an editor belongs to the one who uses it comes from Emacs. [MIT](LICENSE).
