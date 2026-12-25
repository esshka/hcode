//! The map, with a real `rust-analyzer`.

use hcode::session::Mode;

use crate::bed::{Bed, has};

const LIB: &str = "\
pub struct Item(pub u8);

pub fn helper(i: &Item) -> u8 {
    i.0
}

pub fn load(i: &Item) -> u8 {
    helper(i) + 1
}

pub fn go() -> u8 {
    let i = Item(1);
    load(&i)
}

#[cfg(test)]
mod tests {
    #[test]
    fn direct() {
        assert_eq!(super::load(&super::Item(1)), 2);
    }

    #[test]
    fn through() {
        assert_eq!(super::go(), 2);
    }
}
";

fn project() -> Bed {
    Bed::cargo(&[("src/lib.rs", LIB)])
}

#[test]
fn the_map_shows_what_is_open() {
    let mut bed = project();
    has(&bed.see("map"), &["the map is empty"]);
    bed.see(r#"sym("load") | context"#);
    let map = bed.see("map");
    has(
        &map,
        &[
            "load  src/lib.rs:7-9  seen\n",
            "calls: helper\n",
            "types: Item\n",
            "used by: go (not seen)\n",
            "tests: 2 not run: tests::direct, tests::through",
        ],
    );

    // The agent looks at the caller, and then changes the symbol.
    bed.see(r#"sym("go")"#);
    has(&bed.see("map"), &["used by: go\n"]);
    let out = bed
        .run_as(
            "sym(\"load\") | body | replace(\"1 + helper(i)\")\ntest",
            Mode::Strict,
        )
        .unwrap();
    has(&out, &["test: 2 passed of the tests that reach this code"]);
    let map = bed.see("map");
    has(
        &map,
        &[
            "changed by you",
            "go (not looked at since your change)",
            "tests: 2 passed",
        ],
    );
    bed.see(r#"sym("go")"#);
    has(&bed.see("map"), &["used by: go\n"]);

    // One more change makes the results old, and a person changes the helper.
    bed.good(r#"sym("go") | body | replace("load(&Item(1)) + 0")"#);
    bed.write(
        "src/lib.rs",
        &bed.text("src/lib.rs").replace("i.0\n", "i.0 + 0\n"),
    );
    let map = bed.see("map");
    has(
        &map,
        &[
            "used by: go\n",
            "helper (changed by someone else)",
            "2 not run since the last change",
        ],
    );
    has(
        &bed.see(r#"map("signatures")"#),
        &["src/lib.rs:3-5 helper: pub fn helper(i: &Item) -> u8 (changed by someone else)"],
    );
}

#[test]
fn a_focus_follows_a_rename_and_says_if_it_is_gone() {
    let mut bed = project();
    // The map in the same script has the symbol already.
    has(
        &bed.see("sym(\"load\") | context\nmap"),
        &[
            "load  src/lib.rs:7-9  seen",
            "calls: helper\n",
            "types: Item\n",
            "go (not seen)",
        ],
    );
    bed.good(r#"sym("load") | rename("read")"#);
    has(
        &bed.see("map"),
        &["read  src/lib.rs:7-9  changed by you", "used by: go"],
    );
    bed.session.undo(1).unwrap();
    has(&bed.see("map"), &["load  src/lib.rs:7-9  seen"]);
    bed.write("src/lib.rs", &LIB.replace("fn load(", "fn other("));
    has(&bed.see("map"), &["load  src/lib.rs  GONE"]);
}

#[test]
fn context_does_not_repeat_code() {
    let mut bed = project();
    has(
        &bed.see(r#"sym("load") | context"#),
        &["-- types", "pub struct Item", "pub fn helper"],
    );
    let again = bed.see(r#"sym("load") | context"#);
    has(
        &again,
        &[
            "pub fn load",
            "you saw this code, and it is the same: Item, helper",
        ],
    );
    assert!(!again.contains("pub fn helper"), "{again}");
    has(
        &bed.see(r#"sym("load") | context("all")"#),
        &["pub struct Item", "pub fn helper"],
    );
    bed.write("src/lib.rs", &LIB.replace("i.0\n", "i.0 + 0\n"));
    has(
        &bed.see(r#"sym("load") | context"#),
        &["i.0 + 0", "it is the same: Item."],
    );
}
