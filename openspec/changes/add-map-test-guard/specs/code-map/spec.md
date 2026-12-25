# Spec Delta

## Purpose

Shows an agent in some lines where it is in the code and what is still open, also after it lost the start of a long chat.

## ADDED Requirements

### Requirement: Symbols on the map
`context` SHALL put its symbols on the map. The map SHALL have the last 8. `map` SHALL show for each one its place, its state, and for Rust what it calls, its types, its uses, and its tests, from the code as it is now. `map("signatures")` SHALL also show signatures and places.

#### Scenario: After a context
- **WHEN** an agent used `context` for `load`, and then uses `map`
- **THEN** the map has `load` with its links, without code

### Requirement: Open points
The map SHALL mark code that the agent did not see, code that someone else changed after the agent saw it, and a caller that the agent did not look at after its own change of the symbol. It SHALL tell for each test if it passed, failed, did not run, or did not run since the last change.

#### Scenario: Caller after a change
- **WHEN** the agent saw `go`, which calls `load`, and then changed `load`
- **THEN** the map marks `go` as not looked at since the change

#### Scenario: Change by a person
- **WHEN** a person changed `helper` after the agent saw it
- **THEN** the map says that someone else changed it

### Requirement: Focus follows the symbol
The map SHALL follow a symbol through a rename, a move, and an undo by `hcode`. If a symbol does not exist now, the map SHALL say `GONE`.

#### Scenario: Rename and undo
- **WHEN** the agent renames `load` to `read` and then takes it back
- **THEN** the map shows `read`, and then `load`

### Requirement: Context shows what is new
`context` SHALL show only the names of types and functions that the agent saw and that are the same. `context("all")` SHALL show their code.

#### Scenario: Second context
- **WHEN** an agent uses `context` for the same symbol two times
- **THEN** the second answer has the code of the symbol and only the names of its types
