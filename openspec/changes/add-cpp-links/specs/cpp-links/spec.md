# Spec Delta

## Purpose

Tells an agent who uses a C++ symbol and what it uses, by its meaning and not by its text.

## ADDED Requirements

### Requirement: All uses or an error
`refs` of a C++ symbol SHALL give all uses in the files that the build compiles, or an error. It SHALL not answer from an index that is not complete or not current.

#### Scenario: Header with a new type
- **WHEN** a parameter gets a new type in a header and its source file, and a third file calls the function
- **THEN** `refs` has the call in the third file

#### Scenario: Change in the same script
- **WHEN** a script changes a C++ file and then uses `refs`
- **THEN** the script is rejected, and the answer says to use a new one

### Requirement: Rename
`rename` SHALL change the declaration, the code, and all uses. In the mode `strict`, a result that does not compile SHALL not stay.

#### Scenario: Method in a header
- **WHEN** a script has `sym("Store::load") | rename("read")`
- **THEN** the header, the source file, and the callers have the new name

### Requirement: Context joins the two parts of a function
`context` SHALL show the declaration of a function together with its code, and SHALL say that it does not know the tests.

#### Scenario: Function with a declaration
- **WHEN** an agent asks for the `context` of a method in a source file
- **THEN** the answer has the line in the header, and not as code that the method calls

### Requirement: What is missing is an error
Without a `compile_commands.json`, the answer SHALL say how to make it. `peek`, `eval`, and `test` after a selection SHALL be rejected for C++.

#### Scenario: Project without a build
- **WHEN** an agent uses `refs` in a project without a database
- **THEN** the error has the command of CMake
