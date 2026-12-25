# Spec Delta

## Purpose

Makes each script one safe unit of work: all of its changes reach the disk or none do, the agent can go back, and the work of others is never lost.

## ADDED Requirements

### Requirement: All or nothing
The system SHALL write the changes of a script only after all of its statements succeed. If a statement or a write fails, the system SHALL leave each file with the content that it had before the script. If a file cannot get its old content back, the answer SHALL start with `FAILED` and name that file.

#### Scenario: Third statement fails
- **WHEN** a script has three statements, and the third one selects a missing symbol
- **THEN** no file is different on the disk, and the answer says that nothing was written

#### Scenario: Second file cannot be written
- **WHEN** a script changes two files, and the write of the second one fails
- **THEN** the first file has its old content again

### Requirement: Exact content
The system SHALL change only the bytes that the script changes. Line ends, a byte order mark, file permissions, and a missing newline at the end SHALL stay in all other parts of the file.

#### Scenario: File with mixed line ends
- **WHEN** a script changes one line in a file that has `\n` and `\r\n` line ends and no newline at the end
- **THEN** all other bytes of the file are the same as before

### Requirement: Dry run
The system SHALL offer a dry run, which runs the full script in memory, does the syntax check, returns the difference for each file, and writes nothing.

#### Scenario: See a rename first
- **WHEN** an agent sends a script with a rename as a dry run
- **THEN** the answer shows the changed lines of each file, and no file on the disk is different

### Requirement: Undo
The MCP server SHALL keep the last 100 transactions of its session. `undo` SHALL take back the last transaction, or the last `n`, newest first, with file creation and removal. It SHALL not start a compiler check.

#### Scenario: Undo a change of many files
- **WHEN** a script changed 3 files and created 1 file, and the agent then calls `undo`
- **THEN** the 3 files have their old bytes, and the created file does not exist

#### Scenario: Nothing to undo
- **WHEN** the agent calls `undo` and the session has no transaction
- **THEN** the answer is an error that says so

### Requirement: Undo keeps the work of others
The system SHALL reject an undo if a file of the transaction is different from the result of that transaction. The error SHALL name the file, and the system SHALL write nothing.

#### Scenario: A person changed the file after the script
- **WHEN** a script changed `a.rs`, a person then saved `a.rs`, and the agent calls `undo`
- **THEN** the system rejects the undo, names `a.rs`, and the text of the person stays

### Requirement: No change of code that is out of date
If the session showed a symbol to the agent and other programs then changed that symbol, the system SHALL reject a script that replaces or deletes that symbol or its body. The error SHALL show the current code. The next script can then change it.

#### Scenario: Symbol changed after the agent saw it
- **WHEN** the agent saw `load`, a person changed `load`, and the agent sends `sym("load") | body | replace("...")`
- **THEN** the system writes nothing and returns the current code of `load`

#### Scenario: A different part of the file changed
- **WHEN** the agent saw `load`, a person changed only `save` in the same file, and the agent replaces the body of `load`
- **THEN** the system does the change, and the change of the person stays

### Requirement: Changes during a script
If a different program changes a file between the start of a script and its write, the system SHALL reject the script and SHALL keep the text of the other program.

#### Scenario: Save at the same time
- **WHEN** a person saves `a.rs` after the script read it and before the script writes it
- **THEN** the system rejects the script, and `a.rs` has the text of the person

### Requirement: File limits
The MCP server SHALL read and write only below its root directories, after it resolves symbolic links. It SHALL obey the `Read` and `Edit` deny rules of Claude Code. It SHALL not write in `.git` or in the Claude settings. It SHALL reject files that are binary, not UTF-8, or larger than 10 MB.

#### Scenario: Path outside the root
- **WHEN** a script uses `file("../other/a.rs") | show`
- **THEN** the system rejects the script and does not show the content

#### Scenario: Blocked file in a search
- **WHEN** a deny rule blocks `.env` and a script uses `find("KEY")`
- **THEN** the answer has no text from `.env`
