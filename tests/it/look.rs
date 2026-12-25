//! Sources, selection steps, and output steps.

use std::fs;

use hcode::session::LookParams;

use crate::bed::{Bed, has};

const STORE: &str = "\
pub struct Store;

impl Store {
    /// Gets it.
    pub fn load(&self) -> u8 {
        let a = Some(1).unwrap();
        a + Some(2).unwrap()
    }

    pub fn save(&self) {}
}
";

fn store() -> Bed {
    Bed::new(&[
        ("src/store.rs", STORE),
        (
            "src/config.rs",
            "pub struct Config;\nimpl Config {\n    pub fn load(&self) {}\n}\nfn load() {} // TODO\n",
        ),
        ("notes.md", "TODO load\n"),
    ])
}

#[test]
fn a_symbol_with_and_without_a_path() {
    let mut bed = store();
    let want = "src/store.rs\n# Store::load\n4|    /// Gets it.\n5|    pub fn load(&self) -> u8 {\n6|        let a = Some(1).unwrap();\n7|        a + Some(2).unwrap()\n8|    }";
    assert_eq!(bed.see(r#"sym("Store::load")"#), want);
    assert_eq!(bed.see(r#"sym("src/store.rs::load") | show"#), want);
}

#[test]
fn a_name_of_more_symbols_is_an_error_with_all_names() {
    let mut bed = store();
    let e = bed.look(r#"sym("load")"#).unwrap_err();
    has(
        &e,
        &[
            "3 symbols",
            "src/store.rs::Store::load",
            "src/config.rs::Config::load",
            "src/config.rs::load",
        ],
    );
    // Each name of the list works.
    has(
        &bed.see(r#"sym("src/config.rs::load")"#),
        &["fn load() {} // TODO"],
    );
}

#[test]
fn a_missing_symbol_names_similar_ones() {
    let mut bed = store();
    has(
        &bed.look(r#"sym("Store::lod")"#).unwrap_err(),
        &["no symbol", "Store::load"],
    );
    has(
        &bed.look(r#"sym("src/store.rs::sav")"#).unwrap_err(),
        &["Similar: Store::save"],
    );
    has(
        &bed.look(r#"sym("src/no.rs::a")"#).unwrap_err(),
        &["no such file"],
    );
    has(&bed.rejected(r#"sym("lod") | delete"#), &["load"]);
}

#[test]
fn text_search_obeys_the_glob_and_git() {
    let mut bed = store();
    bed.write(".gitignore", "out/\n");
    bed.write("out/a.rs", "TODO\n");
    bed.write(".github/a.yml", "TODO\n");
    assert_eq!(
        bed.see(r#"find("TODO", "src/**/*.rs")"#),
        "src/config.rs\n# load\n5|fn load() {} // TODO"
    );
    assert_eq!(bed.see(r#"find("TODO") | count"#), "3 places in 3 files");
    assert_eq!(
        bed.see(r#"find("TODO", "out/*.rs") | count"#),
        "0 places in 0 files"
    );
    assert_eq!(bed.see(r#"find("nothing")"#), "no matches");
    assert_eq!(
        bed.see(r#"match("fn \\w+\\(&self\\)", "*.rs") | count"#),
        "3 places in 2 files"
    );
}

#[test]
fn narrower_and_wider() {
    let mut bed = store();
    assert_eq!(
        bed.see(r#"sym("Store::load") | find("unwrap()") | count"#),
        "2 places in 1 files"
    );
    has(
        &bed.see(r#"sym("Store::load") | body"#),
        &["# Store::load\n6|", "\n7|"],
    );
    let up = bed.see(r#"find("unwrap()") | up | outline"#);
    assert_eq!(up.matches("fn load").count(), 1, "{up}");
    has(
        &bed.see(r#"sym("Store::load") | up | outline"#),
        &["3-11 impl Store"],
    );
    assert_eq!(
        bed.see(r#"find("Some(") | line | count"#),
        "2 places in 1 files"
    );
    assert_eq!(
        bed.see(r#"file("src/store.rs") | span("let a", "a +")"#),
        "src/store.rs\n# Store::load\n6|        let a = Some(1).unwrap();\n7|        a + Some(2).unwrap()"
    );
    let e = bed
        .look(r#"file("src/store.rs") | span("pub fn", "}")"#)
        .unwrap_err();
    has(&e, &["more than one line: 5, 10"]);
    has(
        &bed.look(r#"file("src/store.rs") | span("let a", "zzz")"#)
            .unwrap_err(),
        &["no line with `zzz`"],
    );
    has(
        &bed.look(r#"sym("Store") | body"#).unwrap_err(),
        &["has no body"],
    );
    assert_eq!(
        bed.see(r#"file("src") | find("TODO") | count"#),
        "1 places in 1 files"
    );
}

#[test]
fn output_steps() {
    let mut bed = store();
    assert_eq!(
        bed.see(r#"file("src/store.rs") | lines(10, 99)"#),
        "src/store.rs\n10|    pub fn save(&self) {}\n11|}"
    );
    has(
        &bed.look(r#"file("src/store.rs") | lines(40, 50)"#)
            .unwrap_err(),
        &["11 lines only"],
    );
    let outline = bed.see(r#"file("src") | outline"#);
    has(
        &outline,
        &[
            "src/config.rs 5 lines",
            "src/store.rs 11 lines",
            "\n  4-8 pub fn load(&self) -> u8",
        ],
    );
    has(
        &bed.look(r#"file("src")"#).unwrap_err(),
        &["is a directory"],
    );
    has(
        &bed.look(r#"file("src/no.rs")"#).unwrap_err(),
        &["no such file"],
    );
    has(
        &bed.look(r#"sym("Store::load") | delete"#).unwrap_err(),
        &["use `run`", "line 1:22"],
    );
}

#[test]
fn a_large_answer_says_what_is_missing() {
    let text: String = (1..=500).map(|i| format!("line {i}\n")).collect();
    let mut bed = Bed::new(&[("a.txt", &text)]);
    let mut look = |script: &str| {
        let p = LookParams {
            script: script.into(),
            budget: Some(300),
        };
        bed.session.look(&p).unwrap()
    };
    let first = look(r#"file("a.txt")"#);
    assert!(first.len() <= 900, "{}", first.len());
    let rest = first
        .lines()
        .last()
        .unwrap()
        .strip_prefix("not shown (budget): ")
        .unwrap();
    let last: usize = first
        .lines()
        .rev()
        .nth(1)
        .unwrap()
        .split_once('|')
        .unwrap()
        .0
        .parse()
        .unwrap();
    assert_eq!(rest, format!("file(\"a.txt\") | lines({}, 500)", last + 1));
    has(&look(rest), &[&format!("{}|line {}", last + 1, last + 1)]);
    has(&look(r#"find("line")"#), &["matches in a.txt"]);
}

#[test]
fn files_outside_and_blocked_files_stay_closed() {
    let mut bed = Bed::new(&[
        ("p/a.rs", "// KEY\n"),
        ("p/.env", "KEY=1\n"),
        (
            "p/.claude/settings.json",
            r#"{"permissions":{"deny":["Read(.env)"]}}"#,
        ),
        ("secret.rs", "// KEY\n"),
    ]);
    let root = bed.path("p");
    bed.session = hcode::session::Session::new(&root, std::slice::from_ref(&root), false).unwrap();
    let e = bed.look(r#"file("../secret.rs")"#).unwrap_err();
    has(&e, &["outside the allowed roots"]);
    let found = bed.see(r#"find("KEY")"#);
    assert!(found.contains("a.rs") && !found.contains("env"), "{found}");
    has(&bed.look(r#"file(".env")"#).unwrap_err(), &["deny rule"]);
    has(
        &bed.rejected(r#"file(".git/hooks/x") | create("x")"#),
        &["Git data"],
    );
    fs::write(root.join("b.bin"), b"KEY\0").unwrap();
    assert!(!bed.see(r#"find("KEY")"#).contains("b.bin"));
    has(&bed.look(r#"file("b.bin")"#).unwrap_err(), &["binary"]);
}

/// Each block with `hcode` in the documents is a correct script.
#[test]
fn the_examples_of_the_documents_are_scripts() {
    let language = include_str!("../../docs/language.md");
    let blocks: Vec<&str> = language.split("```hcode\n").skip(1).collect();
    assert!(blocks.len() >= 7);
    let readme = include_str!("../../README.md");
    let readme: Vec<&str> = readme.split("```hcode\n").skip(1).collect();
    assert!(readme.len() >= 3);
    let tool = include_str!("../../docs/tool.md")
        .split_once("Example:\n")
        .unwrap()
        .1;
    let all = blocks.iter().chain(&readme);
    let all = all.filter(|b| !b.starts_with("again"));
    for block in all.map(|b| b.split("```").next().unwrap()).chain([tool]) {
        let mut commands = hcode::commands::Commands::default();
        hcode::script::parse(block, &mut commands).unwrap_or_else(|e| panic!("{e}\n{block}"));
    }
    let (steps, sources) = (
        "body find match line up span refs all expect replace sub before after delete create rename show lines outline count context peek eval",
        "sym file find match help map test again",
    );
    for name in steps.split(' ').chain(sources.split(' ')) {
        assert!(
            ["`", "("]
                .iter()
                .any(|end| language.contains(&format!("`{name}{end}"))),
            "{name} is not in a table"
        );
    }
}
