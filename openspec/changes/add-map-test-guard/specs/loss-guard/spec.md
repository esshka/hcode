# Spec Delta

## Purpose

Makes a loss visible: a test that is gone does not fail, so an agent and a person do not see it.

## ADDED Requirements

### Requirement: Warning about lost code
If a symbol is missing after a script, and the text of the script does not have its name, the answer SHALL start with a warning that names it, with tests first. The change SHALL stay. A symbol that moved to a different changed file SHALL not count.

#### Scenario: Span that is too long
- **WHEN** a script replaces some lines and removes the test `checks_more` with them, without its name
- **THEN** the first line of the answer names `checks_more`

#### Scenario: Wanted removal
- **WHEN** a script uses `sym("checks_a") | delete`
- **THEN** there is no warning

### Requirement: Warning about tests that do not run
The warning SHALL also name a Rust test that lost its `#[test]` or got `#[ignore]`.

#### Scenario: Ignored test
- **WHEN** a script adds `#[ignore]` to a test and does not name the test
- **THEN** the answer starts with a warning that names the test
