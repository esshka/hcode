# Spec Delta

## Purpose

Gives an agent the code that matters for a change of a symbol in one short answer, so that it does not read full files.

## ADDED Requirements

### Requirement: Context of a symbol
The step `context` SHALL show, for 1 to 8 Rust symbols and in this sequence: the code, the types and the functions of the project that it uses, the uses outside tests, and the tests that reach it. A type or function with more than 60 lines SHALL have only its signature, and so SHALL the functions after 250 lines.

#### Scenario: Method with a helper
- **WHEN** a script uses `sym("Store::load") | context`, and `load` calls `helper` and has a parameter of the type `Mode`
- **THEN** the answer has the code of `load`, the declaration of `Mode`, the code of `helper`, and each line that calls `load`

#### Scenario: Code that has no relation
- **WHEN** the same file has a type that `load` does not use
- **THEN** the answer does not have that type

### Requirement: Start from a word
A match in a selection SHALL stand for the symbol around it. Tests and modules SHALL count only if there is no other code. If there are too many symbols, the error SHALL name them. `sym` SHALL accept the name of a Rust module file in front of a name.

#### Scenario: Word of the task
- **WHEN** a script uses `find("load_timeout") | context`, and the word is in one function and in one test
- **THEN** the answer has the context of the function

#### Scenario: Path with a module
- **WHEN** a script uses `sym("store::load") | context`, and `load` is a function in `src/store.rs`
- **THEN** the system finds it

### Requirement: Short functions
If all selected symbols have 8 lines or fewer, the answer SHALL also have what the longer functions behind them use.

#### Scenario: Function that passes the work on
- **WHEN** `short` only calls `middle`, and `middle` calls `inner`
- **THEN** the answer has the code of `middle` and `inner`

### Requirement: Tests through other functions
The list of tests SHALL include tests that reach the symbol through other functions, up to 4 levels, the nearest first. It SHALL show 20 names or fewer, and the number of the others.

#### Scenario: Shared test helper
- **WHEN** two test programs call `load` through a helper in `tests/common`
- **THEN** the list has the tests of the two programs

### Requirement: Context counts as seen
The code in a `context` SHALL be code that the agent saw.

#### Scenario: Change by a person after the context
- **WHEN** an agent used `context` for a symbol, a person changed the symbol, and the agent replaces it
- **THEN** the system rejects the script and shows the current code

### Requirement: Closed files stay closed
`context` and `refs` SHALL leave out code from files that a deny rule blocks or that are outside the roots. A `rename` that must change such a file SHALL fail.

#### Scenario: Caller in a blocked file
- **WHEN** a deny rule blocks `src/secret.rs`, which calls `load`
- **THEN** `context` and `refs` have no text from that file, and a rename of `load` is rejected
