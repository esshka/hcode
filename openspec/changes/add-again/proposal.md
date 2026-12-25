# Proposal

## Why

A rejected script writes nothing, which is correct. But the agent then sends the full script again. In real work on `hcode`, one script of about 100 lines went over the wire three times because of one wrong character. That is the largest waste of output tokens that we saw.

## What Changes

- The server keeps the last script of `run` that wrote nothing.
- `again(old, new)` corrects a part of it and runs it. `again` alone repeats it, for example after a dry run.
- The error of a rejected script says so.

## Capabilities

### New Capabilities

- `script-correction`: correct and repeat a script without sending it again.

### Modified Capabilities

None in `openspec/specs`.

## Impact

- **Code:** a new module `again.rs`. The rest of the program gets the corrected text, so all checks are the same.
- **Dependencies:** none.
