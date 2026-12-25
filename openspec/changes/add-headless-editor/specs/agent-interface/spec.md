# Spec Delta

## Purpose

Gives agents two ways to use the editor, an MCP server and a command line, with few tools and short answers.

## ADDED Requirements

### Requirement: Three MCP tools
The MCP server SHALL use stdio and SHALL give exactly three tools: `look` (a script that only reads), `run` (a script that can change code), and `undo`. `look` SHALL be marked as read-only. The names, descriptions, schemas, and server instructions together SHALL be 4,000 bytes or fewer, and SHALL be sufficient to write a correct script.

#### Scenario: Size of the definitions
- **WHEN** a client gets the instructions and the list of tools
- **THEN** there are three tools, and their JSON and the instructions have 4,000 bytes or fewer

#### Scenario: Change in a read-only tool
- **WHEN** an agent sends `sym("f") | delete` to `look`
- **THEN** the system rejects the script, writes nothing, and names `run`

### Requirement: Command line
The program SHALL have the commands `look`, `run`, `spec`, and `mcp`. `look` and `run` SHALL read the script from a file or from stdin. `run` SHALL have options for the check mode, the time limit, and the dry run. `spec` SHALL print the full language reference. The command line SHALL have no undo, because its history ends with the process.

#### Scenario: Script from stdin
- **WHEN** a user sends a script to `hcode run` through stdin
- **THEN** the system runs it in the current directory and prints the same answer as the MCP tool

#### Scenario: Exit codes
- **WHEN** `hcode run` ends
- **THEN** the exit code is 0 for success, 1 for a rejected script, 2 for wrong options, and 3 for `FAILED`

### Requirement: Short answers to changes
The answer of `run` SHALL give, for each changed file, its path and the new line range and symbol name of each changed place. It SHALL not repeat the code that the caller sent. After more than 12 places in one file, it SHALL give the number of the others.

#### Scenario: Rename in many files
- **WHEN** a rename changes 14 places in 7 files
- **THEN** the answer has one line for each file with its places, and one line for the check

### Requirement: Size limit of answers
`look` and `run` SHALL accept `budget`, the maximum size of the answer in tokens, with 8,000 as the default. The system SHALL stop at a full line and SHALL say what is missing and how to get it. Errors and the result of the check SHALL come before shown code.

#### Scenario: Large file
- **WHEN** an agent shows a file that is larger than the budget
- **THEN** the answer ends with a full line and gives the `lines(a, b)` step for the rest

### Requirement: One script at a time
One MCP server SHALL run its calls one after the other, in the sequence of their arrival. A long check SHALL not stop the server from answering protocol messages, such as a ping.

#### Scenario: Two calls together
- **WHEN** a client sends two `run` calls at the same time that change the same file
- **THEN** the second script sees the result of the first one

### Requirement: Clean protocol output
In the MCP mode, the system SHALL write only protocol messages to stdout.

#### Scenario: Output of the compiler
- **WHEN** a script starts a compiler check that prints warnings
- **THEN** stdout has only valid protocol messages
