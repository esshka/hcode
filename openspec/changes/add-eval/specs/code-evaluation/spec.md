# Spec Delta

## Purpose

Shows an agent what code gives, without a test that it must write and remove.

## ADDED Requirements

### Requirement: Value of new code
`eval(code, ...)` SHALL run each code in the module of the selection, and SHALL show its value. Private names of the module SHALL work.

#### Scenario: Private function in a module
- **WHEN** a script uses `sym("twice") | eval("twice(3)")`, and `twice` is private
- **THEN** the answer has `twice(3) = 6`

#### Scenario: Statements
- **WHEN** the code is `let a = twice(1); a + 1`
- **THEN** the answer has the value of the last expression

#### Scenario: Panic
- **WHEN** the code panics
- **THEN** the answer has `FAILED`, the message, and the line in the file

### Requirement: Eval with peek
If a script has `eval` and `peek`, `peek` SHALL show the values while the code of `eval` runs.

#### Scenario: Code without a test
- **WHEN** no test reaches a function, and a script calls it with `eval` and has a `peek` in it
- **THEN** the answer has the values of both

### Requirement: The files are the same after an eval
The system SHALL take the code out after each `eval`, also if it does not compile or panics. A script with `eval` and a change SHALL be rejected.

#### Scenario: Code that does not compile
- **WHEN** the code uses a name that does not exist
- **THEN** the answer has the error with the code of the agent, and the file has its old bytes

### Requirement: Eval runs code
`look` SHALL reject `eval`, and with `--no-exec` it SHALL be off.

#### Scenario: Read-only tool
- **WHEN** an agent sends `eval` to `look`
- **THEN** the system rejects it and names `run`
