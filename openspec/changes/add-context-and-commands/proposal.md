# Proposal

## Why

In the first benchmark, `hcode` was cheaper than the other tools for changes in many files, but not for a feature. There, most of the cost was reading: the agent read about 31 KB of code to change one function and its command line. An agent also repeats the same steps, and has no way to keep them.

## What Changes

- Add the step `context`: for a Rust symbol, one short answer with its code, the types and signatures that it uses, its uses, and the tests that reach it.
- Add `def`: a name for steps. The command stays in the project and works in later scripts.
- Add `help`: the commands of the project, and the text about each step.
- Accept regular expressions such as `"\d"` and `"\{"` in normal text. Before, an agent lost a call for this.
- Say in the result of the check that it includes the tests. Before, an agent checked again.
- Fix: `refs` could show a line from a file that a deny rule blocks.

## Capabilities

### New Capabilities

- `code-context`: what an agent needs to know before it changes a symbol.
- `project-commands`: commands that an agent or a person adds to the project.

### Modified Capabilities

None in `openspec/specs`. The change `add-headless-editor` has the language and is not archived yet.

## Impact

- **Code:** new modules `syntax.rs`, `commands.rs`, and `context.rs`. `script.rs` keeps only the meaning of the steps.
- **Files in projects:** `.hcode/commands.hc`, only if somebody uses `def`.
- **Dependencies:** none.
