//! What a script removes without saying so.

use crate::bed::{Bed, has};

const CODE: &str = "\
fn a() {}

#[test]
fn checks_a() {
    a();
}

#[test]
fn checks_more() {
    a();
}

fn last() {}
";

fn code() -> Bed {
    Bed::new(&[("a.rs", CODE), ("b.rs", "fn b() {}\n")])
}

#[test]
fn a_lost_test_is_the_first_line() {
    let mut bed = code();
    // The agent wants to change one test, and the span is too long.
    let out = bed.good("file(\"a.rs\") | span(\"fn a()\", \"fn last\") | replace(\"fn a() {}\\n\\n#[test]\\nfn checks_a() {}\\n\\nfn last() {}\")");
    let first = "guard: tests that are gone, and the script does not name them: checks_more\nguard: if you did not want this, use `undo`\na.rs: ";
    assert!(out.starts_with(first), "{out}");
    bed.session.undo(1).unwrap();
    assert_eq!(bed.text("a.rs"), CODE);
}

#[test]
fn a_test_that_does_not_run_now() {
    let mut bed = code();
    has(
        &bed.good("find(\"#[test]\\nfn\") | all | replace(\"#[test]\\n#[ignore]\\nfn\")"),
        &["tests that do not run now", "checks_a, checks_more"],
    );
    let mut bed = code();
    has(
        &bed.good("find(\"#[test]\\n\") | all | delete"),
        &["tests that do not run now"],
    );
}

#[test]
fn wanted_changes_have_no_warning() {
    for script in [
        "sym(\"checks_a\") | delete",
        "sym(\"a\") | sub(\"a\", \"z\")",
        // Moved to a different file.
        "file(\"a.rs\") | span(\"fn last\", \"}\") | delete\nfile(\"b.rs\") | after(\"fn last() {}\")",
        "file(\"b.rs\") | after(\"fn c() {}\")",
    ] {
        let mut bed = code();
        bed.write("a.rs", &CODE.replace("fn last() {}", "fn last() {\n}"));
        let out = bed.good(script);
        assert!(!out.contains("guard"), "{script}: {out}");
    }
}

#[test]
fn other_languages_and_files() {
    let mut bed = Bed::new(&[("a.py", "def f():\n    pass\n\ndef g():\n    pass\n")]);
    has(
        &bed.good("file(\"a.py\") | replace(\"def f():\\n    pass\\n\")"),
        &["other symbols that are gone", ": g\n"],
    );
    let mut bed = code();
    has(
        &bed.good("file(\"a.rs\") | delete"),
        &[
            "tests that are gone",
            "checks_a, checks_more",
            "other symbols",
        ],
    );
}
