//! Corrections of a script that wrote nothing.

use hcode::session::RunParams;

use crate::bed::{Bed, has};

fn two() -> Bed {
    Bed::new(&[("a.rs", "fn load() {\n    1;\n}\n\nfn save() {\n    2;\n}\n")])
}

#[test]
fn a_correction_runs_the_full_script() {
    let mut bed = two();
    let script = "sym(\"load\") | body | replace(\"10;\")\nsym(\"sav\") | body | replacee(\"20;\")";
    has(&bed.rejected(script), &["replacee"]);
    // This correction is not sufficient, and it stays.
    has(
        &bed.rejected(r#"again("replacee", "replace")"#),
        &["no symbol `sav`"],
    );
    has(&bed.see("sym(\"save\")"), &["2;"]);
    has(
        &bed.rejected(r#"again("zzz", "")"#),
        &["is not in the kept script"],
    );
    has(
        &bed.good(r#"again("\"sav\"", "\"save\"")"#),
        &["a.rs: 2 load, 6 save"],
    );
    assert_eq!(
        bed.text("a.rs"),
        "fn load() {\n    10;\n}\n\nfn save() {\n    20;\n}\n"
    );
    // A change cannot happen two times.
    has(&bed.rejected("again"), &["no script to run again"]);
}

#[test]
fn again_after_a_dry_run_and_after_new_code() {
    let mut bed = two();
    let p = RunParams {
        script: "sym(\"load\") | delete".into(),
        dry_run: true,
        ..RunParams::default()
    };
    bed.session.run(&p).unwrap();
    // The guard and all other checks see the kept text, not `again`.
    let out = bed.good("again");
    assert!(out.starts_with("a.rs: ") && !out.contains("guard"), "{out}");

    bed.see("sym(\"save\")");
    bed.write("a.rs", "fn save() {\n    person;\n}\n");
    has(
        &bed.rejected("sym(\"save\") | body | replace(\"3;\")"),
        &["changed after you saw it"],
    );
    bed.good("again");
    has(&bed.text("a.rs"), &["    3;\n"]);
}

#[test]
fn again_is_for_run_only() {
    let mut bed = two();
    has(&bed.look("again").unwrap_err(), &["for `run` only"]);
    has(&bed.rejected("again"), &["no script to run again"]);
}
