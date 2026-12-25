# Spec Delta

## Purpose

Lets an agent rename a Rust symbol and find its uses by meaning, not by text, so equal names of different things stay apart.

## ADDED Requirements

### Requirement: Semantic rename
The step `rename(new)` SHALL rename one Rust symbol and all its uses in the workspace. It SHALL not change a different symbol with the same name. It SHALL need a selection of exactly one symbol, or of one place with its name.

#### Scenario: Two types with the same method name
- **WHEN** `Store::load` and `Config::load` exist, and a script uses `sym("Store::load") | rename("load_doc")`
- **THEN** the uses of `Store::load` have the new name, and `Config::load` and its uses are the same as before

#### Scenario: Field in a short struct literal
- **WHEN** a script renames the field `name` to `title`, and the code has `User { name }`
- **THEN** the code has `User { title: name }`

#### Scenario: Name that is not valid
- **WHEN** a script uses `rename("not valid")`
- **THEN** the system rejects the script with the reason and writes nothing

### Requirement: Rename sees the earlier statements
A rename SHALL work on the result of the earlier statements of the script, although that result is not on the disk.

#### Scenario: New call, then a rename
- **WHEN** statement 1 adds a new call of `load`, and statement 2 renames `load` to `load_doc`
- **THEN** the new call has the name `load_doc`

### Requirement: Rename of a module moves its file
If a rename of a Rust module needs a new file name, the system SHALL move the file in the same transaction.

#### Scenario: Module with its own file
- **WHEN** a script renames the module `store` to `storage`, and the module is in `src/store.rs`
- **THEN** the code is in `src/storage.rs`, `src/store.rs` does not exist, and all paths use `storage`

### Requirement: Rename reports text that stays
After a rename, the answer SHALL give the number of whole-word matches of the old name that stay in the project, for example in comments and documents, and the first 5 places.

#### Scenario: Old name in a document
- **WHEN** a script renames `load_doc`, and `README.md` contains `load_doc`
- **THEN** the answer names the line in `README.md`, and the file is the same as before

### Requirement: References
The step `refs` SHALL change a selection of one Rust symbol to a selection of all its uses, without the declaration. Each step for a selection of many places SHALL work on the result.

#### Scenario: Show the callers
- **WHEN** a script uses `sym("Store::load") | refs | show`
- **THEN** the answer shows each line that uses `Store::load`, with its path, line number, and enclosing symbol

### Requirement: Clear errors without semantic support
If the language server is not installed, stops, or is not ready in 120 seconds, `rename` and `refs` SHALL fail with the reason and a command that helps. For files in other languages, the error SHALL name `sub` as the text method. All other steps SHALL work without the language server.

#### Scenario: Language server not installed
- **WHEN** `rust-analyzer` is not on the computer and a script uses `rename`
- **THEN** the system writes nothing, and the error contains `rustup component add rust-analyzer`

#### Scenario: Rename in Python
- **WHEN** a script uses `rename` on a symbol in a `.py` file
- **THEN** the system writes nothing, and the error says that `rename` is for Rust only and names `sub`
