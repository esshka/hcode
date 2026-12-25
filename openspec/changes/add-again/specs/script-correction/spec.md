# Spec Delta

## Purpose

Saves an agent from sending a long script again because of a small mistake.

## ADDED Requirements

### Requirement: Correct a rejected script
The session SHALL keep the last script of `run` that was rejected. `again(old, new)` SHALL put `new` in place of `old` in it and run the result as a full script, with all checks. `old` SHALL be in the script exactly one time. More `again` statements SHALL correct more parts, one after the other.

#### Scenario: Wrong step name
- **WHEN** a script with two statements is rejected because of `replacee`, and the agent sends `again("replacee", "replace")`
- **THEN** the two statements run

#### Scenario: Text that is there two times
- **WHEN** `old` is two times in the kept script
- **THEN** the system rejects the correction, gives the lines, and the kept script stays the same

### Requirement: Corrections add up
If the corrected script is rejected too, the session SHALL keep the corrected text.

#### Scenario: Two mistakes
- **WHEN** the first correction shows a second mistake, and the agent corrects only that
- **THEN** the script runs with the two corrections

### Requirement: Repeat without a change
`again` alone SHALL run the kept script. The session SHALL also keep the script of a dry run.

#### Scenario: After a dry run
- **WHEN** an agent looks at a dry run and then sends `again`
- **THEN** the change is written

#### Scenario: Code changed by a person
- **WHEN** a script is rejected because a person changed the code, and the error shows the new code
- **THEN** `again` runs the same script on it

### Requirement: No change two times
After a script is written, the session SHALL keep none. `look` SHALL not run `again`, and SHALL not change the kept script.

#### Scenario: Again after success
- **WHEN** an agent sends `again` after a script was written
- **THEN** the system rejects it and changes nothing
