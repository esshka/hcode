//! All or nothing, exact bytes, dry runs, undo, and the work of others.

use std::fs;
use std::path::Path;
use std::sync::Arc;

use anchor_mcp::doc::Doc;
use anchor_mcp::store::Workspace;
use hcode::commit::{Failure, FileChange, History, State, Transaction, commit};
use hcode::session::RunParams;

use crate::bed::{Bed, has, reason};

const TWO: &str = "fn load() {\n    1;\n}\n\nfn save() {\n    2;\n}\n";

#[test]
fn an_error_in_a_later_statement_writes_nothing() {
    let mut bed = Bed::new(&[("a.rs", TWO)]);
    let script = "sym(\"load\") | delete\nfile(\"b.rs\") | create(\"\")\nsym(\"gone\") | delete";
    let e = bed.run(script).unwrap_err();
    has(
        &e.to_string(),
        &["REJECTED: nothing written", "statement 3, line 3:1"],
    );
    assert_eq!(bed.text("a.rs"), TWO);
    assert!(!bed.path("b.rs").exists());
}

fn state(text: &str, path: &Path) -> Option<State> {
    let doc = Arc::new(Doc::new(text.into(), path));
    Some(State { doc, mode: None })
}

fn change(ws: &Workspace, name: &str, old: Option<&str>, new: Option<&str>) -> FileChange {
    let path = ws.cwd.join(name);
    FileChange {
        old: old.and_then(|t| state(t, &path)),
        new: new.and_then(|t| state(t, &path)),
        from: None,
        path,
    }
}

#[test]
#[cfg(unix)]
fn a_failed_write_takes_back_the_earlier_files() {
    use std::os::unix::fs::PermissionsExt;
    let bed = Bed::new(&[("a.txt", "a"), ("locked/b.txt", "b"), ("c.txt", "c")]);
    let ws = Workspace::new(bed.dir.path(), &[]).unwrap();
    let mode = |m| fs::set_permissions(bed.path("locked"), fs::Permissions::from_mode(m)).unwrap();
    mode(0o555);
    let t = Transaction {
        files: vec![
            change(&ws, "a.txt", Some("a"), Some("A")),
            change(&ws, "c.txt", Some("c"), None),
            change(&ws, "locked/b.txt", Some("b"), Some("B")),
            change(&ws, "new.txt", None, Some("n")),
        ],
    };
    let result = commit(&ws, &t);
    mode(0o755);
    let e = result.unwrap_err();
    assert!(
        matches!(&e, Failure::Rejected(e) if e.contains("locked/b.txt")),
        "{e}"
    );
    assert_eq!(
        (
            bed.text("a.txt"),
            bed.text("locked/b.txt"),
            bed.text("c.txt")
        ),
        ("a".into(), "b".into(), "c".into())
    );
    assert!(!bed.path("new.txt").exists());
}

#[test]
fn a_change_during_the_script_is_an_error() {
    let bed = Bed::new(&[("a.txt", "person"), ("b.txt", "b")]);
    let ws = Workspace::new(bed.dir.path(), &[]).unwrap();
    for t in [
        vec![
            change(&ws, "b.txt", Some("b"), Some("B")),
            change(&ws, "a.txt", Some("old"), Some("new")),
        ],
        vec![
            change(&ws, "b.txt", Some("b"), None),
            change(&ws, "a.txt", None, Some("new")),
        ],
        vec![change(&ws, "a.txt", Some("old"), None)],
        vec![change(&ws, "gone.txt", Some("old"), Some("new"))],
    ] {
        let e = commit(&ws, &Transaction { files: t }).unwrap_err();
        assert!(
            matches!(&e, Failure::Rejected(e) if e.contains("a different program")),
            "{e}"
        );
        assert_eq!(
            (bed.text("a.txt"), bed.text("b.txt")),
            ("person".into(), "b".into())
        );
    }
}

