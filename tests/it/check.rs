//! The compiler check, on small Cargo projects.

use std::fs;

use hcode::session::{Mode, RunParams, Session};

use crate::bed::{Bed, has, reason};

const LIB: &str = "pub fn one(a: u8) -> u8 {\n    a\n}\n\npub fn two() -> u8 {\n    one(2)\n}\n";
const TEST: &str = "#[test]\nfn t() {\n    assert_eq!(t::one(1), 1);\n}\n";

fn project() -> Bed {
    Bed::cargo(&[("src/lib.rs", LIB), ("tests/t.rs", TEST)])
}

#[test]
fn a_correct_change_stays() {
    let mut bed = project();
    let out = bed
        .run_as(r#"sym("one") | body | replace("a + 0")"#, Mode::Strict)
        .unwrap();
    assert_eq!(
        out.lines()
            .filter(|l| l.starts_with("check"))
            .collect::<Vec<_>>(),
        ["check: passed, the code and its tests compile"]
    );
    has(&bed.text("src/lib.rs"), &["a + 0"]);
}

#[test]
fn a_new_error_takes_the_script_back() {
    let mut bed = project();
    let script =
        "file(\"src/new.rs\") | create(\"\")\nsym(\"two\") | body | replace(\"1u8.no_such()\")";
    let e = bed.run_as(script, Mode::Strict).unwrap_err().to_string();
    assert!(e.starts_with("REJECTED"), "{e}");
    has(
        &e,
        &[
            "adds 1 compiler errors",
            "src/lib.rs:6:",
            "E0599",
            "no_such",
            "6|    1u8.no_such()",
        ],
    );
    assert_eq!(bed.text("src/lib.rs"), LIB);
    assert!(!bed.path("src/new.rs").exists());
    has(&reason(bed.session.undo(1)), &["nothing to undo"]);
}

#[test]
fn an_error_in_a_test_counts() {
    let mut bed = project();
    let script = "sym(\"one\") | sub(\"a: u8\", \"a: u8, _b: u8\")\nfind(\"one(2)\") | replace(\"one(2, 0)\")";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(&e, &["tests/t.rs:3", "E0061"]);
    assert_eq!(bed.text("src/lib.rs"), LIB);
}

#[test]
fn old_errors_do_not_count() {
    let broken = format!("{LIB}fn bad() {{\n    let _: u8 = \"\";\n    let _: u8 = 'c';\n}}\n");
    let mut bed = Bed::cargo(&[("src/lib.rs", &broken)]);
    let good = "file(\"src/lib.rs\") | before(\"// First line.\")\nsym(\"two\") | body | replace(\"one(3)\")";
    let out = bed.run_as(good, Mode::Strict).unwrap();
    has(&out, &["check: no new errors, 2 old errors stay"]);
    has(&bed.text("src/lib.rs"), &["// First line.", "one(3)"]);
    let e = reason(bed.run_as(r#"sym("two") | body | replace("one(4, 4)")"#, Mode::Strict));
    has(&e, &["adds 1 compiler errors", "E0061"]);
}

#[test]
fn a_repair_can_make_other_errors_visible() {
    let mut bed = Bed::cargo(&[
        ("src/lib.rs", "pub fn one() -> u8 {\n    \"\"\n}\n"),
        ("tests/t.rs", "#[test]\nfn t() {\n    t::gone();\n}\n"),
    ]);
    let out = bed
        .run_as(r#"sym("one") | body | replace("1")"#, Mode::Strict)
        .unwrap();
    has(
        &out,
        &["1 other errors are visible now", "tests/t.rs:3", "E0425"],
    );
    has(&bed.text("src/lib.rs"), &["    1\n"]);
}

#[test]
fn report_keeps_the_change_and_lists_the_errors() {
    let callers: String = (0..6)
        .map(|i| format!("pub fn c{i}() {{\n    one(1);\n}}\n"))
        .collect();
    let mut bed = Bed::cargo(&[("src/lib.rs", &format!("pub fn one(_a: u8) {{}}\n{callers}"))]);
    let out = bed
        .run_as(
            r#"find("_a: u8") | replace("_a: u8, _b: u8")"#,
            Mode::Report,
        )
        .unwrap();
    has(
        &out,
        &[
            "check: 6 compiler errors",
            "src/lib.rs:3:",
            "src/lib.rs:18:",
        ],
    );
    has(&bed.text("src/lib.rs"), &["_b: u8"]);
    has(
        &bed.run_as(r#"find("_b: u8") | replace("_c: u8")"#, Mode::Off)
            .unwrap(),
        &["check: off"],
    );
}

#[test]
fn no_rust_no_check() {
    let mut bed = project();
    bed.write("a.py", "x = 1\n");
    has(
        &bed.run_as(r#"find("x = 1") | replace("x = 2")"#, Mode::Strict)
            .unwrap(),
        &["check: none"],
    );
}

#[test]
fn a_damaged_manifest_is_taken_back() {
    let mut bed = project();
    let old = bed.text("Cargo.toml");
    let e = reason(bed.run_as(r#"find("[package]") | replace("[pack")"#, Mode::Strict));
    has(&e, &["cargo check cannot run", "`report` or `off`"]);
    assert_eq!(bed.text("Cargo.toml"), old);
}

/// A build script that writes a file outside the project.
fn build_script(bed: &Bed, wait: &str) -> std::path::PathBuf {
    let proof = bed.path("proof.txt");
    let code =
        format!("fn main() {{\n    std::fs::write({proof:?}, \"ran\").unwrap();\n    {wait}\n}}\n");
    bed.write("build.rs", &code);
    proof
}

#[test]
fn the_time_limit_takes_the_script_back() {
    let mut bed = project();
    build_script(
        &bed,
        "std::thread::sleep(std::time::Duration::from_secs(600));",
    );
    let p = RunParams {
        script: r#"sym("two") | body | replace("one(3)")"#.into(),
        timeout: Some(5),
        ..RunParams::default()
    };
    let start = std::time::Instant::now();
    has(
        &reason(bed.session.run(&p)),
        &["more than 5 s", "`report` or `off`"],
    );
    // It did not wait for the build script. A slow disk can need much more than the limit.
    assert!(start.elapsed().as_secs() < 500);
    assert_eq!(bed.text("src/lib.rs"), LIB);
}

#[test]
fn no_exec_runs_no_code_of_the_project() {
    let mut bed = project();
    let proof = build_script(&bed, "");
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), true).unwrap();
    let out = bed
        .run_as(r#"sym("two") | body | replace("one(3)")"#, Mode::Strict)
        .unwrap();
    has(&out, &["check: none, because hcode runs with --no-exec"]);
    has(
        &bed.rejected(r#"sym("two") | rename("three")"#),
        &["--no-exec"],
    );
    has(
        &bed.look(r#"sym("two") | refs"#).unwrap_err(),
        &["--no-exec"],
    );
    assert!(!proof.exists());
    // The same project does run it without the option.
    bed.session = Session::new(&root, std::slice::from_ref(&root), false).unwrap();
    bed.run_as(r#"sym("two") | body | replace("one(4)")"#, Mode::Strict)
        .unwrap();
    assert_eq!(fs::read_to_string(proof).unwrap(), "ran");
}
