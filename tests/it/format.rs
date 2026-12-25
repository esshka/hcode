//! Formatted files stay formatted, and others stay as they are.

use hcode::session::Session;

use crate::bed::{Bed, has};

const GOOD: &str = "fn a() {\n    one();\n}\n";
const OWN: &str = "fn b() { two( ) }\n\nfn c() {\n    1;\n}\n";

fn project() -> Bed {
    Bed::cargo(&[("src/lib.rs", GOOD), ("src/own.rs", OWN)])
}

#[test]
fn only_formatted_files_are_formatted() {
    let mut bed = project();
    let script = "\
sym(\"a\") | body | replace(\"if x{one( )}\")
sym(\"c\") | body | replace(\"if x{one( )}\")
file(\"src/new.rs\") | create(\"fn n(){}\")";
    let out = bed.good(script);
    has(&out, &["format: src/lib.rs, src/new.rs\n"]);
    assert_eq!(
        bed.text("src/lib.rs"),
        "fn a() {\n    if x {\n        one()\n    }\n}\n"
    );
    assert_eq!(
        bed.text("src/own.rs"),
        "fn b() { two( ) }\n\nfn c() {\n    if x{one( )}\n}\n"
    );
    assert_eq!(bed.text("src/new.rs"), "fn n() {}\n");
    // The answer shows the text of the file, and not the text of the script.
    bed.session.undo(1).unwrap();
    let out = bed.good(&format!("{script}\nsym(\"a\")\nfile(\"src/new.rs\")"));
    has(
        &out,
        &["# a\n1|fn a() {\n2|    if x {\n", "src/new.rs\n1|fn n() {}"],
    );
    bed.session.undo(1).unwrap();
    assert_eq!(bed.text("src/lib.rs"), GOOD);
}

#[test]
fn the_settings_of_the_project_count() {
    let mut bed = project();
    bed.write("rustfmt.toml", "tab_spaces = 2\n");
    bed.write("src/lib.rs", "fn a() {\n  one();\n}\n");
    bed.good("sym(\"a\") | body | replace(\"two( );\")");
    assert_eq!(bed.text("src/lib.rs"), "fn a() {\n  two();\n}\n");
}

#[test]
fn no_format_with_an_error_or_without_exec() {
    let mut bed = project();
    has(
        &bed.rejected("sym(\"a\") | body | replace(\"if x{\")"),
        &["new syntax error"],
    );
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), true).unwrap();
    bed.good("sym(\"a\") | body | replace(\"two( );\")");
    has(&bed.text("src/lib.rs"), &["two( );"]);
}

#[test]
fn a_moved_file_keeps_its_style() {
    let mut bed = project();
    bed.write("src/lib.rs", "mod own;\n");
    has(
        &bed.good("sym(\"src/lib.rs::own\") | rename(\"mine\")"),
        &["src/mine.rs: moved"],
    );
    assert_eq!(bed.text("src/mine.rs"), OWN);
}
