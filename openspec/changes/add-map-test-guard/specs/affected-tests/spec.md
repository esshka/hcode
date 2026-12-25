# Spec Delta

## Purpose

Finds code that compiles but is wrong, with only the tests that matter for a change.

## ADDED Requirements

### Requirement: Tests that reach the change
`test` SHALL run after all changes of the script and after the compiler check. It SHALL run the tests that reach a changed symbol, also through other functions, and new and changed tests. Without a change, it SHALL run the tests of the map. `sym(name) | test` SHALL run the tests of a selection, and `test("all")` all tests.

#### Scenario: One of two tests
- **WHEN** a script changes `one`, and only `test_one` uses it
- **THEN** `test_one` runs, and `test_two` does not

### Requirement: Broken tests take the script back
In the check mode `strict`, the system SHALL take the script back if a test fails that passes with the old code. The answer SHALL have the output of up to 5 failed tests. A test that also fails with the old code SHALL not count.

#### Scenario: Wrong result that compiles
- **WHEN** a script changes the result of `one` from 1 to 7 and uses `test`
- **THEN** the old files come back, and the answer has the message of `test_one`

#### Scenario: Test that was broken before
- **WHEN** `test_one` fails with the old code too
- **THEN** the change stays, and the answer says so

### Requirement: No false success
If no test reaches the change, the answer SHALL say that nothing ran. The system SHALL also say if the search stopped at its limit, and which tests did not run.

#### Scenario: Code without a test
- **WHEN** a script changes a function that no test reaches, and uses `test`
- **THEN** the change stays, and the answer has `NOTHING RAN`

### Requirement: Tests run code
`look` SHALL reject `test`. With `--no-exec`, a script with `test` SHALL be rejected before a write. A dry run SHALL only list the tests.

#### Scenario: Project that is not trusted
- **WHEN** the server runs with `--no-exec`, and a script uses `test`
- **THEN** the system writes nothing and says why
