//! The step `test`, on small Cargo projects.

use hcode::session::{Mode, RunParams, Session};

use crate::bed::{Bed, has, reason};

const LIB: &str = "\
pub fn one() -> u8 {
    1
}

pub fn two() -> u8 {
    2
}

pub fn alone() {}
";
const TESTS: &str = "\
#[test]
fn test_one() {
    assert_eq!(t::one(), 1, \"one is wrong\");
}

#[test]
fn test_two() {
    assert_eq!(t::two(), 2);
}
";

fn project() -> Bed {
    Bed::cargo(&[
        ("src/lib.rs", LIB),
        ("tests/it/main.rs", "mod deep;\n"),
        ("tests/it/deep.rs", TESTS),
    ])
}

#[test]
fn only_the_tests_that_reach_the_change() {
    let mut bed = project();
    let out = bed
        .run_as(
            "sym(\"one\") | body | replace(\"0 + 1\")\ntest",
            Mode::Strict,
        )
        .unwrap();
    has(
        &out,
        &[
            "check: passed",
            "test: 1 passed of the tests that reach this code",
        ],
    );
    // `alone` has no test, and the answer does not hide it.
    let out = bed
        .run_as(
            "sym(\"alone\") | body | replace(\"one();\")\ntest",
            Mode::Strict,
        )
        .unwrap();
    has(
        &out,
        &["test: NOTHING RAN, because no test reaches this code"],
    );
    has(&bed.good("test(\"all\")"), &["test: 2 passed of all tests"]);
    has(&bed.good("sym(\"two\") | test"), &["test: 1 passed"]);
}

#[test]
fn a_broken_test_takes_the_script_back() {
    let mut bed = project();
    let script = "sym(\"one\") | body | replace(\"7\")\ntest";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(
        &e,
        &[
            "breaks 1 tests",
            "FAILED deep::test_one",
            "one is wrong",
            "left: 7",
        ],
    );
    assert_eq!(bed.text("src/lib.rs"), LIB);
    // Without `test`, the compiler does not see it. In the mode `report`, it stays.
    let out = bed.run_as(script, Mode::Report).unwrap();
    has(&out, &["test: 1 FAILED", "one is wrong"]);
    has(&bed.text("src/lib.rs"), &["    7\n"]);

    // This test failed before the next script, so it does not count.
    let out = bed
        .run_as("sym(\"one\") | body | replace(\"8\")\ntest", Mode::Strict)
        .unwrap();
    has(
        &out,
        &["1 tests failed before this script too: deep::test_one"],
    );
    has(&bed.text("src/lib.rs"), &["    8\n"]);
    let e = reason(bed.run_as(
        "sym(\"two\") | body | replace(\"9\")\ntest(\"all\")",
        Mode::Strict,
    ));
    has(&e, &["breaks 1 tests", "deep::test_two"]);
}

#[test]
fn a_new_test_in_the_same_script_runs() {
    let mut bed = project();
    let script = "file(\"src/lib.rs\") | after(r#\"\n#[cfg(test)]\nmod tests {\n    #[test]\n    fn new() {\n        super::alone();\n    }\n}\"#)\ntest";
    has(
        &bed.run_as(script, Mode::Strict).unwrap(),
        &["test: 1 passed"],
    );
}

/// `a` compiles only with a feature that `b` turns on, and has a test. The tests of `b` are broken.
fn two_packages() -> Bed {
    let manifest = |name: &str, more: &str| {
        format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n{more}")
    };
    let a = "#[cfg(not(feature = \"on\"))]\ncompile_error!(\"needs `on`\");\n\npub fn one() -> u8 {\n    1\n}\n\n#[test]\nfn test_one() {\n    assert_eq!(one(), 1);\n}\n";
    let bed = Bed::new(&[
        (
            "Cargo.toml",
            "[workspace]\nresolver = \"3\"\nmembers = [\"a\", \"b\"]\n",
        ),
        ("a/src/lib.rs", a),
        (
            "b/src/lib.rs",
            "pub fn two() -> u8 {\n    a::one() + 1\n}\n",
        ),
        (
            "b/tests/first.rs",
            "#[test]\nfn test_two() {\n    assert_eq!(b::two(), 2);\n}\n",
        ),
        (
            "b/tests/second.rs",
            "#[test]\nfn test_three() {\n    assert_eq!(b::two(), 2);\n}\n",
        ),
    ]);
    bed.write("a/Cargo.toml", &manifest("a", "[features]\non = []\n"));
    let on = "[dependencies]\na = { path = \"../a\", features = [\"on\"] }\n";
    bed.write("b/Cargo.toml", &manifest("b", on));
    bed.write(".gitignore", "/target\n");
    bed
}

#[test]
fn a_package_that_needs_the_others_is_tested_with_them() {
    let mut bed = two_packages();
    let out = bed.good("sym(\"test_one\") | test");
    has(&out, &["test: 1 passed"]);
}

#[test]
fn the_first_broken_program_takes_the_script_back() {
    let mut bed = two_packages();
    let script = "sym(\"two\") | body | replace(\"a::one() + 2\")\ntest";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(
        &e,
        &["breaks 1 tests", "FAILED test_two", "There can be more"],
    );
    // An old failure in the first program does not hide the second one.
    bed.write(
        "b/tests/first.rs",
        "#[test]\nfn test_two() {\n    assert_eq!(b::two(), 9);\n}\n",
    );
    let e = reason(bed.run_as(script, Mode::Strict));
    has(&e, &["breaks 1 tests", "FAILED test_three"]);
    assert!(
        !e.contains("test_two") && !e.contains("There can be more"),
        "{e}"
    );
    let good = "sym(\"two\") | body | replace(\"1 + a::one()\")\ntest";
    let out = bed.run_as(good, Mode::Strict).unwrap();
    has(
        &out,
        &[
            "1 tests failed before this script too: test_two",
            "test: 1 passed",
        ],
    );
}

#[test]
fn tests_that_start_the_program_count() {
    let main = "\
struct Shown;

impl std::fmt::Display for Shown {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, \"{}\", t::one())
    }
}

fn main() {
    println!(\"{}\", Shown);
}
";
    let start = "\
pub const PROGRAM: &str = env!(\"CARGO_BIN_EXE_t\");

#[test]
fn starts_it() {
    let out = std::process::Command::new(PROGRAM).output().unwrap();
    assert_eq!(out.stdout, b\"1\\n\");
}

#[test]
fn other() {}
";
    let mut bed = Bed::cargo(&[
        ("src/lib.rs", LIB),
        ("src/main.rs", main),
        ("tests/start.rs", start),
    ]);
    // Only the trait calls `fmt`, and only `main` uses `Shown`.
    let out = bed.good("sym(\"one\") | test");
    has(&out, &["test: 1 passed of the tests that reach this code"]);
    let e = reason(bed.run_as("sym(\"one\") | body | replace(\"7\")\ntest", Mode::Strict));
    has(&e, &["breaks 1 tests", "FAILED starts_it"]);
    assert_eq!(bed.text("src/lib.rs"), LIB);
}

#[test]
fn test_runs_code_so_look_and_no_exec_reject_it() {
    let mut bed = project();
    has(
        &bed.look("test").unwrap_err(),
        &["`test` runs code", "use `run`"],
    );
    has(
        &bed.look("sym(\"one\") | test").unwrap_err(),
        &["use `run`"],
    );
    let p = RunParams {
        script: "sym(\"one\") | body | replace(\"7\")\ntest".into(),
        dry_run: true,
        ..RunParams::default()
    };
    has(
        &bed.session.run(&p).unwrap(),
        &["test: would run deep::test_one"],
    );
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), true).unwrap();
    has(&bed.rejected("test(\"all\")"), &["--no-exec"]);
    assert_eq!(bed.text("src/lib.rs"), LIB);
}
