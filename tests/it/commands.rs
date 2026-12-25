//! Commands of the project.

use crate::bed::{Bed, has, reason};

const FILE: &str = ".hcode/commands.hc";

#[test]
fn a_command_stays_in_the_project() {
    let mut bed = Bed::new(&[("a.txt", "retry(1)\nretry(1)\n")]);
    let script = "// Sets the tries\n// in all calls\ndef tries(old, new) {\n  find(\"retry($old)\", \"*.txt\") | all | replace(\"retry($new)\")\n}\ntries(1, 2)";
    has(
        &bed.good(script),
        &[".hcode/commands.hc: created", "a.txt: 1-2"],
    );
    assert_eq!(bed.text("a.txt"), "retry(2)\nretry(2)\n");
    assert!(
        bed.text(FILE)
            .starts_with("// Sets the tries\n// in all calls\ndef tries(")
    );

    // A new session, for example on a different day.
    let root = bed.dir.path().to_path_buf();
    bed.session = hcode::session::Session::new(&root, std::slice::from_ref(&root), false).unwrap();
    has(
        &bed.see("help"),
        &[
            "tries(old, new): Sets the tries in all calls",
            "help(\"language\")",
        ],
    );
    has(
        &bed.see(r#"help("tries")"#),
        &["def tries(old, new) {", "replace(\"retry($new)\")"],
    );
    bed.good("tries(2, 3)");
    // A command does not change its own text.
    bed.good("def x() { find(\"retry\") | all | sub(\"retry\", \"again\") }\nx");
    has(&bed.text(FILE), &["retry($old)", "find(\"retry\")"]);
    bed.session.undo(1).unwrap();
    assert_eq!(bed.text("a.txt"), "retry(3)\nretry(3)\n");
}

#[test]
fn a_new_meaning_replaces_the_old_one_and_undo_brings_it_back() {
    let mut bed = Bed::new(&[("a.txt", "x y\n")]);
    bed.good("// One\ndef one() { find(\"x\") }\n\n// Two\ndef two() { find(\"y\") }");
    let old = bed.text(FILE);
    bed.good("// Other\ndef one() { find(\"y\") | line }");
    assert_eq!(
        bed.text(FILE),
        old.replace(
            "// One\ndef one() { find(\"x\") }",
            "// Other\ndef one() { find(\"y\") | line }"
        )
    );
    bed.session.undo(1).unwrap();
    assert_eq!(bed.text(FILE), old);
    assert_eq!(bed.see("one | count"), "1 places in 1 files");
}

#[test]
fn a_step_command_and_a_selection_command() {
    let mut bed = Bed::new(&[("a.rs", "fn a() {\n    1;\n}\nfn b() {\n    1;\n}\n")]);
    bed.good("def first(text) {\n  | body | before(\"    $text\")\n}\ndef both() { match(\"^fn \\w+\") | up }\nboth | all | first(\"0;\")");
    assert_eq!(
        bed.text("a.rs"),
        "fn a() {\n    0;\n    1;\n}\nfn b() {\n    0;\n    1;\n}\n"
    );
    has(&bed.see("both | outline"), &["fn a()", "fn b()"]);
}

#[test]
fn errors_name_the_command_and_write_nothing() {
    let mut bed = Bed::new(&[("a.txt", "x\n")]);
    has(
        &bed.look("def a() { find(\"x\") }").unwrap_err(),
        &["`def` changes code", "use `run`"],
    );
    has(
        &bed.rejected("def a() { find(\"x\") | nothing }"),
        &["unknown step `nothing`"],
    );
    assert!(!bed.path(FILE).exists());
    has(
        &bed.rejected("def gone() { find(\"zzz\") | delete }\ngone"),
        &["statement 2, line 2:1, in `gone`", "selects nothing"],
    );
    assert!(!bed.path(FILE).exists());
    has(&bed.look("nothing").unwrap_err(), &["`nothing` is not one"]);
    has(
        &bed.look("help(\"zzz\")").unwrap_err(),
        &["no command or step `zzz`"],
    );
    has(&bed.see("help"), &["no commands"]);
    has(&bed.see("help(\"span\")"), &["`span(first, last)`"]);
}

#[test]
fn a_damaged_file_does_not_stop_other_scripts() {
    let mut bed = Bed::new(&[("a.txt", "x\n"), (FILE, "def a() { find(")]);
    assert_eq!(bed.see("find(\"x\") | count"), "1 places in 1 files");
    has(
        &bed.look("a").unwrap_err(),
        &["`a` is not known", ".hcode/commands.hc has an error"],
    );
    has(&bed.see("help"), &[".hcode/commands.hc has an error"]);
    has(
        &reason(bed.run("def b() { find(\"x\") }")),
        &["has an error"],
    );
    bed.good(r#"file(".hcode/commands.hc") | replace("def a() { find(\"x\") }\n")"#);
    assert_eq!(bed.see("a | count"), "1 places in 1 files");
}