#[test]
fn other_bytes_stay() {
    let old = "\u{feff}one\r\ntwo\nthree\r\nfour";
    let mut bed = Bed::new(&[("a.txt", old)]);
    bed.good(r#"find("two") | replace("2")"#);
    assert_eq!(bed.text("a.txt"), old.replace("two", "2"));
    bed.good(r#"find("four") | line | replace("4\n5")"#);
    assert_eq!(bed.text("a.txt"), "\u{feff}one\r\n2\nthree\r\n4\r\n5");
}

/// Commits and undos of random texts give exactly these bytes.
#[test]
fn random_commits_are_exact() {
    const THREADS: u64 = 8;
    const COMMITS: usize = 20_000 / THREADS as usize;
    let start = std::time::Instant::now();
    let work = |seed: u64| {
        let dir = tempfile::tempdir().unwrap();
        let ws = Workspace::new(dir.path(), &[]).unwrap();
        let path = ws.cwd.join("a.txt");
        let mut seed = 0x9e37_79b9_7f4a_7c15 ^ (seed + 1);
        let mut random = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let long = "x".repeat(1500);
        let parts = ["", "a", "  é", "}", &long, "\n", "\r\n", "\n", "\r\n", "\r"];
        let mut text = || {
            let start = ["", "\u{feff}"][random(2)].to_string();
            (0..random(12)).fold(start, |t, _| t + parts[random(parts.len())])
        };
        let mut old = text();
        fs::write(&path, &old).unwrap();
        for i in 0..COMMITS {
            // A busy disk can need minutes for all of them. This many are always done.
            if i >= COMMITS / 10 && start.elapsed().as_secs() >= 30 {
                break;
            }
            let new = text();
            let files = vec![change(&ws, "a.txt", Some(&old), Some(&new))];
            let t = Transaction { files };
            commit(&ws, &t).unwrap();
            assert_eq!(fs::read(&path).unwrap(), new.as_bytes());
            let mut history = History::default();
            history.push(t.clone(), 1);
            history.undo(&ws, 1).unwrap();
            assert_eq!(fs::read(&path).unwrap(), old.as_bytes());
            commit(&ws, &t).unwrap();
            old = new;
        }
    };
    std::thread::scope(|s| {
        for i in 0..THREADS {
            s.spawn(move || work(i));
        }
    });
}

#[test]
fn a_syntax_error_is_rejected_at_the_end_only() {
    let mut bed = Bed::new(&[
        ("a.rs", TWO),
        ("bad.rs", "fn a( {}\n\nfn b() {\n    1;\n}\n"),
    ]);
    let e = bed.rejected(r#"sym("load") | body | replace("if x {")"#);
    has(&e, &["a.rs: new syntax error: line"]);
    has(
        &bed.rejected(r#"file("n.rs") | create("fn (")"#),
        &["n.rs: new syntax error"],
    );
    assert_eq!(bed.text("a.rs"), TWO);
    // The first statement removes a brace, and the second one adds it again.
    let script = r#"
file("a.rs") | find("1;\n}") | replace("1;")
file("a.rs") | find("1;") | after("}")
"#;
    assert!(bed.good(script).starts_with("no change"));
    assert_eq!(bed.text("a.rs"), TWO);
    // An old error in a different place.
    bed.good(r#"file("bad.rs") | find("1;") | replace("2;")"#);
}

#[test]
fn a_dry_run_shows_the_difference() {
    let mut bed = Bed::new(&[("a.rs", TWO)]);
    let p = RunParams {
        script: "sym(\"load\") | body | replace(\"9;\")\nfile(\"b.rs\") | create(\"fn b() {}\\n\")"
            .into(),
        dry_run: true,
        ..RunParams::default()
    };
    let out = bed.session.run(&p).unwrap();
    has(
        &out,
        &[
            "nothing written",
            "a.rs\n-2|    1;\n+2|    9;",
            "b.rs: created\n+1|fn b() {}",
        ],
    );
    assert_eq!(bed.text("a.rs"), TWO);
    assert!(!bed.path("b.rs").exists());
    has(
        &bed.session.undo(1).unwrap_err().to_string(),
        &["nothing to undo"],
    );
}

#[test]
fn undo_takes_back_files_and_permissions() {
    let mut bed = Bed::new(&[("a.rs", TWO), ("b.txt", "foo"), ("run.sh", "foo\n")]);
    #[cfg(unix)]
    let mode = |bed: &Bed| {
        std::os::unix::fs::PermissionsExt::mode(
            &fs::metadata(bed.path("run.sh")).unwrap().permissions(),
        )
    };
    #[cfg(unix)]
    fs::set_permissions(
        bed.path("run.sh"),
        std::os::unix::fs::PermissionsExt::from_mode(0o750),
    )
    .unwrap();
    #[cfg(unix)]
    let before = mode(&bed);
    bed.good("find(\"foo\") | all | replace(\"bar\")\nsym(\"load\") | delete\nfile(\"d/n.rs\") | create(\"\")");
    bed.good(r#"file("run.sh") | delete"#);
    assert!(!bed.path("run.sh").exists());
    has(
        &bed.session.undo(1).unwrap(),
        &["undone", "run.sh: created"],
    );
    assert_eq!(bed.text("run.sh"), "bar\n");
    #[cfg(unix)]
    assert_eq!(mode(&bed), before);
    bed.good(r#"file("run.sh") | delete"#);
    has(
        &bed.session.undo(3).unwrap_err().to_string(),
        &["from 1 to 2"],
    );
    let out = bed.session.undo(2).unwrap();
    has(&out, &["a.rs", "b.txt", "run.sh", "d/n.rs: removed"]);
    assert_eq!(
        (bed.text("a.rs"), bed.text("b.txt"), bed.text("run.sh")),
        (TWO.into(), "foo".into(), "foo\n".into())
    );
    assert!(!bed.path("d/n.rs").exists());
    #[cfg(unix)]
    assert_eq!(mode(&bed), before);
    has(
        &bed.session.undo(1).unwrap_err().to_string(),
        &["nothing to undo"],
    );
}

#[test]
fn undo_keeps_the_work_of_others() {
    let mut bed = Bed::new(&[("a.txt", "foo"), ("b.txt", "foo")]);
    bed.good(r#"find("foo") | all | replace("bar")"#);
    bed.write("a.txt", "person");
    has(&reason(bed.session.undo(1)), &["a.txt"]);
    assert_eq!(
        (bed.text("a.txt"), bed.text("b.txt")),
        ("person".into(), "bar".into())
    );
    // Between two transactions.
    bed.good(r#"find("person") | replace("both")"#);
    has(&reason(bed.session.undo(2)), &["a.txt"]);
    assert_eq!(bed.text("a.txt"), "both");
}

#[test]
fn the_history_has_100_scripts() {
    let mut bed = Bed::new(&[("a.txt", "0")]);
    for i in 0..101 {
        bed.good(&format!("find(\"{i}\") | replace(\"{}\")", i + 1));
    }
    has(
        &bed.session.undo(101).unwrap_err().to_string(),
        &["from 1 to 100"],
    );
    bed.session.undo(100).unwrap();
    assert_eq!(bed.text("a.txt"), "1");
}

#[test]
fn code_that_others_changed_is_shown_first() {
    let mut bed = Bed::new(&[("a.rs", TWO)]);
    bed.see(r#"sym("load")"#);
    bed.write("a.rs", &TWO.replace("1;", "person;"));
    let script = r#"sym("load") | body | replace("agent;")"#;
    has(
        &bed.rejected(script),
        &["`load` changed after you saw it", "2|    person;"],
    );
    has(&bed.text("a.rs"), &["person;"]);
    // Now the agent saw it.
    bed.good(script);
    has(&bed.text("a.rs"), &["agent;"]);

    // A different symbol changed, and also a view of a different symbol does not help.
    bed.write("a.rs", &bed.text("a.rs").replace("2;", "person;"));
    bed.good(r#"sym("load") | body | replace("again;")"#);
    has(&bed.text("a.rs"), &["again;", "person;"]);
    bed.write("a.rs", &bed.text("a.rs").replace("again;", "other;"));
    bed.see(r#"sym("save")"#);
    has(&bed.rejected(r#"sym("load") | delete"#), &["other;"]);
}

#[test]
fn code_that_was_not_shown_is_in_the_answer() {
    let mut bed = Bed::new(&[("a.rs", TWO)]);
    has(
        &bed.good(r#"sym("load") | delete"#),
        &["load: 3 lines replaced or removed, not shown before"],
    );
    bed.see(r#"file("a.rs")"#);
    let out = bed.good(r#"sym("save") | body | replace("3;")"#);
    assert_eq!(out, "a.rs: 3 save\ncheck: off");
}

#[test]
fn many_places_of_one_file_are_cut() {
    let text: String = (0..20).map(|_| "foo\nx\n").collect();
    let mut bed = Bed::new(&[("a.txt", &text)]);
    has(
        &bed.good(r#"find("foo") | all | replace("bar")"#),
        &["a.txt: 1, 3, 5,", "23 and 8 more"],
    );
}

#[test]
fn the_agent_knows_its_own_changes() {
    let mut bed = Bed::new(&[("a.rs", TWO)]);
    // The code is shown before, between, and after the changes.
    let script = "\
sym(\"load\")
sym(\"load\") | body | replace(\"10;\")
sym(\"load\")
sym(\"load\") | body | replace(\"11;\")
sym(\"save\") | sub(\"2\", \"3\")";
    bed.good(script);
    let out = bed.good(r#"sym("load") | body | replace("12;")"#);
    assert_eq!(out, "a.rs: 2 load\ncheck: off");
    bed.session.undo(2).unwrap();
    assert_eq!(bed.good(r#"sym("load") | delete"#).lines().count(), 2);
}
