Run a script. All its changes stay, or none.
A statement is a source and steps with `|`, on one or more lines. The next statement sees its result. Text is "..." with \n \t \\ \", or raw r#"..."#.
Sources: sym("Type::method") or sym("src/a.rs::name"), file("path"), find("text", "src/**/*.rs"), match("regex", "*.rs"). The glob is optional.
Select: body, find("text"), match("regex"), line (full lines), up (symbol around it), span("text in first line", "text in last line"), refs (uses of a Rust symbol).
Change, the last step: replace("new"), sub("old word", "new"), before("lines"), after("lines"), delete, file("new path") | create("text"), rename("new_name") (Rust: all uses and module files).
More than one place needs `all` or `expect(n)` before the change.
Show, the last step: context (Rust code around: the symbol, types and functions it uses, its uses, tests), show, outline, count, file("a.rs") | lines(5, 20), peek("x", "y.len()") (values before this line while the tests run; find("f(x)") | peek: its result), sym("f") | eval("f(3)") (runs code in the module of f, no test needed).
Alone: map (your symbols, their links, what is open), test (after changes: runs the tests that reach them; a new failure takes the script back) or test("all"). C++: name each one, test("name").
After an error or a dry run: again("old part", "new part") corrects the kept script and runs it, again alone repeats it.
Commands: help lists them, help("word") explains a word. To keep steps that you repeat: def name(a) { find("x($a)") | all | delete }.
Example:
sym("Store::load") | rename("read")
sym("src/main.rs::main") | body | find("retry(1)") | replace("retry(3)")
sym("Store::read") | after(r#"
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }"#)
test
