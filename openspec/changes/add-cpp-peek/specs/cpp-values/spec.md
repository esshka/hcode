# Spec Delta

## Purpose

Shows an agent the values that C++ code really has, without a print that it must add and remove.

## ADDED Requirements

### Requirement: Values while a named test runs
For C++, `peek` SHALL run the tests that the script names, and SHALL show the values with the place in the file. Without a test and without `eval`, the answer SHALL say how to name one.

#### Scenario: Body of a loop without braces
- **WHEN** a script has `find("sum += ") | peek("sum")` for the only statement of a loop
- **THEN** the answer has the value for each round, and the loop gives the same result as before

### Requirement: Value of new code
`eval` SHALL run the code in a program of the build that uses the file, after the start of all global variables. It SHALL see the names of the file.

#### Scenario: Function without a name outside
- **WHEN** a script has `sym("hidden") | eval("hidden(5)")`, and `hidden` is in a namespace without a name
- **THEN** the answer has its value

#### Scenario: Inline function in a header
- **WHEN** the selection is in a header
- **THEN** the code runs, and the header has no new function

### Requirement: A value always has a text
If a type has no text form, the answer SHALL have the name of the type, and not an error.

#### Scenario: Struct with gcc
- **WHEN** a value is a struct without `<<`, and the compiler is `gcc`
- **THEN** the answer has `<Item>`

### Requirement: The files are the same after it
The system SHALL take the probes out in each case, also if the code does not compile or the program stops. The next build SHALL not have the probes.

#### Scenario: Assertion in the code
- **WHEN** the code of `eval` stops the program
- **THEN** the answer has `FAILED` with the message and the values before it, and the files have their old bytes
