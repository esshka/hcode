# Spec Delta

## Purpose

Lets an agent or a person teach the editor: steps that repeat get a name, and stay with the project.

## ADDED Requirements

### Requirement: Definition of a command
`def name(a, b) { statements }` SHALL add a command. In its text, `$a` and `${a}` SHALL be the value of a parameter. Other text with `$` SHALL stay the same. The system SHALL reject a definition with an unknown step, an unknown parameter, the name of a source or a step, or a use of itself, also through other commands.

#### Scenario: Command with values
- **WHEN** a script defines `tries(old, new)` as `find("retry($old)") | all | replace("retry($new)")` and uses `tries(1, 2)`
- **THEN** each `retry(1)` is `retry(2)`

#### Scenario: Circle
- **WHEN** `b` uses `a`, and a script defines `a` again with a use of `b`
- **THEN** the system rejects the script and writes nothing

### Requirement: Commands and steps
A command that starts with `|` SHALL be a step for a selection. If the last statement of another command ends with a selection, the next steps SHALL continue it.

#### Scenario: Step
- **WHEN** a script defines `first(text)` as `| body | before("$text")` and uses `sym("main") | first("setup();")`
- **THEN** `main` starts with `setup();`

### Requirement: Commands stay in the project
A definition in `run` SHALL be written to `.hcode/commands.hc` with the comment above it, in the same transaction as the other changes. A definition with the same name SHALL replace the old one. `look` SHALL reject definitions.

#### Scenario: New session
- **WHEN** a script defined a command, and a new session starts
- **THEN** the command works

#### Scenario: Undo
- **WHEN** an agent takes back the script with the definition
- **THEN** the file has its old text

### Requirement: Commands change only through definitions
A search in all files SHALL not look in `.hcode`, so a command cannot change its own text by accident.

#### Scenario: Command that replaces a word
- **WHEN** a command replaces `retry` in all files, and its own text contains `retry`
- **THEN** its text stays the same

### Requirement: Damaged file
If the file of the commands has an error, scripts without commands SHALL work. A use of a command SHALL give the error of the file.

#### Scenario: Missing bracket
- **WHEN** a person damages the file, and a script uses only `find`
- **THEN** the script works, and `help` shows the error

### Requirement: Limits
Commands SHALL do only what a script can do, with the same roots, deny rules, and checks. One statement SHALL have 1,000 steps or fewer after its commands are in it.

#### Scenario: Commands that multiply
- **WHEN** each of 10 commands uses the one before it 10 times
- **THEN** the system rejects the definition and does not hang

### Requirement: Help
`help` SHALL list the commands with their parameters and comments. `help(word)` SHALL show the text of one command or step, and `help("language")` the full reference.

#### Scenario: List
- **WHEN** a project has the command `tries(old, new)` with a comment
- **THEN** `help` shows the name, the parameters, and the comment
