# Spec Delta

## Purpose

Gives C++ projects the same promise as Rust projects: a change that does not compile or breaks a test does not stay.

## ADDED Requirements

### Requirement: The compiler checks C++ changes
After a change of a C++ file with a `compile_commands.json`, the system SHALL compile the changed files and all files that include them. In the mode `strict`, a new error SHALL take the script back.

#### Scenario: Error in a different file
- **WHEN** a script removes a method from a header, and a file that the script does not change calls it
- **THEN** the script is taken back, and the answer has the place of the call

### Requirement: A file without a check is in the answer
If no compile command reaches a changed C++ file, the answer SHALL name the file and the reason.

#### Scenario: New file
- **WHEN** a script makes a `.cpp` file that is not in the build
- **THEN** the answer says that there is no check for it

### Requirement: Tests by name
`test(name)` SHALL run the test with this name. A name without a test SHALL be in the answer.

#### Scenario: Broken test
- **WHEN** a script breaks the test that it names
- **THEN** the script is taken back, and the answer has the output of the test

### Requirement: The definition is the symbol
If a C++ name has declarations and one definition, `sym` SHALL select the definition.

#### Scenario: Method in a header and a source file
- **WHEN** a script has `sym("Store::load") | body`
- **THEN** the body in the source file is selected
