//! Values of the code while its tests run.

use hcode::session::Session;

use crate::bed::{Bed, has};

const LIB: &str = "\
pub struct Item {
    pub size: u8,
}

fn helper(i: &Item) -> u8 {
    i.size
}

pub fn total(items: &[Item]) -> u32 {
    let mut sum = 0;
    for i in items {
        sum += u32::from(helper(i));
    }
    sum
}

pub fn alone() -> u8 {
    1
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds() {
        assert_eq!(total(&[Item { size: 2 }, Item { size: 3 }]), 5);
    }

    #[test]
    fn is_wrong() {
        assert_eq!(total(&[Item { size: 7 }]), 8, \"seven\");
    }
}
";

fn project() -> Bed {
    Bed::cargo(&[("src/lib.rs", LIB)])
}

#[test]
fn values_while_the_tests_run() {
    let mut bed = project();
    let out = bed.good("find(\"helper(i)\") | peek");
    has(
        &out,
        &["tests::adds: passed\n  src/lib.rs:12 helper(i) = 2\n  src/lib.rs:12 helper(i) = 3"],
    );
    has(
        &out,
        &[
            "tests::is_wrong: FAILED\n",
            "seven",
            "src/lib.rs:12 helper(i) = 7",
        ],
    );
    assert_eq!(bed.text("src/lib.rs"), LIB);

    let script = "sym(\"adds\") | test\nfind(\"sum += \") | peek(\"sum\", \"i.size\")\nsym(\"total\") | peek(\"items.len()\")";
    let out = bed.good(script);
    has(
        &out,
        &[
            "src/lib.rs:9 items.len() = 2\n  src/lib.rs:12 sum = 0\n  src/lib.rs:12 i.size = 2\n  src/lib.rs:12 sum = 2",
        ],
    );
    assert!(!out.contains("is_wrong"), "{out}");
    assert_eq!(bed.text("src/lib.rs"), LIB);
    has(
        &bed.session.undo(1).unwrap_err().to_string(),
        &["nothing to undo"],
    );
}

#[test]
fn wrong_values_leave_the_code_as_it_is() {
    let mut bed = project();
    for (script, parts) in [
        (
            "find(\"sum += \") | peek(\"i\")",
            &["does not compile with `peek`", "Debug"][..],
        ),
        (
            "find(\"for i in\") | peek(\"i.size\")",
            &["a value does not exist there", "|    for i in items {"],
        ),
        ("find(\"sum += \") | peek(\"(\")", &["does not fit there"]),
        (
            "sym(\"alone\") | peek(\"1\")",
            &["needs a test that reaches this code"],
        ),
        ("sym(\"total\") | peek", &["needs a value here"]),
        (
            "find(\"sum\") | all | delete\nsym(\"total\") | peek(\"1\")",
            &["a script without changes"],
        ),
        ("sym(\"total\") | peek(1)", &["with text"]),
        ("find(\"zzz\") | peek", &["found 0"]),
    ] {
        has(&bed.rejected(script), parts);
        assert_eq!(bed.text("src/lib.rs"), LIB, "{script}");
    }
    has(
        &bed.look("sym(\"total\") | peek(\"1\")").unwrap_err(),
        &["use `run`"],
    );
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), true).unwrap();
    assert!(bed.run("sym(\"total\") | peek(\"1\")").is_err());
}

#[test]
fn a_program_that_a_test_starts() {
    let start = "#[test]\nfn starts_it() {\n    let out = std::process::Command::new(env!(\"CARGO_BIN_EXE_t\")).output().unwrap();\n    assert_eq!(out.stdout, b\"5\\n\");\n}\n";
    let mut bed = Bed::cargo(&[
        (
            "src/main.rs",
            "fn main() {\n    let x = 2 + 3;\n    println!(\"{x}\");\n}\n",
        ),
        ("tests/start.rs", start),
    ]);
    let out = bed.good("find(\"println!\") | peek(\"x\")");
    has(&out, &["starts_it: passed\n  src/main.rs:3 x = 5"]);
}

