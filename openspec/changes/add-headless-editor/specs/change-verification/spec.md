# Spec Delta

## Purpose

Finds broken code before the agent continues. A change that adds a syntax error or a compiler error does not stay on the disk, unless the agent asks for it.

## ADDED Requirements

### Requirement: Syntax check before the write
The system SHALL reject a script if its final result adds a syntax error to a file in a language that it can parse. Errors that were in the file before SHALL not cause a rejection. The result between two statements can have errors.

#### Scenario: Missing brace
- **WHEN** a script replaces a body with text that has one `}` too few
- **THEN** the system writes nothing and gives the line of the error

#### Scenario: Broken only between statements
- **WHEN** statement 1 removes a brace, and statement 2 adds it again
- **THEN** the system accepts the script

### Requirement: Compiler check of Rust changes
After a script changes a `.rs` file, `Cargo.toml`, or `Cargo.lock` in a Cargo workspace, the system SHALL run the compiler check for all targets of that workspace, with tests. The mode SHALL be `strict`, `report`, or `off`, and `strict` SHALL be the default.

#### Scenario: Clean change
- **WHEN** a script changes a Rust function and the project compiles
- **THEN** the change stays, and the answer has one line that says that the check passed

#### Scenario: Error in a test
- **WHEN** a script changes a function signature, and only a test still uses the old one
- **THEN** the check finds the error

#### Scenario: No Cargo project
- **WHEN** a script changes only a Python file
- **THEN** the change stays, and the answer says that there was no compiler check

### Requirement: Strict mode puts the old code back
In the mode `strict`, the system SHALL take back all changes of the script if they add a compiler error. The answer SHALL start with `REJECTED`, and SHALL give the message and the place of each new error, up to 10, with its line of code.

#### Scenario: Call of a method that does not exist
- **WHEN** a script adds a call of a method that does not exist, in the mode `strict`
- **THEN** all files have their old bytes, and the answer has the compiler message with the path, line, and code

### Requirement: Old errors do not block a change
In the mode `strict`, the system SHALL not count an error that the project had before the script. The answer SHALL give the number of the old errors.

#### Scenario: Project was already broken
- **WHEN** the project has 2 compiler errors, and a script makes a correct change in a different function
- **THEN** the change stays, and the answer says that 2 old errors stay

### Requirement: Repairs of broken code stay
The compiler can hide errors behind other errors. Thus, in the mode `strict`, the system SHALL keep a change that removes one or more old errors, also if the check then shows errors that were not visible before. The answer SHALL list these errors.

#### Scenario: Repair makes a hidden error visible
- **WHEN** the library has 1 error that hides an error in a test, and a script repairs the library
- **THEN** the change stays, and the answer lists the error in the test as visible now

### Requirement: Report mode
In the mode `report`, the system SHALL keep the changes and give the compiler errors of the result. In the mode `off`, it SHALL not start the compiler, and the answer SHALL say so.

#### Scenario: Step in a large refactor
- **WHEN** a script changes a signature in the mode `report`, and 6 callers do not compile
- **THEN** the change stays, and the answer gives the 6 errors

### Requirement: Check that cannot finish
If the compiler check cannot start or is not complete in the time limit, the mode `strict` SHALL take back the changes, and the error SHALL name the reason and the other modes. The time limit SHALL be 300 seconds if the caller does not give one.

#### Scenario: Time limit
- **WHEN** the check needs more time than the limit in the mode `strict`
- **THEN** the system stops the compiler, puts the old bytes back, and the answer names `report` and `off`

### Requirement: Mode without programs of the project
The system SHALL have a start option `--no-exec`. With it, the system SHALL not start the compiler or the language server, because both can run code of the project. The answers SHALL say that these functions are off.

#### Scenario: Project that is not trusted
- **WHEN** the server runs with `--no-exec` and a script changes a Rust file
- **THEN** no build script or macro of the project runs, and the answer says that there was no compiler check
