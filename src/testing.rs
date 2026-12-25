//! `cargo test` or `ctest` for some tests, and the result.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use crate::check::{run, workspace_of};
use crate::cpp;
use crate::links::Test;
use crate::peek::VARIABLE;

/// More names than this are a run of all tests.
const MAX_NAMES: usize = 200;
pub const MAX_ROWS: usize = 12;

/// What a script wants to test.
#[derive(Debug, Default)]
pub struct Plan {
    pub is_all: bool,
    pub tests: Vec<Test>,
    /// Tests that the script names.
    pub names: Vec<String>,
    /// The search for tests stopped at its limit.
    pub is_cut: bool,
}

#[derive(Debug, Default)]
pub struct Outcome {
    pub passed: BTreeSet<String>,
    /// With the first lines of the output.
    pub failed: BTreeMap<String, String>,
    pub ignored: usize,
}

impl Outcome {
    pub fn add(&mut self, other: Outcome) {
        self.passed.extend(other.passed);
        self.failed.extend(other.failed);
        self.ignored += other.ignored;
        self.passed.retain(|n| !self.failed.contains_key(n));
    }
}

/// The name of a test for its test program: the modules and the function.
pub fn name_of(test: &Test) -> String {
    let has_manifest = |d: &&Path| d.join("Cargo.toml").is_file();
    let root = test.path.ancestors().skip(1).find(has_manifest);
    let rest = root.and_then(|r| test.path.strip_prefix(r).ok());
    let rest = rest.unwrap_or(&test.path).with_extension("");
    let parts: Vec<&str> = rest.iter().filter_map(|p| p.to_str()).collect();
    let modules = match &parts[..] {
        // Each file in these directories is a program. A directory there is one program too.
        ["tests" | "benches" | "examples", _] | ["src", "bin", _] => &[][..],
        ["tests" | "benches" | "examples", _, rest @ ..] | ["src", "bin", _, rest @ ..] => rest,
        ["src", rest @ ..] => rest,
        _ => &[],
    };
    let modules = modules
        .iter()
        .filter(|m| !matches!(**m, "lib" | "main" | "mod"));
    let mut all: Vec<&str> = modules.copied().collect();
    all.push(&test.full);
    all.join("::")
}

/// True if a line of the result is about this test. A test with cases has one line for each.
pub fn is_same(line: &str, name: &str) -> bool {
    let case = line.strip_prefix(name).is_some_and(|r| r.starts_with("::"));
    line == name || case || line.ends_with(&format!("::{name}"))
}

/// What one `cargo test` or `ctest` runs.
#[derive(Debug, Default)]
pub struct Group {
    /// Empty: all tests.
    pub names: Vec<String>,
    /// The options for the test programs. Empty: all programs.
    pub programs: BTreeSet<String>,
    pub is_known: bool,
    /// The directory is a build of CMake.
    pub is_cmake: bool,
}

/// The options that build only the program of this test.
fn program_of(test: &Test) -> Option<Vec<String>> {
    let has_manifest = |d: &&Path| d.join("Cargo.toml").is_file();
    let root = test.path.ancestors().skip(1).find(has_manifest)?;
    let rest = test.path.strip_prefix(root).ok()?.with_extension("");
    let parts: Vec<&str> = rest.iter().filter_map(|p| p.to_str()).collect();
    match &parts[..] {
        ["tests", name, ..] => Some(vec![format!("--test={name}")]),
        ["src", ..] => {
            // A file can be a part of the library and of a program.
            let lib = root
                .join("src/lib.rs")
                .is_file()
                .then(|| "--lib".to_string());
            let bins = ["src/main.rs", "src/bin"]
                .iter()
                .any(|p| root.join(p).exists());
            let all: Vec<String> = lib
                .into_iter()
                .chain(bins.then(|| "--bins".into()))
                .collect();
            (!all.is_empty()).then_some(all)
        }
        _ => None,
    }
}

/// The tests for each Cargo workspace and for each build of CMake.
pub fn by_workspace(
    plan: &Plan,
    changed: &BTreeSet<PathBuf>,
    builds: &BTreeSet<PathBuf>,
) -> BTreeMap<PathBuf, Group> {
    let mut out: BTreeMap<PathBuf, Group> = BTreeMap::new();
    if plan.is_all || !plan.names.is_empty() {
        let names = match plan.is_all {
            true => Vec::new(),
            false => plan.names.clone(),
        };
        let cargo = changed.iter().map(|r| (r, false));
        for (root, is_cmake) in cargo.chain(builds.iter().map(|b| (b, true))) {
            let group = Group {
                names: names.clone(),
                is_cmake,
                ..Group::default()
            };
            out.insert(root.clone(), group);
        }
    }
    if plan.is_all {
        return out;
    }
    for t in &plan.tests {
        let Some(root) = workspace_of(&t.path) else {
            continue;
        };
        let first = !out.contains_key(&root);
        let group = out.entry(root).or_default();
        group.names.push(name_of(t));
        let programs = program_of(t);
        group.is_known = (first || group.is_known) && programs.is_some();
        group.programs.extend(programs.unwrap_or_default());
    }
    out
}

