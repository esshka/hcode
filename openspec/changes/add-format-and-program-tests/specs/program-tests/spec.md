# Spec Delta

## Purpose

Finds the tests of code that no test calls directly, so that `test` does not say that nothing reaches it.

## ADDED Requirements

### Requirement: Tests that start the program
If the search for tests arrives at the `main` of a program, the tests of the same package that start a program of the project SHALL count.

#### Scenario: Test with a process
- **WHEN** `main` uses `one`, and only a test that starts the program checks the result
- **THEN** a wrong change of `one` breaks this test and is taken back

### Requirement: Methods without a caller
If nobody calls a method by its name, the uses of its type, and of its trait in the project, SHALL count as its uses.

#### Scenario: Trait method
- **WHEN** a change is in `fmt` of the type `Shown`, and a tested function shows a value of this type
- **THEN** the test runs
