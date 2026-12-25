# Spec Delta

## Purpose

Says what a call must not wait for, and what it must still check.

## ADDED Requirements

### Requirement: Only the needed tests build
For tests that it finds, the system SHALL build only their packages. If this build fails, it SHALL build the workspace.

#### Scenario: Feature of a different package
- **WHEN** a package compiles only with a feature that a different package turns on
- **THEN** its test still runs

### Requirement: Early decision in strict
In the mode `strict`, the system SHALL stop after the first test program with a failure. If all failures are older than the script, it SHALL run all programs.

#### Scenario: New failure
- **WHEN** a script breaks a test in the first of two programs
- **THEN** the script is taken back, and the answer says that there can be more

#### Scenario: Old failure first
- **WHEN** the first program has an old failure, and the script breaks a test in the second one
- **THEN** the script is taken back, and the answer names the second test

### Requirement: Early start of the language server
In a Cargo project, the MCP server SHALL start `rust-analyzer` in the background at the first call. With `--no-exec`, it SHALL not start it.

#### Scenario: Search first
- **WHEN** the first call is a search, and the second one is `context`
- **THEN** `context` does not start a new server