/// Runs these tests, or all if there are no names.
pub fn test(root: &Path, group: &Group, limit: Duration) -> Result<Outcome, String> {
    if group.is_cmake {
        return cpp::test(root, group, limit);
    }
    let mut command = cargo_test(root, group);
    if group.names.len() <= MAX_NAMES {
        command.args(&group.names);
    }
    result_of(&mut command, limit)
}

fn cargo_test(root: &Path, group: &Group) -> Command {
    let mut command = Command::new("cargo");
    command.current_dir(root);
    command.args(["test", "--workspace", "--no-fail-fast"]);
    match group.is_known {
        true => command.args(&group.programs),
        false => command.arg("--tests"),
    };
    command.arg("--");
    command
}

fn result_of(command: &mut Command, limit: Duration) -> Result<Outcome, String> {
    let (ok, out, err) = run(command, limit)?;
    let result = read(&out);
    if !ok && result.failed.is_empty() {
        let lines: Vec<&str> = err.lines().collect();
        let end = lines[lines.len().saturating_sub(15)..].join("\n");
        return Err(format!("cargo test cannot run:\n{end}"));
    }
    Ok(result)
}

/// Runs one test, and returns what its probes wrote.
pub fn alone(root: &Path, test: &Test, limit: Duration) -> Result<(Outcome, String), String> {
    let programs = program_of(test);
    let group = Group {
        names: vec![name_of(test)],
        is_known: programs.is_some(),
        programs: programs.into_iter().flatten().collect(),
        is_cmake: false,
    };
    let file = tempfile::NamedTempFile::new().map_err(|e| format!("no file for `peek`: {e}"))?;
    // Test cases with a macro have a longer name, so the exact name finds none of them.
    for exact in [&["--exact"][..], &[]] {
        let mut command = cargo_test(root, &group);
        command
            .args(&group.names)
            .args(exact)
            .env(VARIABLE, file.path());
        let result = result_of(&mut command, limit)?;
        if !result.passed.is_empty() || !result.failed.is_empty() || exact.is_empty() {
            let text = std::fs::read(file.path()).map_err(|e| e.to_string())?;
            return Ok((result, String::from_utf8_lossy(&text).into_owned()));
        }
    }
    Err("the test did not run".into())
}

fn read(out: &str) -> Outcome {
    let mut result = Outcome::default();
    let mut details: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut open = None;
    for line in out.lines() {
        if let Some((name, state)) = line
            .strip_prefix("test ")
            .and_then(|l| l.rsplit_once(" ... "))
        {
            // `should_panic` tests have more text after the name.
            let name = name.split(" - ").next().unwrap_or(name).to_string();
            match state.split([',', ' ']).next() {
                Some("ok") => drop(result.passed.insert(name)),
                Some("FAILED") => drop(result.failed.insert(name, String::new())),
                _ => result.ignored += 1,
            }
            continue;
        }
        let title = line.strip_prefix("---- ");
        if let Some(name) = title.and_then(|l| l.strip_suffix(" stdout ----")) {
            open = Some(name);
        } else if line == "failures:" || line.starts_with("test result:") {
            open = None;
        } else if let Some(name) = open {
            let is_noise = line.trim().is_empty() || line.starts_with("note: run with");
            if !is_noise {
                details.entry(name).or_default().push(line);
            }
        }
    }
    for (name, lines) in details {
        if let Some(text) = result.failed.get_mut(name) {
            *text = lines[..lines.len().min(MAX_ROWS)].join("\n");
        }
    }
    // A name can be in two test programs. One failure is a failure.
    result.passed.retain(|n| !result.failed.contains_key(n));
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_for_the_test_program() {
        let root = env!("CARGO_MANIFEST_DIR");
        for (path, want) in [
            ("src/lib.rs", "tests::a"),
            ("src/check.rs", "check::tests::a"),
            ("src/deep/mod.rs", "deep::tests::a"),
            ("src/deep/er.rs", "deep::er::tests::a"),
            ("src/bin/tool.rs", "tests::a"),
            ("tests/one.rs", "tests::a"),
            ("tests/it/main.rs", "tests::a"),
            ("tests/it/look.rs", "look::tests::a"),
        ] {
            let test = Test {
                path: Path::new(root).join(path),
                full: "tests::a".into(),
            };
            assert_eq!(name_of(&test), want, "{path}");
        }
        assert!(is_same("look::a", "a") && is_same("a::case_1", "a"));
        assert!(!is_same("a_b", "a") && !is_same("xa", "a"));
    }

    #[test]
    fn results_of_more_programs() {
        let out = "\
running 3 tests
test a ... ok
test b - should panic ... ok
test c ... FAILED

failures:

---- c stdout ----

thread 'c' panicked at src/lib.rs:3:5:
assertion failed: x
note: run with `RUST_BACKTRACE=1`

failures:
    c

test result: FAILED. 2 passed; 1 failed
running 2 tests
test a ... FAILED
test d ... ignored, slow
";
        let r = read(out);
        assert_eq!(r.passed, BTreeSet::from(["b".to_string()]));
        assert_eq!(
            r.failed["c"],
            "thread 'c' panicked at src/lib.rs:3:5:\nassertion failed: x"
        );
        assert!(r.failed.contains_key("a"));
        assert_eq!(r.ignored, 1);
    }
}
