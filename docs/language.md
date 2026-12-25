# hcode-pipe

The language of your editor. A script selects code, changes it, and shows the result. All changes of a script stay, or none.

You do not need to learn all of it. `context`, `find`, `replace`, and `test` do most of the work. For the rest, ask `help("word")`.

## Structure

- A statement is one source and zero or more steps, joined with `|`.
- A new line or `;` ends a statement. A line that starts with `|` continues the statement before it.
- `//` starts a comment.
- A statement sees the result of the statements before it.
- A change step or an output step is the last step. Without one, the statement ends with `show`.

```hcode
// Rename a method, then show the result
sym("Store::load")
  | rename("read")
sym("Store::read") | show
```

## Text

`"..."` has the escapes `\n`, `\t`, `\\`, and `\"`. In `match`, other escapes such as `\d` stay as they are. Raw text, `r"..."` or `r#"..."#`, has no escapes. Use it for code. More `#` are possible, as in Rust.

```hcode
sym("main") | body | replace(r#"println!("a\n");"#)
```

## Sources

| Source | Selects |
| --- | --- |
| `sym(name)` | One symbol. In Rust, a module can be in front: `sym("store::load")`. If more symbols have this name, the error lists the names to use |
| `file(path)` | One file or directory. For `create`, a path that does not exist |
| `find(text)`, `find(text, glob)` | Each place with this exact text |
| `match(regex)`, `match(regex, glob)` | Each match of the regular expression. `^` and `$` are the start and the end of a line |
| `help`, `help(word)` | The commands of the project, or the text about one command or step. No steps can follow |
| `map`, `map("signatures")` | The symbols that you work on, their links, and what is still open. No steps can follow |
| `test`, `test("all")`, `test(name)` | Runs the tests that reach the changes of this script, all tests, or one test by its name. No steps can follow |
| `again`, `again(old, new)` | The last script that wrote nothing, with a correction. Only for `run`, and alone in the script |

A regular expression looks at the full file, so `\s` also matches the end of a line. For spaces at the start of a line, use `^[ \t]*`.

`find` and `match` skip the files that Git ignores, and `.hcode`. The glob starts at the working directory. A glob without `/` is for all directories.

```hcode
sym("Store::load")
sym("src/store.rs::load")
file("src/main.rs")
find("TODO", "src/**/*.rs")
match("fn \w+_old", "*.rs")
```

A symbol includes the comments and attributes directly above it. Symbols work in Rust, Go, TypeScript, JavaScript, Python, Ruby, Clojure, Dart, Swift, Kotlin, and C++. `rename`, `refs`, `context`, and the links of `map` work in Rust and C++ only.

## Selection steps

| Step | Result |
| --- | --- |
| `body` | The code inside the symbol |
| `find(text)`, `match(regex)` | The matches inside the selection |
| `line` | The full lines |
| `up` | The smallest symbol around the selection |
| `span(first, last)` | The lines from the one line with the first text to the next line with the last text |
| `refs` | All uses of a symbol, without the declaration |
| `all` | The same places. The next change can change all of them |
| `expect(n)` | As `all`, and an error if the number of places is not `n` |

A change of more than one place needs `all` or `expect(n)` before it.

```hcode
sym("Store::load") | body | show
sym("Store::load") | find("unwrap()") | line
find("legacy_flag") | up | outline
file("src/main.rs") | span("let config =", "};") | show
sym("Store::load") | refs | show
find("old.example.com") | all | replace("new.example.com")
find("retry(1)") | expect(2) | replace("retry(3)")
```

## Change steps

| Step | Change |
| --- | --- |
| `replace(text)` | Puts the text in place of the selection. After `body`, it corrects the indentation |
| `sub(old, new)` | Changes each whole word `old` in the selection. `line` does not match `newline` |
| `before(text)`, `after(text)` | Adds lines before or after the selection. After `body`, at the start or the end of the body |
| `delete` | Removes the selection. After `file`, it removes the file |
| `create(text)` | Makes the file. It must not exist |
| `rename(name)` | Renames a symbol and all its uses. For a Rust module, it also moves the file |

`rename` works on a symbol or on its name in the text, for example a field:

```hcode
sym("User") | find("name") | rename("title")
```

It lists the places where the old word stays, for example in documents.

```hcode
sym("Store::load") | body | replace(r#"
self.items.len()
"#)
sym("Store::load") | sub("count", "total")
sym("Store::load") | after(r#"
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }"#)
sym("main") | body | before("    setup();")
sym("Store::unused") | delete
file("src/token.rs") | create("pub struct Token;\n")
file("src/lib.rs") | before("mod token;")
file("src/old.rs") | delete
```

