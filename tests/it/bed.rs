use std::fs;
use std::path::PathBuf;

use hcode::commit::Failure;
use hcode::session::{LookParams, Mode, RunParams, Session};
use tempfile::TempDir;

/// A project in a temporary directory, and a session for it.
pub struct Bed {
    pub dir: TempDir,
    pub session: Session,
}

impl Bed {
    pub fn new(files: &[(&str, &str)]) -> Bed {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            put(dir.path().join(name), text);
        }
        let session = Session::new(dir.path(), &[dir.path().into()], false).unwrap();
        Bed { dir, session }
    }

    /// The files, and a `Cargo.toml` for a library.
    pub fn cargo(files: &[(&str, &str)]) -> Bed {
        let bed = Bed::new(files);
        bed.write(
            "Cargo.toml",
            "[package]\nname = \"t\"\nversion = \"0.1.0\"\nedition = \"2024\"\n",
        );
        bed.write(".gitignore", "/target\n");
        bed
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    pub fn write(&self, name: &str, text: &str) {
        put(self.path(name), text);
    }

    pub fn text(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap()
    }

    pub fn look(&mut self, script: &str) -> Result<String, String> {
        self.session.look(&LookParams {
            script: script.into(),
            budget: None,
        })
    }

    pub fn see(&mut self, script: &str) -> String {
        self.look(script).unwrap()
    }

    /// Without the compiler.
    pub fn run(&mut self, script: &str) -> Result<String, Failure> {
        self.run_as(script, Mode::Off)
    }

    pub fn run_as(&mut self, script: &str, check: Mode) -> Result<String, Failure> {
        self.session.run(&RunParams {
            script: script.into(),
            check,
            ..RunParams::default()
        })
    }

    pub fn good(&mut self, script: &str) -> String {
        self.run(script).unwrap()
    }

    pub fn rejected(&mut self, script: &str) -> String {
        reason(self.run(script))
    }
}

pub fn put(path: PathBuf, text: &str) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
}

pub fn reason(result: Result<String, Failure>) -> String {
    match result {
        Err(Failure::Rejected(e)) => e,
        other => panic!("not rejected: {other:?}"),
    }
}

#[track_caller]
pub fn has(text: &str, parts: &[&str]) {
    for part in parts {
        assert!(text.contains(part), "`{part}` is not in:\n{text}");
    }
}
