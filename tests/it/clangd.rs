//! `rename`, `refs`, `context`, and `map` for C++, with a real `clangd`.

use hcode::session::{Mode, Session};

use crate::bed::{Bed, has};
use crate::cpp::{STORE, files, project};

const USER: &str = "\
#include \"store.h\"

// A word in a comment is not a use: other
int user() {
    Store s;
    return s.load(1) + s.size();
}
";

/// `other.cpp` uses the header, and no script of these tests changes it before the check.
fn with_user() -> Bed {
    let bed = project();
    bed.write("src/other.cpp", USER);
    bed
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn refs_and_context_join_the_header_and_the_code() {
    let mut bed = with_user();
    assert_eq!(
        bed.see("sym(\"Store::load\") | refs"),
        "src/other.cpp\n# user\n6|    return s.load(1) + s.size();\ntests/check.cpp\n# main\n8|    if (part == \"load\" && s.load(3) != 3) {"
    );
    let from_header = bed.see("sym(\"src/store.h::Store::load\") | refs | count");
    assert_eq!(from_header, "2 places in 2 files");
    let out = bed.see("sym(\"Store::load\") | context");
    has(
        &out,
        &[
            "-- code\nsrc/store.cpp\n# Store::load\n3|int Store::load(int a) const {",
            "-- its other part: the declaration, or the code\nsrc/store.h\n# Store::load\n7|",
            "-- types\nsrc/store.h\n# Store\n5|class Store {",
            "-- uses\nsrc/other.cpp\n# user\n6|",
            "Name them: test(\"name\")",
        ],
    );
    assert!(!out.contains("code that it calls"), "{out}");
    let out = bed.see("sym(\"user\") | context(\"all\")\nmap");
    has(
        &out,
        &[
            "-- code that it calls\nsrc/store.cpp\n# Store::load",
            "user  src/other.cpp:3-7  seen\n  calls: Store::load, Store::size\n  types: Store\n  tests: not known for C++",
        ],
    );
    let out = bed.see("find(\"add(float a) {\", \"src/store.cpp\") | context\nmap");
    has(&out, &["no links: 2 functions in this file have this name"]);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn rename_changes_the_header_the_code_and_the_uses() {
    let mut bed = with_user();
    let script = "sym(\"Store::load\") | rename(\"read\")\nsym(\"Store\") | rename(\"Shop\")";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(&out, &["check: passed, 3 C++ files compile"]);
    has(&bed.text("src/store.h"), &["class Shop {", "int read(int"]);
    has(
        &bed.text("src/store.cpp"),
        &["int Shop::read(int a) const {"],
    );
    has(&bed.text("src/other.cpp"), &["Shop s;", "s.read(1)"]);
    has(&bed.text("tests/check.cpp"), &["Shop s;", "s.read(3)"]);
    bed.session.undo(1).unwrap();
    assert_eq!(bed.text("src/store.cpp"), STORE);
    assert_eq!(
        bed.see("sym(\"Store::load\") | refs | count"),
        "2 places in 2 files"
    );
    has(
        &bed.rejected("sym(\"Store::load\") | rename(\"not valid\")"),
        &["not valid"],
    );
}

/// `clangd` alone gives no uses here, and no error.
#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn a_changed_header_does_not_hide_uses() {
    let mut bed = with_user();
    let count = "sym(\"Store::load\") | refs | count";
    assert_eq!(bed.see(count), "2 places in 2 files");
    bed.good("find(\"load(int a)\", \"src/store.*\") | all | replace(\"load(long a)\")");
    assert_eq!(bed.see(count), "2 places in 2 files");
    // A different program changes the files, and the server starts again.
    for name in ["src/store.h", "src/store.cpp"] {
        bed.write(
            name,
            &bed.text(name).replace("load(long a)", "load(char a)"),
        );
    }
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), false).unwrap();
    assert_eq!(bed.see(count), "2 places in 2 files");
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn what_cpp_cannot_do_says_so() {
    let mut bed = with_user();
    let change = "find(\"return 2;\", \"src/store.cpp\") | replace(\"return 3;\")\n";
    for (script, part) in [
        (
            &*format!("{change}sym(\"Store::load\") | refs"),
            "Use a new script",
        ),
        ("sym(\"Store::load\") | test", "Name them"),
        ("sym(\"Store::load\") | peek(\"a\")", "Rust only"),
        ("sym(\"Store::load\") | eval(\"1\")", "Rust only"),
    ] {
        has(&bed.rejected(script), &[part]);
        assert_eq!(bed.text("src/store.cpp"), STORE, "{script}");
    }
    has(
        &files().look("sym(\"Store::load\") | refs").unwrap_err(),
        &["src/store.cpp: there is no compile_commands.json", "cmake"],
    );
}