#[test]
fn a_value_in_a_closure() {
    let code = "pub fn sizes(all: &[u8]) -> Vec<u8> {\n    all.iter().map(|n| u8::max(*n, 3)).collect()\n}\n\n#[test]\nfn sizes_are_large() {\n    assert_eq!(sizes(&[1, 5]), [3, 5]);\n}\n";
    let mut bed = Bed::cargo(&[("src/lib.rs", code)]);
    let out = bed.good("find(\"u8::max(*n, 3)\") | peek(\"n\")");
    has(&out, &["src/lib.rs:2 n = 1\n  src/lib.rs:2 n = 5"]);
    has(
        &bed.good("find(\"u8::max(*n, 3)\") | peek"),
        &["u8::max(*n, 3) = 3\n", "= 5"],
    );
    assert_eq!(bed.text("src/lib.rs"), code);
}

#[test]
fn eval_runs_code_without_a_test() {
    let code = "\
mod inner {
    use std::fmt::Debug as test;

    pub struct Secret;

    fn twice(n: u8) -> u8 {
        let all = n * 2;
        all
    }

    impl Secret {
        fn size(&self) -> u8 {
            twice(4)
        }
    }

    pub fn shows(x: impl test) {}
}

fn name() -> String {
    \"é\".into()
} // the end";
    let mut bed = Bed::cargo(&[("src/lib.rs", code), ("a.py", "x = 1\n")]);
    // A private function, a method, statements, and a comment.
    let out = bed.good(
        "sym(\"twice\") | eval(\"twice(3)\", \"let a = twice(1); a + 1 // why\")\nsym(\"Secret::size\") | eval(\"Secret.size()\")",
    );
    assert_eq!(
        out.trim(),
        "eval: passed\n  twice(3) = 6\n  let a = twice(1); a + 1 // why = 3\neval: passed\n  Secret.size() = 8"
    );
    // At the end of a file, a value that borrows, and the modules below.
    let script = "file(\"src/lib.rs\") | eval(\"name().as_str()\", \"inner::shows(1)\")";
    has(
        &bed.good(script),
        &["name().as_str() = \"é\"\n", "inner::shows(1) = ()"],
    );
    // `eval` is a test for `peek`.
    let script = "sym(\"twice\") | eval(\"twice(5)\")\nfind(\"n * 2\") | peek(\"n\")";
    has(&bed.good(script), &["src/lib.rs:7 n = 5\n  twice(5) = 10"]);
    let out = bed.good("sym(\"twice\") | eval(\"twice(200)\")");
    has(&out, &["eval: FAILED\n", "lib.rs:7:", "overflow"]);
    assert!(!out.contains("did not run"), "{out}");
    for (script, parts) in [
        (
            "sym(\"twice\") | eval(\"twice(zz)\")",
            &["does not compile with `eval`", "`zz`", "|twice(zz)"][..],
        ),
        ("sym(\"twice\") | eval(\"Secret\")", &["`Debug`", "Secret"]),
        ("sym(\"twice\") | eval(\"(\")", &["does not fit there"]),
        ("sym(\"twice\") | eval", &["wrong values", "(code)"]),
        ("find(\"twice\") | eval(\"1\")", &["exactly one", "found 2"]),
        ("file(\"a.py\") | eval(\"1\")", &["Rust and C++ only"]),
        (
            "find(\"n * 2\") | replace(\"n\")\nsym(\"twice\") | eval(\"1\")",
            &["a script without changes"],
        ),
    ] {
        let out = bed.rejected(script);
        has(&out, parts);
        assert!(!out.contains("hcode_"), "{out}");
        assert_eq!(bed.text("src/lib.rs"), code, "{script}");
    }
    has(
        &bed.look("sym(\"twice\") | eval(\"1\")").unwrap_err(),
        &["use `run`"],
    );
}
