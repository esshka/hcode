//! `rename` and `refs`, with a real `rust-analyzer`.

use hcode::session::Mode;

use crate::bed::{Bed, has};

const LIB: &str = "\
pub mod store;
pub mod config;

use crate::store::Store;

pub struct User {
    pub name: String,
}

pub fn make(name: String) -> User {
    User { name }
}

pub fn go() -> u8 {
    Store.load() + config::Config.load()
}
";
const STORE: &str = "\
pub struct Store;

impl Store {
    pub fn load(&self) -> u8 {
        1
    }
}
";
const CONFIG: &str = "\
pub struct Config;

impl Config {
    pub fn load(&self) -> u8 {
        crate::store::Store.load()
    }
}
";

fn project() -> Bed {
    Bed::cargo(&[
        ("src/lib.rs", LIB),
        ("src/store.rs", STORE),
        ("src/config.rs", CONFIG),
        ("README.md", "Use `load` for this.\n"),
    ])
}

#[test]
fn rename_follows_the_meaning() {
    let mut bed = project();
    let out = bed
        .run_as(r#"sym("Store::load") | rename("load_doc")"#, Mode::Strict)
        .unwrap();
    has(
        &out,
        &[
            "src/lib.rs: 15 go",
            "src/store.rs: 4 Store::load_doc",
            "check: passed",
        ],
    );
    has(
        &out,
        &[
            "the word `load` stays in 3 places",
            "README.md:1",
            "src/config.rs:4",
        ],
    );
    has(
        &bed.text("src/lib.rs"),
        &["Store.load_doc() + config::Config.load()"],
    );
    has(
        &bed.text("src/config.rs"),
        &["pub fn load(&self)", "Store.load_doc()"],
    );
    assert_eq!(bed.text("README.md"), "Use `load` for this.\n");

    let field = r#"sym("User") | find("name") | rename("title")"#;
    has(
        &bed.run_as(field, Mode::Strict).unwrap(),
        &["check: passed"],
    );
    has(
        &bed.text("src/lib.rs"),
        &["pub title: String", "User { title: name }"],
    );

    has(
        &bed.rejected(r#"sym("go") | rename("not valid")"#),
        &["not valid"],
    );
    has(
        &bed.rejected(r#"find("Store") | rename("X")"#),
        &["exactly one symbol"],
    );
    has(
        &bed.rejected(r#"file("src/lib.rs") | rename("X")"#),
        &["needs a symbol"],
    );

    // The server gets the old text after an undo.
    bed.session.undo(2).unwrap();
    assert_eq!(bed.text("src/lib.rs"), LIB);
    bed.run_as(r#"sym("Store::load") | rename("read")"#, Mode::Strict)
        .unwrap();
    has(&bed.text("src/lib.rs"), &["Store.read()"]);
}

#[test]
fn rename_sees_text_that_is_not_on_the_disk() {
    let mut bed = project();
    let script = "\
sym(\"go\") | after(\"\\npub fn more() -> u8 {\\n    Store.load()\\n}\")
file(\"src/lib.rs\") | before(\"pub mod extra;\")
file(\"src/extra.rs\") | create(\"pub fn x() -> u8 {\\n    crate::store::Store.load()\\n}\\n\")
sym(\"Store::load\") | rename(\"load_doc\")
sym(\"Store::load_doc\")";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(
        &out,
        &[
            "src/extra.rs: created",
            "check: passed",
            "4|    pub fn load_doc(&self)",
        ],
    );
    has(&bed.text("src/extra.rs"), &["Store.load_doc()"]);
    assert_eq!(
        bed.text("src/lib.rs").matches("Store.load_doc()").count(),
        2
    );
}

#[test]
fn rename_of_a_module_moves_its_file() {
    let mut bed = project();
    bed.write("src/config/deep.rs", "pub fn d() {}\n");
    bed.write("src/config.rs", &format!("pub mod deep;\n{CONFIG}"));
    let script = "sym(\"src/lib.rs::store\") | rename(\"storage\")\nsym(\"src/lib.rs::config\") | rename(\"options\")";
    let out = bed.run_as(script, Mode::Strict).unwrap();
    has(
        &out,
        &["src/storage.rs: moved from src/store.rs", "check: passed"],
    );
    assert!(!bed.path("src/store.rs").exists() && !bed.path("src/config.rs").exists());
    assert_eq!(bed.text("src/storage.rs"), STORE);
    has(
        &bed.text("src/lib.rs"),
        &[
            "pub mod storage;",
            "use crate::storage::Store;",
            "options::Config",
        ],
    );
    has(&bed.text("src/options.rs"), &["crate::storage::Store"]);
    assert_eq!(bed.text("src/options/deep.rs"), "pub fn d() {}\n");
    bed.session.undo(1).unwrap();
    assert_eq!(
        (bed.text("src/lib.rs"), bed.text("src/store.rs")),
        (LIB.into(), STORE.into())
    );
    assert!(!bed.path("src/storage.rs").exists());
}

#[test]
fn refs_are_a_selection() {
    let mut bed = project();
    assert_eq!(
        bed.see(r#"sym("Store::load") | refs | show"#),
        "src/config.rs\n# Config::load\n5|        crate::store::Store.load()\nsrc/lib.rs\n# go\n15|    Store.load() + config::Config.load()"
    );
    let e = bed.rejected(r#"sym("Store::load") | refs | replace("x")"#);
    has(&e, &["2 places", "src/config.rs:5, src/lib.rs:15"]);
    bed.good(r#"sym("Store::load") | refs | all | replace("other")"#);
    has(
        &bed.text("src/lib.rs"),
        &["Store.other() + config::Config.load()"],
    );
    has(&bed.text("src/store.rs"), &["fn load("]);
}

#[test]
fn rust_only() {
    let mut bed = Bed::new(&[("a.py", "def f():\n    pass\n"), ("b.rs", "fn g() {}\n")]);
    has(
        &bed.rejected(r#"sym("f") | rename("g")"#),
        &["for Rust and C++ only", "`sub(old, new)`"],
    );
    has(
        &bed.rejected(r#"sym("g") | rename("h")"#),
        &["not in a Cargo project"],
    );
}