## Output steps

| Step | Output |
| --- | --- |
| `show` | The code with line numbers |
| `lines(a, b)` | These lines of a file. For output only, because line numbers move |
| `outline` | The symbols with signatures and lines |
| `count` | The number of places and files |
| `context`, `context("all")` | For up to 8 symbols: the code, the types and the functions that it uses, its uses, and the tests that reach it. A match stands for the symbol around it |
| `test` | Runs the tests that reach the selected symbols |
| `peek`, `peek(value, ...)` | Values of the code while its tests run |
| `eval(code, ...)` | The value of new code that runs in the module of the selection, or in the file for C++ |

```hcode
file("src/main.rs") | lines(5, 20)
file("src") | outline
find("unwrap()", "*.rs") | count
```

Start with `context` before you change code, with a name or with a word of the task. Functions and types up to 60 lines are complete. Larger ones have only their signature.

```hcode
sym("Store::load") | context
find("load_timeout", "src/**/*.rs") | context
```

Types and functions that you saw already, and that are the same, are only names in the next `context`. `context("all")` shows them again.

The tests in `context` can be reached through other functions, up to 12 levels. For helpers in the directory `tests`, it compares names only. `refs` and `context` leave out files that a deny rule blocks.

## Map

`context` puts its symbols on the map, up to 8. `map` shows them with their links, as they are in the code now. Use it after a long time, or before you finish.

```hcode
map
map("signatures")
```

```text
load  src/store.rs:42-60  changed by you
  calls: helper (changed by someone else)
  types: Item
  used by: go (not looked at since your change)
  tests: 1 passed: tests::direct; 1 not run since the last change: tests::through
```

A name without a mark means that you saw its current code. The map ends with the server.

## Tests

`test` runs after all changes and after the compiler check. It can start or follow other statements:

```hcode
sym("Store::load") | sub("first", "last")
test
```

```hcode
sym("Store::load") | test
test("all")
```

- `test` runs the tests that reach the changed symbols, also through other functions. Without a change, it runs the tests of the map.
- In the check mode `strict`, a test that fails now and passed before takes the script back. The next test programs then do not run, and the answer says so.
- If no test reaches the code, the answer says `NOTHING RAN`. That is not a success.
- If a trait or a macro calls a method, the uses of its type count. If the search arrives at `main`, the tests that start the program count.
- The search for tests has limits, and it does not see all calls through macros or function pointers. Before a release, use `test("all")`.
- `test` needs `run`, because it runs code. It works for Rust. For C++, see the next section.

## C++

```hcode
sym("Store::load") | body | replace("return a;")
test("load")
test("size")
```

- The project needs CMake and a `compile_commands.json`, in the directory of the project or in its `build`. To make it: `cmake -S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON`. Without it, there is only a syntax check, and the answer says so.
- After a change, the compiler reads the changed files and all files that include them. It does not link.
- `test` alone cannot find the tests that reach C++ code. Name the tests of `ctest`, one in each statement, or use `test("all")`. This also builds the project.
- If a function has a declaration and one definition, `sym` selects the definition. For the declaration, use the path of the header: `sym("src/store.h::Store::load")`.
- Overloads have one name. Select one with a part of its first line: `find("add(float a) {", "src/store.cpp") | up`.
- `rename`, `refs`, `context`, and `map` use `clangd`, which is a part of LLVM and of Xcode. They need `compile_commands.json` too.
- `context` shows the declaration in the header together with the code. It does not know the tests.
- The first use in a project reads all files, which can take a minute. Later, only what changed is new. After a change of a header, these are all files that include it.
- `rename` can follow other changes in a script. `refs`, `context`, and `map` cannot, because `clangd` reads the files on the disk: use a new script.
- `peek` and `eval` work in a different way: see their sections.

## Peek

`test` says that something is wrong. `peek` shows why. It puts a probe in the code, runs the tests that reach it, and takes the probe out again.

```hcode
find("helper(i)") | peek
```

```hcode
find("sum += ") | peek("sum", "i.size")
sym("Store::total") | peek("items.len()")
```

```text
tests::adds: passed
  src/store.rs:12 helper(i) = 2
  src/store.rs:12 helper(i) = 3
```

