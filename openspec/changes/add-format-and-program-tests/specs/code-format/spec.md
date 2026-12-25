# Spec Delta

## Purpose

Frees the agent from the format of its text, without changes in files that have their own style.

## ADDED Requirements

### Requirement: Formatted files stay formatted
If a Rust file of a Cargo project had the format of `rustfmt` before a script, the system SHALL format it after the script, with the settings and the edition of the project. A new Rust file SHALL get the format too. The answer SHALL name the files that got a different text.

#### Scenario: Text without a format
- **WHEN** a script replaces a body in a formatted file with `if x{one( )}`
- **THEN** the file has the text in the format of `rustfmt`

### Requirement: Other files keep their style
A file that did not have this format before SHALL only have the changes of the script, also if it moves.

#### Scenario: File with its own style
- **WHEN** a script changes one function in a file that is not formatted
- **THEN** all other lines are the same as before

### Requirement: No format is not an error
If `rustfmt` is not there, the change SHALL stay, and the answer SHALL say so. With `--no-exec`, the system SHALL not start it.

#### Scenario: Without programs
- **WHEN** the server runs with `--no-exec`
- **THEN** the text of the script is in the file as it is
