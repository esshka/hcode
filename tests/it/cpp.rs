//! C++: symbols, the compiler, and `ctest`, on a small CMake project.

use std::process::Command;

use hcode::session::Mode;

use crate::bed::{Bed, has, reason};

pub const CMAKE: &str = "\
cmake_minimum_required(VERSION 3.20)
project(t CXX)
set(CMAKE_CXX_STANDARD 20)
add_library(core STATIC src/store.cpp src/other.cpp)
add_executable(check tests/check.cpp)
target_include_directories(core PUBLIC src)
target_link_libraries(check core)
enable_testing()
add_test(NAME load COMMAND check load)
add_test(NAME size COMMAND check size)
";
const HEADER: &str = "\
#pragma once
struct At {
    int x = 0;
};
class Store {
public:
    int load(int a) const;
    int size() const;
    void add(int a);
    void add(float a);
};
";
pub const STORE: &str = "\
#include \"store.h\"

int Store::load(int a) const {
    return a;
}

int Store::size() const {
    return 2;
}

void Store::add(int a) {
    (void)a;
}

void Store::add(float a) {
    (void)a;
}
";
const CHECK: &str = "\
#include \"store.h\"
#include <cstdio>
#include <string>

int main(int, char** argv) {
    Store s;
    std::string part = argv[1];
    if (part == \"load\" && s.load(3) != 3) {
        std::puts(\"load is wrong\");
        return 1;
    }
    return part == \"size\" && s.size() != 2;
}
";

pub fn files() -> Bed {
    Bed::new(&[
        ("CMakeLists.txt", CMAKE),
        (".gitignore", "/build\n"),
        ("src/store.h", HEADER),
        ("src/store.cpp", STORE),
        ("src/other.cpp", "int other() {\n    return 1;\n}\n"),
        ("tests/check.cpp", CHECK),
    ])
}

pub fn project() -> Bed {
    configured(files())
}

pub fn project_of(files: &[(&str, &str)]) -> Bed {
    configured(Bed::new(files))
}

fn configured(bed: Bed) -> Bed {
    let mut cmake = Command::new("cmake");
    cmake.args([
        "-S",
        ".",
        "-B",
        "build",
        "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
    ]);
    let made = cmake.current_dir(bed.dir.path()).output().unwrap();
    assert!(made.status.success(), "{made:?}");
    bed
}

#[test]
fn a_symbol_is_the_definition() {
    let mut bed = files();
    let out = bed.see("sym(\"Store::load\")");
    has(&out, &["src/store.cpp", "return a;"]);
    let out = bed.see("sym(\"src/store.h::Store::load\")");
    has(&out, &["int load(int a) const;"]);
    let e = bed.look("sym(\"src/store.cpp::Store::add\")").unwrap_err();
    has(
        &e,
        &[
            "2 symbols",
            "src/store.cpp:11 void Store::add(int a) {",
            "src/store.cpp:15 void Store::add(float a) {",
            "| up",
        ],
    );
    let e = bed.look("sym(\"Store::add\")").unwrap_err();
    has(&e, &["4 symbols", "src/store.h:10 void add(float a);"]);
    let out = bed.see("find(\"add(float a) {\", \"src/store.cpp\") | up");
    has(&out, &["void Store::add(float a)"]);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn only_the_files_that_see_the_change_compile() {
    let mut bed = project();
    let one = "sym(\"Store::load\") | body | replace(\"return a + 0;\")";
    let out = bed.run_as(one, Mode::Strict).unwrap();
    has(&out, &["check: passed, 1 C++ files compile"]);
    let header = "sym(\"src/store.h::Store::size\") | before(\"    int more = 0;\")";
    let out = bed.run_as(header, Mode::Strict).unwrap();
    has(&out, &["check: passed, 2 C++ files compile"]);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn a_new_cpp_error_takes_the_script_back() {
    let mut bed = project();
    let script = "sym(\"Store::load\") | body | replace(\"return a.gone();\")";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(
        &e,
        &["adds 1 compiler errors", "src/store.cpp:4:", "a.gone()"],
    );
    assert_eq!(bed.text("src/store.cpp"), STORE);

    // The error is in a file that the script does not change.
    let script = "sym(\"src/store.h::Store::load\") | delete\nsym(\"Store::load\") | delete";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(&e, &["tests/check.cpp:8:", "load"]);
    assert_eq!(bed.text("src/store.h"), HEADER);

    // Without the brackets, the text is not C++, and the compiler says so.
    let script = "find(\"return 2;\") | replace(\"if (1 {\")";
    has(
        &reason(bed.run_as(script, Mode::Strict)),
        &["src/store.cpp:8:"],
    );
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn an_old_cpp_error_does_not_count_and_a_new_one_on_its_line_does() {
    let mut bed = project();
    let broken = "int other() {\n    return gone;\n}\n";
    bed.write("src/other.cpp", broken);
    let out = bed
        .run_as("file(\"src/other.cpp\") | before(\"// a\")", Mode::Strict)
        .unwrap();
    has(&out, &["no new errors, 1 old errors stay"]);
    let out = bed
        .run_as(
            "find(\"return gone\") | replace(\"return 1\")",
            Mode::Strict,
        )
        .unwrap();
    has(&out, &["check: passed"]);
}

/// A repair of one file does not hide a new error in a different one.
#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn a_repair_does_not_excuse_an_error_in_a_different_file() {
    let mut bed = project();
    bed.write("src/other.cpp", "int other() {\n    return gone;\n}\n");
    let script = "find(\"return gone\") | replace(\"return 1\")\nsym(\"Store::load\") | body | replace(\"return lost;\")";
    let e = reason(bed.run_as(script, Mode::Strict));
    has(&e, &["adds 1 compiler errors", "src/store.cpp:4:", "lost"]);
    assert_eq!(bed.text("src/store.cpp"), STORE);

    // The old error of the header hid this one, so the repair stays.
    bed.write(
        "src/other.cpp",
        "#include \"none.h\"\nint other() {\n    return gone;\n}\n",
    );
    let script = "find(\"#include \\\"none.h\\\"\\n\") | delete";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(
        &out,
        &["1 other errors are visible now", "src/other.cpp:2:"],
    );
}

/// The grammar has a false error for this line.
#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn correct_code_that_the_grammar_does_not_know_stays() {
    let mut bed = project();
    let script = "sym(\"src/store.cpp::Store::add\")";
    assert!(bed.look(script).is_err());
    let script = "find(\"(void)a;\", \"src/store.cpp\") | all | replace(\"int b; return void((b = 1, a = b));\")";
    has(
        &bed.run_as(script, Mode::Strict).unwrap(),
        &["check: passed"],
    );
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn a_named_test_runs_and_a_broken_one_takes_the_script_back() {
    let mut bed = project();
    let change = |n: &str| format!("sym(\"Store::load\") | body | replace(\"return {n};\")\n");
    let out = bed
        .run_as(&(change("a + 0") + "test(\"load\")"), Mode::Strict)
        .unwrap();
    has(&out, &["test: 1 passed of the tests in the script"]);
    let e = reason(bed.run_as(&(change("7") + "test(\"load\")"), Mode::Strict));
    has(&e, &["breaks 1 tests", "FAILED load", "load is wrong"]);
    has(&bed.text("src/store.cpp"), &["return a + 0;"]);

    has(&bed.good("test(\"all\")"), &["test: 2 passed of all tests"]);
    let out = bed.good("test(\"load\")\ntest(\"nothing\")");
    has(&out, &["1 passed", "did not run: nothing"]);
    let e = reason(bed.run_as(&(change("a") + "test"), Mode::Strict));
    has(&e, &["Name them", "test(\"name\")"]);
}

#[test]
#[cfg_attr(
    windows,
    ignore = "CMake makes no compile_commands.json for Visual Studio"
)]
fn a_cpp_file_without_a_check_says_so() {
    let mut bed = files();
    let script = "find(\"return 1;\", \"src/other.cpp\") | replace(\"return 2;\")";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(
        &out,
        &[
            "check: none for src/other.cpp",
            "-DCMAKE_EXPORT_COMPILE_COMMANDS=ON",
        ],
    );
    // Here the syntax check is the only one.
    let script = "find(\"return 2;\", \"src/other.cpp\") | replace(\"if (1 {\")";
    has(
        &reason(bed.run_as(script, Mode::Strict)),
        &["new syntax error"],
    );

    let mut bed = project();
    let script = "file(\"src/new.cpp\") | create(\"int fresh() { return 1; }\\n\")";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(&out, &["check: none for src/new.cpp, because no command"]);
}
