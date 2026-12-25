//! What `context` shows, with a real `rust-analyzer`.

use crate::bed::{Bed, has};

const LIB: &str = "\
pub struct Item {
    pub size: u8,
}

/// Not used by `load`.
pub struct Other;

pub enum Mode {
    Fast,
    Slow,
}

pub struct Store {
    items: Vec<Item>,
}

fn helper(i: &Item) -> u8 {
    i.size
}

impl Store {
    pub fn load(&self, mode: Mode) -> u8 {
        let first = helper(&self.items[0]);
        match mode {
            Mode::Fast => first,
            Mode::Slow => Self::slow(first),
        }
    }

    fn slow(first: u8) -> u8 {
        first
    }
}

pub fn go(s: &Store) -> u8 {
    s.load(Mode::Fast) + s.load(Mode::Slow)
}

#[cfg(test)]
mod tests {
    #[test]
    fn direct() {
        super::Store { items: vec![] }.load(super::Mode::Fast);
    }
}
";

fn project() -> Bed {
    Bed::cargo(&[
        ("src/lib.rs", LIB),
        (
            "tests/common/mod.rs",
            "pub fn run(s: &t::Store) -> u8 {\n    t::go(s)\n}\n",
        ),
        (
            "tests/one.rs",
            "mod common;\n#[test]\nfn through_one(s: &t::Store) {\n    common::run(s);\n}\n",
        ),
        (
            "tests/two.rs",
            "mod common;\n#[test]\nfn through_two(s: &t::Store) {\n    common::run(s);\n}\n\n#[test]\nfn nothing() {}\n",
        ),
    ])
}

#[test]
fn all_that_a_change_needs() {
    let mut bed = project();
    let out = bed.see(r#"sym("Store::load") | context"#);
    let part = |a: &str, b: &str| {
        let rest = out.split_once(a).unwrap_or_else(|| panic!("{a}: {out}")).1;
        rest.split_once(b).map_or(rest, |(p, _)| p).to_string()
    };
    has(
        &part("-- code", "-- types"),
        &["# Store::load\n", "Mode::Slow => Self::slow(first)"],
    );
    let types = part("-- types", "-- code that it calls");
    has(&types, &["# Mode\n", "# Store\n"]);
    assert!(!types.contains("Other"), "{types}");
    let functions = part("-- code that it calls", "-- uses");
    has(
        &functions,
        &["# helper\n", "    i.size\n", "# Store::slow\n"],
    );
    let uses = part("-- uses", "-- tests");
    has(
        &uses,
        &["# go\n", "s.load(Mode::Fast) + s.load(Mode::Slow)"],
    );
    assert!(!uses.contains("direct"), "{uses}");
    let tests = part("-- tests", "zzz");
    has(
        &tests,
        &[
            "src/lib.rs::tests::direct",
            "tests/one.rs::through_one",
            "tests/two.rs::through_two",
        ],
    );
    assert!(!tests.contains("nothing"), "{tests}");

    // The agent saw the code, so a change by others is an error.
    bed.write(
        "src/lib.rs",
        &LIB.replace("&self.items[0]", "&self.items[1]"),
    );
    has(
        &bed.rejected(r#"sym("Store::load") | delete"#),
        &["changed after you saw it"],
    );

    let out = bed.see(r#"sym("Store::slow") | context"#);
    has(
        &out,
        &["-- uses", "Self::slow(first)", "tests/two.rs::through_two"],
    );
    has(
        &bed.see(r#"sym("Other") | context"#),
        &["found none that reach"],
    );
    // A match stands for its symbol, and a test does not count if there is other code.
    let out = bed.see(r#"find("load(") | context("all")"#);
    has(&out, &["# go\n", "# Store::load\n"]);
    assert!(
        !out.split("-- types").next().unwrap().contains("direct"),
        "{out}"
    );
    has(
        &bed.look(r#"file("Cargo.toml") | context"#).unwrap_err(),
        &["needs symbols of Rust or C++"],
    );
}

#[test]
fn large_code_has_a_signature_and_a_short_function_shows_more() {
    let long: String = (0..70).map(|i| format!("    let _x{i} = {i};\n")).collect();
    let middle: String = (0..10)
        .map(|i| format!("    let _y{i} = inner();\n"))
        .collect();
    let code = format!(
        "pub fn short() {{\n    middle();\n    long();\n}}\n\nfn middle() {{\n{middle}}}\n\nfn inner() -> u8 {{\n    1\n}}\n\nfn long() {{\n{long}}}\n"
    );
    let mut bed = Bed::cargo(&[("src/lib.rs", "pub mod a;\n"), ("src/a.rs", &code)]);
    // The path has the name of the module.
    let out = bed.see(r#"sym("a::short") | context"#);
    has(&out, &["# middle\n", "# inner\n", " long: fn long()"]);
    assert!(!out.contains("_x5"), "{out}");
}

#[test]
fn blocked_files_stay_closed() {
    let mut bed = project();
    bed.write(
        "src/secret.rs",
        "pub fn key(s: &crate::Store) -> u8 {\n    s.load(crate::Mode::Fast)\n}\n",
    );
    bed.write("src/lib.rs", &format!("mod secret;\n{LIB}"));
    has(&bed.see(r#"sym("Store::load") | refs"#), &["src/secret.rs"]);
    bed.write(
        ".claude/settings.json",
        r#"{"permissions":{"deny":["Read(src/secret.rs)"]}}"#,
    );
    for step in ["refs", "context"] {
        let out = bed.see(&format!("sym(\"Store::load\") | {step}"));
        assert!(out.contains("# go") && !out.contains("secret"), "{out}");
    }
    has(
        &bed.rejected(r#"sym("Store::load") | rename("read")"#),
        &["src/secret.rs: blocked"],
    );
}

#[test]
fn tests_about_the_code_come_first() {
    let mut bed = Bed::cargo(&[
        (
            "src/lib.rs",
            "pub mod store;\npub fn go() {\n    store::load();\n}\n",
        ),
        ("src/store.rs", "pub fn load() {}\n"),
        (
            "tests/a.rs",
            "#[test]\nfn near() {\n    t::store::load();\n}\n",
        ),
        ("tests/store.rs", "#[test]\nfn far() {\n    t::go();\n}\n"),
        (
            "tests/z.rs",
            "#[test]\nfn go_and_load_it() {\n    t::go();\n}\n",
        ),
    ]);
    let out = bed.see("sym(\"store::load\") | context");
    let at = |name: &str| out.find(name).unwrap_or_else(|| panic!("{name}: {out}"));
    assert!(
        at("::far") < at("::near") && at("::go_and_load_it") < at("::near"),
        "{out}"
    );
}