- Without a value, it shows the result of the selected expression, each time that it runs.
- With values, it shows them before the selected line runs. If you select a full call, it is right before this call, also in a closure. After `sym`, it is at the start of the function.
- It runs the 5 closest tests, each one alone. To select a test, add `sym("its name") | test` to the script.
- A value needs `Debug`. If it has none, look at a part of it.
- A script with `peek` cannot change code. To look into a change that breaks a test, write it with the check mode `report`, use `peek`, and then `undo` or repair it.
- It needs `run`, because it runs code. The files are the same after it.

For C++, name the test, or use `eval`:

```hcode
find("hidden(i.size)") | peek
find("sum += ") | peek("i.name", "sum")
test("load")
```

- A probe is before the smallest statement around the selection. For the values in a loop, select a part of its body, and not of its head.
- `clang` shows all fields of a struct. `gcc` shows only its name, if it has no `<<`.
- It needs CMake and C++17, and it builds the project two times: with the probes, and without them at your next `test`.

## Eval

`eval` answers "what does `f(3)` give?" without a test. It puts a temporary test at the end of the module, runs it, and takes it out again.

```hcode
sym("Store::load") | eval("Store::default().load(3)")
```

```hcode
sym("helper") | eval("helper(3)", "let a = helper(1); a + 1")
find("n * 2") | peek("n")
```

```text
eval: passed
  src/store.rs:12 n = 3
  helper(3) = 6
  src/store.rs:12 n = 1
  let a = helper(1); a + 1 = 3
```

- The selection only says in which module the code runs. There, it sees private functions too. `file("src/lib.rs") | eval(...)` is for the top of a file.
- Each value is separate. For names that stay, put statements in one value, with an expression at the end.
- With `peek` in the same script, the code of `eval` takes the place of the tests. So `peek` works for code that no test reaches.
- A panic is the answer `FAILED` with its message, and the values after it do not run.
- The value needs `Debug`. `await` does not work: start the runtime of the project in the code.
- Each call compiles the crate again, and nothing stays between two calls. What the code does to files or to a network stays.
- Like `peek`, it needs `run`, and its script cannot change code.

For C++, the code runs at the start of `main` of a program that uses the file, in place of the program. `hcode` finds this program, and prefers a test.

```hcode
sym("Store::load") | eval("Store().load(3)", "auto s = Store(); s.load(1) + 2")
```

- It sees all names of the file, also in a namespace without a name. It does not see private members of a class.
- A script can have one `eval`, with more values, and no `test`.
- It needs a CMake program with its own `main`. A test program with the `main` of a library, as from GoogleTest, does not work.

## Guard

If a script removes a test or a different symbol, and its text does not have the name, the answer starts with `guard:`. A test that has no `#[test]` now, or a new `#[ignore]`, is in the list too. The change stays. Use `undo` if you did not want it.

## Format

If a Rust file had the format of `rustfmt` before a script, it has it after the script too. New Rust files get it. So the indentation of your text is not important. A file with its own style stays as it is, and only your text changes there.
## Again

If `run` rejects a script, it keeps the text. Do not send all of it again. Send the correction:

```hcode
again("sym(\"lod\")", "sym(\"load\")")
```

- The old text must be one time in the script. More `again` lines correct more parts, one after the other.
- If a correction is wrong too, the kept script has the corrections that you made.
- `again` alone runs it with no change: after a dry run, after an error that showed you new code, or with a different check mode.
- A script that was written is not kept, so `again` cannot do a change two times. `look` keeps nothing, and a `look` between does no harm.
## Commands of the project

`def` adds a command. Give a name to steps that you use again and again. A command stays in the project, in `.hcode/commands.hc`, and works in each later script. A new `def` with the same name replaces it, and `undo` takes it back.

```hcode
// Sets the number of tries in all calls of retry
def set_retry(old, new) {
  find("retry($old)", "*.rs") | all | replace("retry($new)")
}
set_retry("1", "3")
```

- `$name` or `${name}` puts a value in a text. `$name` alone is the value itself, for example in `expect($n)`.
- The comment above a command is its text in `help`.
- If the last statement of a command ends with a selection, more steps can follow: `old_tests | outline`.
- A command that starts with `|` is a step:

```hcode
// Adds a line at the start of a function
def first_line(text) {
  | body | before("    $text")
}
sym("main") | first_line("setup();")
```

- A command can use other commands, but not itself. It cannot have the name of a source or a step.

`help` shows the commands. `help("set_retry")` shows one of them, and `help("span")` shows a step.

```hcode
help
help("span")
```
