//! `peek` and `eval` for C++.

use hcode::session::{Mode, Session};

use crate::bed::{Bed, has};
use crate::cpp::{CMAKE, project_of};

const HEADER: &str = "\
#pragma once
#include <string>
#include <vector>
namespace shop {
struct Item {
    int size = 1;
    std::string name;
};
int total(const std::vector<Item>& all);
inline int twice(int a) { return a * 2; }
void nothing();
}  // namespace shop
";
const STORE: &str = "\
#include \"store.h\"

#include <cassert>

namespace shop {
namespace {
int ready = twice(21);
int hidden(int a) {
    assert(a < 100);
    if (a > 2)
        return a + 1;
    return a;
}
}  // namespace

int total(const std::vector<Item>& all) {
    int sum = 0;
    for (const Item& i : all) sum += hidden(i.size);
    return sum;
}

void nothing() {}
}  // namespace shop
";
const CHECK: &str = "\
#include \"store.h\"

int main(int, char** argv) {
    const std::string part = argv[1];
    if (part == \"load\") return shop::total({{1, \"a\"}, {5, \"b\"}}) != 7;
    return part == \"size\" && shop::total({{2, \"c\"}}) != 9;
}
";

fn project() -> Bed {
    project_of(&[
        ("CMakeLists.txt", CMAKE),
        (".gitignore", "/build\n"),
        ("src/store.h", HEADER),
        ("src/store.cpp", STORE),
        ("src/other.cpp", "int other() { return 1; }\n"),
        ("tests/check.cpp", CHECK),
    ])
}

fn is_the_same(bed: &Bed) {
    assert_eq!(bed.text("src/store.h"), HEADER);
    assert_eq!(bed.text("src/store.cpp"), STORE);
    assert_eq!(bed.text("tests/check.cpp"), CHECK);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn values_while_a_cpp_test_runs() {
    let mut bed = project();
    // The loop has no braces, and so has the `if`.
    let script = "\
find(\"hidden(i.size)\") | peek
find(\"sum += \") | peek(\"i.name\", \"sum\")
find(\"return a + 1;\") | peek(\"a\")
sym(\"src/store.cpp::shop::total\") | peek(\"all.size()\")
test(\"load\")
test(\"size\")
test(\"none\")";
    let out = bed.good(script);
    has(
        &out,
        &[
            "load: passed\n  src/store.cpp:16 all.size() = 2\n  src/store.cpp:18 i.name = \"a\"\n  src/store.cpp:18 sum = 0\n  src/store.cpp:18 hidden(i.size) = 1\n  src/store.cpp:18 i.name = \"b\"\n  src/store.cpp:18 sum = 1\n  src/store.cpp:11 a = 5\n  src/store.cpp:18 hidden(i.size) = 6",
            "size: FAILED\n",
            "none: did not run",
        ],
    );
    is_the_same(&bed);
    // The next build does not have the probes, and the tests are the same as before.
    let out = bed.run_as("test(\"load\")", Mode::Strict).unwrap();
    has(&out, &["test: 1 passed"]);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn eval_runs_cpp_code_without_a_test() {
    let mut bed = project();
    let script = "\
sym(\"hidden\") | eval(\"hidden(5)\", \"auto a = hidden(1); a + ready // why\", \"nothing()\", \"std::vector{1.5, 0.1, 8388608e1, 1e300}\")
find(\"return a;\") | peek(\"a\")";
    assert_eq!(
        bed.good(script).trim(),
        "eval: passed\n  hidden(5) = 6\n  src/store.cpp:12 a = 1\n  auto a = hidden(1); a + ready // why = 43\n  nothing() = ()\n  std::vector{1.5, 0.1, 8388608e1, 1e300} = [1.5, 0.1, 83886080, 1e+300]"
    );
    is_the_same(&bed);
    // A header has no command of its own.
    let out = bed.good("sym(\"twice\") | eval(\"twice(4)\", \"Item{3, \\\"x\\\"}\")");
    has(&out, &["twice(4) = 8\n"]);
    // `gcc` cannot list the fields.
    let texts = ["= {size: 3, name: \"x\"}", "= <shop::Item>"];
    assert!(texts.iter().any(|t| out.contains(t)), "{out}");
    // The file of `main` itself.
    let out = bed.good("sym(\"main\") | eval(\"shop::twice(1)\")");
    has(&out, &["shop::twice(1) = 2"]);
    let out = bed.good("sym(\"hidden\") | eval(\"hidden(1)\", \"hidden(100)\")");
    has(&out, &["eval: FAILED\n", "a < 100", "hidden(1) = 1"]);
    is_the_same(&bed);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn wrong_cpp_values_leave_the_code_as_it_is() {
    let mut bed = project();
    for (script, parts) in [
        (
            "sym(\"hidden\") | eval(\"hidden(zz)\")",
            &["does not compile with `eval`", "'zz'", "|hidden(zz)"][..],
        ),
        (
            "find(\"return sum;\") | peek(\"i\")\ntest(\"load\")",
            &[
                "does not compile with `peek`",
                "src/store.cpp:19:",
                "|    return sum;",
            ],
        ),
        ("find(\"return sum;\") | peek(\"sum\")", &["name the test"]),
        (
            "find(\"int sum\") | peek\ntest(\"load\")",
            &["needs a value here"],
        ),
        (
            "find(\"int ready\") | peek(\"1\")\ntest(\"load\")",
            &["in the code of a function"],
        ),
        (
            "sym(\"hidden\") | eval(\"1\")\ntest(\"load\")",
            &["not both"],
        ),
        (
            "sym(\"hidden\") | eval(\"1\")\nsym(\"twice\") | eval(\"1\")",
            &["one `eval`"],
        ),
    ] {
        let out = bed.rejected(script);
        has(&out, parts);
        assert!(!out.contains("hcode_"), "{out}");
        is_the_same(&bed);
    }
    let root = bed.dir.path().to_path_buf();
    bed.session = Session::new(&root, std::slice::from_ref(&root), true).unwrap();
    has(
        &bed.rejected("sym(\"hidden\") | eval(\"1\")"),
        &["--no-exec"],
    );
}
