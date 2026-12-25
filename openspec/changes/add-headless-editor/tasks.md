# Tasks

## 1. Project setup

- [x] 1.1 Create the crate `hcode` (edition 2024, `rust-version` 1.90, MIT license, `.gitignore`) with the dependencies of `proposal.md` and `anchor-mcp` pinned to commit `ccc17d5`; verify that `cargo build` passes and that `hcode --version` prints the version
- [x] 1.2 Add `make check` (format, `clippy` with warnings as errors, tests, and a check that each source file has fewer than 700 lines) and a CI workflow for Linux and macOS; verify that `make check` passes, and that it fails with a source file of 701 lines
- [x] 1.3 Write `AGENTS.md` with the module table of `design.md`, the rule that only `commit.rs` writes project files, and the check command; verify that each file in the table exists or has a task here

## 2. Script language

- [x] 2.1 Implement the parser in `script.rs`: statements, pipes over more than one line, comments, escaped and raw text, numbers, and positions; verify with a table test for each scenario of "Script structure" and "Text literals"
- [x] 2.2 Reject unknown steps, wrong values, and a change after `lines`, with statement, line, column, and the valid steps; verify with the scenarios of "Script errors show the place" and "Line numbers are not a target for a change"
- [x] 2.3 Add a random-input test for the parser; verify that 100,000 random scripts give a result or an error and no panic
- [x] 2.4 Write `docs/language.md` with each source and step and one example, and print it with `hcode spec`; verify with a test that parses each example of the document

## 3. Select and show code

- [x] 3.1 Implement `Overlay` over `anchor_mcp::store::Workspace`; verify that it gives the changed text after a change and that the disk stays the same
- [x] 3.2 Implement the sources `sym`, `file`, `find`, and `match`, with globs, Git ignore rules, and deny rules; verify with the scenarios of "Sources", "Empty selections are errors", and "File limits"
- [x] 3.3 Implement `body`, `find`, `match`, `line`, `up`, `span`, `all`, and `expect`; verify with the scenarios of "Narrower and wider selections" and "Changes of many places are explicit"
- [x] 3.4 Implement `show`, `lines`, `outline`, and `count` with the `budget` limit; verify with the scenarios of "Output steps" and "Size limit of answers"
- [x] 3.5 Add `hcode look` for a file and stdin; verify with a CLI test that it shows a symbol of this repository and rejects a script with a change step

## 4. Change code in one transaction

- [x] 4.1 Implement `replace`, `sub`, `before`, `after`, `delete`, and `create` in `change.rs` with `anchor_mcp::edit`; verify with the scenarios of "Change steps" and a script whose second statement uses the result of the first
- [x] 4.2 Implement the commit in `commit.rs`: locks, comparison with the start of the script, syntax check, writes, and the way back after an error; verify with the scenarios of "All or nothing", "Changes during a script", and "Syntax check before the write"
- [x] 4.3 Add a random test for "Exact content" with mixed line ends, a byte order mark, no newline at the end, and lines longer than 1,000 characters; verify that 20,000 commits give the expected bytes, and that each undo gives the old bytes
- [x] 4.4 Implement the history and the undo as a commit from new to old; verify with the scenarios of "Undo" and "Undo keeps the work of others", with created, removed, and moved files and their permissions
- [x] 4.5 Implement the memory of shown code and its check for `replace` and `delete`; verify with the scenarios of "No change of code that is out of date"
- [x] 4.6 Add `hcode run` with `--dry-run`, the short answer, and the exit codes; verify with the scenarios of "Dry run", "Short answers to changes", and "Command line"

## 5. Compiler check

- [x] 5.1 Run `cargo check` with JSON output and a time limit, and read the errors: one entry for each code and place; verify with recorded output that has the same error from the library and its tests, and with a check that is stopped
- [x] 5.2 Implement the comparison of old and new errors as a pure function; verify with table tests for new errors, moved lines, old errors, and a repair that makes a hidden error visible
- [x] 5.3 Connect the modes `strict`, `report`, and `off`, and `--no-exec`, to `hcode run`; verify each scenario of `change-verification` on small Cargo projects in temporary directories, and verify that `--no-exec` does not run a build script that writes a file
- [x] 5.4 Describe the modes, the time limit, and the code that the check runs in `README.md`; verify that each command in the text runs as written

## 6. Rename and references

- [x] 6.1 Implement the JSON-RPC client in `lsp.rs`: start, UTF-8 positions, wait until ready, requests with a time limit, and the end of the process; verify with a test that starts `rust-analyzer` on a small project, and one with a missing program
- [x] 6.2 Send overlay text before each request, and repeat a rename until all its files are open; verify with the scenario "New call, then a rename" and with a new file that is not on the disk
- [x] 6.3 Implement `rename` for symbols, fields, and modules with a file move; verify with the scenarios of "Semantic rename" and "Rename of a module moves its file", and that `cargo check` passes after each one
- [x] 6.4 Report the text matches of the old name that stay; verify with the scenario "Old name in a document"
- [x] 6.5 Implement `refs`; verify with the scenario "Show the callers" and with `refs | all | replace(...)`
- [x] 6.6 Give the errors of "Clear errors without semantic support", and add `rename` and `refs` to `docs/language.md`; verify each scenario and the test of 2.4

## 7. MCP server

- [x] 7.1 Add `hcode mcp` with `look`, `run`, and `undo`, `--root`, and `--no-exec`; verify with a test that speaks the protocol over stdio and does a rename, a rejected change, and an undo
- [x] 7.2 Write the server instructions and the tool descriptions with the short language reference; verify with a test that the size is 4,000 bytes or fewer and that each example in it parses
- [x] 7.3 Put calls in sequence and run them outside the protocol thread; verify with two `run` calls at the same time, a ping during a long check, and a test that stdout has only protocol messages
- [x] 7.4 Describe the installation, the setup for Claude Code and Codex, the limits, and the comparison with `anchor-mcp` in `README.md`; verify that the setup commands work in a clean configuration

## 8. Benchmark and decision

- [x] 8.1 Write `bench/live.py` with the three arms and the 8 tasks of `design.md` decision 9, each with a hidden test; verify that the project without changes fails each hidden test, and that a correct hand-made change passes it
- [ ] 8.2 Ask the user for permission with an estimate of the cost, then run at least 3 repetitions of each task and arm; verify that each run has a saved result with grade, cost, calls, tokens, and rejected scripts
- [ ] 8.3 Write `bench/RESULTS.md` with the method, all results, the limits, and the decision of the gate in `design.md` decision 9; verify that a script makes the tables from the saved results
