//! Change steps.

use crate::bed::{Bed, has};

const CODE: &str = "\
impl A {
    // The line.
    fn f(&self) {
        let line = newline(line);
        old();
    }
}

fn empty() {}

fn long() {
    one();
    two();
}
";

fn code() -> Bed {
    Bed::new(&[("a.rs", CODE)])
}

/// The new text of `a.rs` after the script, from a fresh project.
fn after(script: &str) -> String {
    let mut bed = code();
    bed.good(script);
    bed.text("a.rs")
}

#[test]
fn each_change_step() {
    for (script, old, new) in [
        (
            r#"sym("f") | body | replace("x();\n\nif y {\n    z();\n}")"#,
            "        let line = newline(line);\n        old();\n",
            "        x();\n\n        if y {\n            z();\n        }\n",
        ),
        (
            r#"sym("f") | sub("line", "row")"#,
            "let line = newline(line)",
            "let row = newline(row)",
        ),
        (
            r#"sym("f") | body | sub("line", "row")"#,
            "let line = newline(line)",
            "let row = newline(row)",
        ),
        (
            r#"find("newline(line)") | sub("line", "row")"#,
            "newline(line)",
            "newline(row)",
        ),
        (
            r#"sym("empty") | replace("fn full() {\n    1;\n}")"#,
            "fn empty() {}",
            "fn full() {\n    1;\n}",
        ),
        (
            r#"sym("empty") | body | replace("1;")"#,
            "fn empty() {}",
            "fn empty() {\n    1;\n}",
        ),
        (
            r#"sym("empty") | body | after("    1;")"#,
            "fn empty() {}",
            "fn empty() {\n    1;\n}",
        ),
        (
            r#"sym("long") | body | before("    zero();")"#,
            "    one();\n",
            "    zero();\n    one();\n",
        ),
        (
            r#"sym("long") | body | after("    three();")"#,
            "    two();\n",
            "    two();\n    three();\n",
        ),
        (
            r#"sym("long") | body | delete"#,
            "fn long() {\n    one();\n    two();\n}",
            "fn long() {}",
        ),
        (
            r#"sym("empty") | before("// New.")"#,
            "fn empty",
            "// New.\nfn empty",
        ),
        (
            r#"sym("empty") | after("fn next() {}")"#,
            "fn empty() {}\n",
            "fn empty() {}\nfn next() {}\n",
        ),
        (
            r#"find("one();") | after("    more();")"#,
            "one();\n",
            "one();\n    more();\n",
        ),
        (r#"find("one();") | replace("")"#, "one();", ""),
        (r#"find("one();") | line | delete"#, "    one();\n", ""),
        (r#"sym("empty") | delete"#, "fn empty() {}\n", ""),
        (
            r#"file("a.rs") | span("one", "two") | replace("    all();")"#,
            "    one();\n    two();\n",
            "    all();\n",
        ),
        (
            r#"file("a.rs") | before("use x;")"#,
            "impl A",
            "use x;\nimpl A",
        ),
        (
            r#"file("a.rs") | after("fn last() {}")"#,
            "    two();\n}\n",
            "    two();\n}\nfn last() {}\n",
        ),
        (
            r##"sym("empty") | body | replace(r#"println!("a\n");"#)"##,
            "{}",
            "{\n    println!(\"a\\n\");\n}",
        ),
    ] {
        let place = CODE.find(old).unwrap_or_else(|| panic!("{script}"));
        let want = format!("{}{new}{}", &CODE[..place], &CODE[place + old.len()..]);
        // The comment above a symbol is a part of it.
        let want = match script.starts_with(r#"sym("f") | sub("#) {
            true => want.replace("The line.", "The row."),
            false => want,
        };
        assert_eq!(after(script), want, "{script}");
    }
}

#[test]
fn many_places_need_permission() {
    let mut bed = Bed::new(&[("a.txt", "foo foo\nfoo\n"), ("b.txt", "foo\n")]);
    let e = bed.rejected(r#"find("foo") | replace("bar")"#);
    has(
        &e,
        &[
            "4 places",
            "a.txt:1, a.txt:1, a.txt:2, b.txt:1",
            "expect(4)",
        ],
    );
    has(
        &bed.rejected(r#"find("foo") | expect(3) | replace("bar")"#),
        &["expected 3 places, found 4"],
    );
    // `find` can find more places than `all` allowed.
    has(
        &bed.rejected(r#"file("a.txt") | all | find("foo") | delete"#),
        &["3 places"],
    );
    assert_eq!(bed.text("b.txt"), "foo\n");
    bed.good(r#"find("foo") | all | replace("bar")"#);
    assert_eq!(
        (bed.text("a.txt"), bed.text("b.txt")),
        ("bar bar\nbar\n".into(), "bar\n".into())
    );
    bed.good(r#"find("bar") | expect(4) | replace("x")"#);
    assert_eq!(bed.text("a.txt"), "x x\nx\n");
}

#[test]
fn a_statement_sees_the_changes_before_it() {
    let mut bed = code();
    let out = bed.good("sym(\"empty\") | replace(\"fn full() {}\")\nsym(\"full\") | body | replace(\"1;\")\nsym(\"full\")");
    has(
        &out,
        &["a.rs: 9-11 full", "# full\n9|fn full() {\n10|    1;\n11|}"],
    );
}

#[test]
fn new_and_removed_files() {
    let mut bed = code();
    has(
        &bed.rejected(r#"file("a.rs") | create("")"#),
        &["already exists"],
    );
    let out = bed.good("file(\"src/b.rs\") | create(\"fn b() {}\\n\")\nsym(\"b\") | body | replace(\"1;\")\nfind(\"1;\") | count");
    has(&out, &["src/b.rs: created, 3 lines", "1 places in 1 files"]);
    assert_eq!(bed.text("src/b.rs"), "fn b() {\n    1;\n}\n");
    has(&bed.good(r#"file("a.rs") | delete"#), &["a.rs: removed"]);
    assert!(!bed.path("a.rs").exists());
    // Remove and create in one script is a change of the text.
    bed.good("file(\"src/b.rs\") | delete\nfile(\"src/b.rs\") | create(\"fn c() {}\\n\")");
    assert_eq!(bed.text("src/b.rs"), "fn c() {}\n");
}

#[test]
fn errors_say_what_to_do() {
    let mut bed = code();
    for (script, parts) in [
        (
            r#"sym("f") | remove"#,
            &["line 1:12", "unknown step `remove`", "delete"][..],
        ),
        (
            r#"file("a.rs") | lines(3, 5) | delete"#,
            &["span(", "find("],
        ),
        (r#"find("zzz") | delete"#, &["`find` selects nothing"]),
        (
            r#"sym("f") | find("zzz") | delete"#,
            &["`find` selects nothing"],
        ),
        (
            r#"sym("f") | sub("zzz", "y")"#,
            &["`zzz` does not occur", "whole word"],
        ),
        (
            r#"sym("f") | replace("")"#,
            &["`text` is empty: use `delete`"],
        ),
        (r#"file("b.rs") | delete"#, &["no such file"]),
        (r#"find("foo") | up | delete"#, &["selects nothing"]),
    ] {
        has(&bed.rejected(script), parts);
    }
    assert_eq!(bed.text("a.rs"), CODE);
}

#[test]
fn other_languages() {
    let mut bed = Bed::new(&[
        ("a.py", "def f():\n    return 1\n"),
        ("a.ts", "export function g() {\n  return 1;\n}\n"),
    ]);
    bed.good("sym(\"f\") | body | replace(\"x = 2\\nreturn x\")\nsym(\"g\") | body | replace(\"return 2;\")");
    assert_eq!(bed.text("a.py"), "def f():\n    x = 2\n    return x\n");
    assert_eq!(bed.text("a.ts"), "export function g() {\n  return 2;\n}\n");
    bed.good(r#"sym("f") | body | before("    y = 1")"#);
    assert_eq!(
        bed.text("a.py"),
        "def f():\n    y = 1\n    x = 2\n    return x\n"
    );
}
