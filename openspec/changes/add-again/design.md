# Design

## Context

See `proposal.md`. A script is text, and the server lives longer than one call.

## Goals / Non-Goals

**Goals:** a correction costs as much as the mistake.

**Non-Goals:** a history of scripts, and `again` on the command line, where each call is a new process. There, a file with the script does the same.

## Decisions

### 1. `again` changes the text, not the parsed script

The correction works before the parser, so it also repairs a script that has no correct form. *Alternative:* the number of a statement and its new text. It needs a form that is correct up to that place.

### 2. One exact match

The rule is the same as for a change of code: a place that is not certain is an error.

### 3. Only `run` is kept, and only if it wrote nothing

So `again` can never do a change two times. A short wrong `look` does not push out a long script.

## Risks / Trade-offs

- [An agent does not know `again`] → The error of a rejected script has the form of the correction.
