# Spec Delta

## Purpose

Shows an agent why code is wrong: the values that the code really has while a test runs.

## ADDED Requirements

### Requirement: Value of an expression
`peek` after a text match SHALL show the result of this expression each time that it runs in a test.

#### Scenario: Call in a loop
- **WHEN** a script uses `find("helper(i)") | peek`, and a test runs the loop two times with the results 2 and 3
- **THEN** the answer has the two values in this sequence, with the place

### Requirement: Values at a line
`peek(value, ...)` SHALL show these values before the selected line runs. After a function, it SHALL show them at its start.

#### Scenario: Start of a function
- **WHEN** a script uses `sym("total") | peek("items.len()")`
- **THEN** the answer has the number of items for each call

### Requirement: Which tests run
`peek` SHALL run the 5 closest tests that reach the code, each one alone, and SHALL say for each one if it passed. If the script selects tests with `test`, it SHALL run these. If there is no test, the system SHALL say so.

#### Scenario: One selected test
- **WHEN** a script has `sym("adds") | test` and a `peek`
- **THEN** only `adds` runs

### Requirement: The code is the same after it
The system SHALL take the probes out after each `peek`, also if the code does not compile, a test fails, or the time limit is over. The line numbers SHALL be the numbers of the file. A script with `peek` and a change SHALL be rejected.

#### Scenario: Value without a text form
- **WHEN** a value does not have `Debug`
- **THEN** the answer has the error of the compiler, and the file has its old bytes

### Requirement: Programs are not disturbed
A probe SHALL not write to stdout or stderr. Values from a program that a test starts SHALL be in the answer too.

#### Scenario: Test that reads the output of a program
- **WHEN** a test starts the program and compares its stdout, and a probe is in `main`
- **THEN** the test passes, and the answer has the value

### Requirement: Peek runs code
`look` SHALL reject `peek`, and with `--no-exec` it SHALL be off.

#### Scenario: Read-only tool
- **WHEN** an agent sends `peek` to `look`
- **THEN** the system rejects it and names `run`
