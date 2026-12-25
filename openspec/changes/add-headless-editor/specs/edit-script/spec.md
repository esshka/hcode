# Spec Delta

## Purpose

Defines `hcode-pipe`, the small language in which an agent selects, changes, and shows code. One script can hold a full task, so the agent needs one call.

## ADDED Requirements

### Requirement: Script structure
A script SHALL be a sequence of statements. A statement SHALL be one source, then zero or more steps, joined with `|`. A new line or `;` SHALL end a statement, but a line that starts with `|` SHALL continue the statement before it. `//` SHALL start a comment. Each statement SHALL see the result of the statements before it.

#### Scenario: Pipe on more than one line
- **WHEN** a script has `sym("load")` on one line and `| rename("load_doc")` on the next line
- **THEN** the system runs them as one statement

#### Scenario: A later statement sees an earlier change
- **WHEN** statement 1 renames `load` to `load_doc` and statement 2 is `sym("load_doc") | show`
- **THEN** statement 2 finds the symbol and shows its new code

### Requirement: Text literals
The system SHALL accept `"..."` with the escapes `\n`, `\t`, `\\`, and `\"`, and raw text `r"..."` and `r#"..."#` with one or more `#`, as in Rust. Raw text SHALL reach the file without a change to its characters, except that line ends SHALL follow the file.

#### Scenario: Code with quotes and backslashes
- **WHEN** a script replaces a body with `r#"println!("a\n");"#`
- **THEN** the file contains `println!("a\n");` with the backslash and the `n` as two characters

### Requirement: Sources
The system SHALL give these sources: `sym(name)` for one symbol, `file(path)` for one file or directory, `find(text)` for each place with this exact text, and `match(regex)` for each match of a regular expression. `find` and `match` SHALL accept a glob as a second value, and SHALL skip files that Git ignores.

#### Scenario: Symbol without a path
- **WHEN** a script uses `sym("Workspace::load")` and one symbol in the project has this name
- **THEN** the system selects that symbol

#### Scenario: Symbol with a path
- **WHEN** a script uses `sym("src/store.rs::load")`
- **THEN** the system looks only in `src/store.rs`

#### Scenario: Name with more than one meaning
- **WHEN** a script uses `sym("load")` and three symbols match
- **THEN** the system rejects the script and lists the path and the full name of each match

#### Scenario: Text search in some files
- **WHEN** a script uses `find("TODO", "src/**/*.rs")`
- **THEN** the system selects each `TODO` in the Rust files below `src`

### Requirement: Narrower and wider selections
The system SHALL give these steps, which change the selection and not the code: `body` (the code inside a function or type), `find(text)` and `match(regex)` (matches inside the selection), `line` (the full lines), `up` (the smallest symbol around it), and `span(first, last)` (from the line with the first text to the next line with the last text).

#### Scenario: Match inside a symbol
- **WHEN** a script uses `sym("load") | find("unwrap()")`
- **THEN** the system selects only the places of `unwrap()` inside `load`

#### Scenario: From a match to its function
- **WHEN** a script uses `find("legacy_flag") | up`
- **THEN** the system selects each symbol that contains a match, each one time

#### Scenario: First text of a span is not unique
- **WHEN** a script uses `file("a.rs") | span("let x", "}")` and `let x` is on two lines
- **THEN** the system rejects the script and gives the two line numbers

### Requirement: Empty selections are errors
The system SHALL reject a script if a source or a step before a change selects nothing. For a missing symbol, the error SHALL name up to 5 symbols with a similar name.

#### Scenario: Wrong symbol name
- **WHEN** a script uses `sym("lod") | delete` and only `load` exists
- **THEN** the system rejects the script, writes nothing, and names `load` in the error

### Requirement: Changes of many places are explicit
If a selection has more than one place, a change step SHALL need `all` or `expect(n)` before it. `expect(n)` SHALL reject the script if the number of places is not `n`.

#### Scenario: Many matches without permission
- **WHEN** a script uses `find("foo") | replace("bar")` and there are 4 matches
- **THEN** the system rejects the script and gives the number 4 and the places

#### Scenario: Many matches with permission
- **WHEN** a script uses `find("foo") | all | replace("bar")` and there are 4 matches
- **THEN** the system changes the 4 places

#### Scenario: Wrong number
- **WHEN** a script uses `find("foo") | expect(3) | replace("bar")` and there are 4 matches
- **THEN** the system rejects the script and writes nothing

### Requirement: Change steps
The system SHALL give these change steps: `replace(text)`, `sub(old, new)` for whole words in the selection, `before(text)` and `after(text)` for new lines, `delete`, and `create(text)` for a file that does not exist. `delete` on `file(path)` SHALL remove the file. For `body | replace(text)`, the system SHALL correct the indentation to the place in the file.

#### Scenario: New body with wrong indentation
- **WHEN** a script replaces the body of a method with text that has no indentation
- **THEN** the new lines have the indentation of the old body

#### Scenario: Whole words only
- **WHEN** a script uses `sym("f") | sub("line", "row")` and `f` contains `line` and `newline`
- **THEN** the system changes `line` and keeps `newline`

#### Scenario: Create a file that exists
- **WHEN** a script uses `file("src/a.rs") | create("...")` and `src/a.rs` exists
- **THEN** the system rejects the script and writes nothing

### Requirement: Output steps
The system SHALL give these output steps, which change nothing: `show` (the code with line numbers), `lines(a, b)` (these lines of a file with line numbers), `outline` (the symbols with signatures and lines), and `count`. A statement that ends without an output step or a change step SHALL behave as if it ends with `show`.

#### Scenario: Outline of a directory
- **WHEN** a script uses `file("src") | outline`
- **THEN** the output lists the symbols of each source file below `src`

#### Scenario: Line numbers are not a target for a change
- **WHEN** a script uses `file("a.rs") | lines(3, 5) | delete`
- **THEN** the system rejects the script and names `span` and `find` as the correct steps

### Requirement: Script errors show the place
If a script has an error, the system SHALL give the statement number, the line and column in the script, and the reason. For an unknown step, the error SHALL list the valid steps.

#### Scenario: Unknown step
- **WHEN** a script uses `sym("f") | remove`
- **THEN** the error gives the place of `remove` and the list of valid steps, and nothing is written
