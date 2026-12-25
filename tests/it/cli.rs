//! The commands and their exit codes.

use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

use crate::bed::{Bed, has};

pub const HCODE: &str = env!("CARGO_BIN_EXE_hcode");

fn hcode(dir: &Path, args: &[&str], input: &str) -> Output {
    run(Command::new(HCODE).args(args).current_dir(dir), input)
}

fn run(command: &mut Command, input: &str) -> Output {
    let io = || Stdio::piped();
    let mut child = command
        .stdin(io())
        .stdout(io())
        .stderr(io())
        .spawn()
        .unwrap();
    // A wrong option ends the program before it reads.
    let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
    child.wait_with_output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn look_at_this_repository() {
    let here = Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = hcode(here, &["look"], r#"sym("src/script.rs::parse")"#);
    has(
        &text(&out.stdout),
        &[
            "# parse",
            "pub fn parse(text: &str, commands: &mut Commands)",
        ],
    );
    let bed = Bed::new(&[("s.hc", r#"file("s.hc") | count"#)]);
    let out = hcode(bed.dir.path(), &["look", "s.hc"], "");
    assert_eq!(text(&out.stdout), "1 places in 1 files\n");
    let out = hcode(bed.dir.path(), &["look"], r#"file("s.hc") | delete"#);
    assert_eq!(out.status.code(), Some(1));
    has(&text(&out.stderr), &["use `run`"]);
    assert!(bed.path("s.hc").exists());
}

#[test]
fn run_and_exit_codes() {
    let bed = Bed::new(&[("a.txt", "foo\n")]);
    let dir = bed.dir.path();
    let change = r#"find("foo") | replace("bar")"#;
    let out = hcode(dir, &["run", "--dry-run"], change);
    has(&text(&out.stdout), &["-1|foo\n+1|bar"]);
    assert_eq!(bed.text("a.txt"), "foo\n");
    let out = hcode(dir, &["run"], change);
    assert_eq!(
        (out.status.code(), text(&out.stdout)),
        (
            Some(0),
            "a.txt: 1\ncheck: none, no Rust code of a Cargo project changed\n".into()
        )
    );
    let out = hcode(dir, &["run"], change);
    assert_eq!(out.status.code(), Some(1));
    has(&text(&out.stderr), &["REJECTED: nothing written"]);
    assert_eq!(
        hcode(dir, &["run", "--check", "maybe"], change)
            .status
            .code(),
        Some(2)
    );
    has(&text(&hcode(dir, &["spec"], "").stdout), &["# hcode-pipe"]);
}

/// The check fails, and the directory is then closed, so the old file cannot come back.
#[test]
#[cfg(unix)]
fn failed_has_its_own_exit_code() {
    let bed = Bed::cargo(&[("src/lib.rs", "pub fn a() {}\n")]);
    let src = bed.path("src");
    bed.write("build.rs", &format!("use std::os::unix::fs::PermissionsExt;\nfn main() {{\n    std::fs::set_permissions({src:?}, std::fs::Permissions::from_mode(0o555)).unwrap();\n}}\n"));
    let out = hcode(
        bed.dir.path(),
        &["run"],
        r#"sym("a") | body | replace("1u8.b();")"#,
    );
    std::fs::set_permissions(&src, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let e = text(&out.stderr);
    assert_eq!(out.status.code(), Some(3), "{e}");
    assert!(e.starts_with("FAILED"), "{e}");
    has(&e, &["src/lib.rs"]);
}

#[test]
fn no_language_server() {
    let bed = Bed::cargo(&[("src/lib.rs", "pub fn a() {}\n")]);
    let mut command = Command::new(HCODE);
    command
        .arg("run")
        .current_dir(bed.dir.path())
        .env("PATH", bed.dir.path());
    let out = run(&mut command, r#"sym("a") | rename("b")"#);
    assert_eq!(out.status.code(), Some(1));
    has(&text(&out.stderr), &["rustup component add rust-analyzer"]);
    assert_eq!(bed.text("src/lib.rs"), "pub fn a() {}\n");
}
