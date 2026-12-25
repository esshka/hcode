# Tasks

## 1. The server

- [x] 1.1 Start `clangd`, and wait for its index; verify with `refs_and_context_join_the_header_and_the_code`
- [x] 1.2 Remove old parts of the index; verify with `a_changed_header_does_not_hide_uses`, which fails without it

## 2. The steps

- [x] 2.1 `rename`; verify with `rename_changes_the_header_the_code_and_the_uses`, and with a copy of a large project
- [x] 2.2 `refs`, `context`, and `map`; verify with `refs_and_context_join_the_header_and_the_code`
- [x] 2.3 Errors for what does not work; verify with `what_cpp_cannot_do_says_so`
- [x] 2.4 Describe it in the documents and in the reminder; verify that the definitions have 4,000 bytes or fewer
