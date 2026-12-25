# Tasks

## 1. Commands

- [x] 1.1 Split the parser into `syntax.rs` and `script.rs`; verify that all old tests pass
- [x] 1.2 Add `def`, values, step commands, the checks, and the size limit in `commands.rs`; verify with `a_command_is_the_same_as_its_text`, `wrong_commands_are_errors`, and `commands_have_a_size_limit`
- [x] 1.3 Write definitions to `.hcode/commands.hc`, and keep searches out of it; verify with the tests in `tests/it/commands.rs`
- [x] 1.4 Add `help`, and describe the commands in `docs/language.md`; verify that each example of the document is a correct script

## 2. Context

- [x] 2.1 Add `context` for Rust symbols; verify with `all_that_a_change_needs`
- [x] 2.2 Keep blocked files out of `refs` and `context`; verify with `blocked_files_stay_closed`

## 3. Small problems from the first benchmark

- [x] 3.1 Accept escapes of regular expressions in normal text; verify with an example in `docs/language.md`
- [x] 3.2 Say that the check includes the tests; verify with `a_correct_change_stays`

## 4. Measurement

- [x] 4.1 Compare the old and the new version in the tasks "add a feature", "change one function", and "find a bug", 3 times each; verify that the results are in `design.md`
- [x] 4.2 Let `context` start from a match, accept module paths, and show the code of called functions, because the first measurement showed that agents need this; verify with `large_code_has_a_signature_and_a_short_function_shows_more` and the second measurement
- [x] 4.3 Add a cost that does not depend on the prompt cache to `bench/live.py`; verify it on the saved sessions
