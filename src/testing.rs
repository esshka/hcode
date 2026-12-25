//! `cargo test` or `ctest` for some tests, and the result.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::LazyLock;
use std::time::Duration;

use regex::Regex;

use crate::check::{run, workspace_of};
use crate::cpp;
use crate::links::Test;
use crate::peek::VARIABLE;

/// More names than this are a run of all tests.
const MAX_NAMES: usize = 200;
pub const MAX_ROWS: usize = 12;
const NO_START: &str = "cargo test cannot run";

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
#[derive(Debug, Default, Clone)]
pub struct Group {
    /// Empty: all tests.
    pub names: Vec<String>,
    /// The options for the test programs. Empty: all programs.
    pub programs: BTreeSet<String>,
    pub is_known: bool,
    /// The packages of these programs.
    pub packages: BTreeSet<String>,
    /// Stop after the first program with a test that fails.
    pub is_quick: bool,
    /// The directory is a build of CMake.
    pub is_cmake: bool,
}

impl Group {
    /// True if a broken test can stop programs that did not run.
    pub fn has_more(&self) -> bool {
        let is_one = self.is_known && self.packages.len() == 1 && self.programs.len() == 1;
        !self.is_cmake && (!is_one || self.programs.contains("--bins"))
    }
}

/// The package of this test, and the options that build only its program. A build of the other
/// packages would link the tests of each one that uses the changed code.
fn program_of(test: &Test) -> Option<(String, Vec<String>)> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        let pattern = r#"(?ms)^\[package\]\s*$.*?^name\s*=\s*["']([^"']+)["']"#;
        Regex::new(pattern).expect("a valid pattern")
    });
    let has_manifest = |d: &&Path| d.join("Cargo.toml").is_file();
    let root = test.path.ancestors().skip(1).find(has_manifest)?;
    let manifest = std::fs::read_to_string(root.join("Cargo.toml")).ok()?;
    let package = NAME.captures(&manifest)?[1].to_string();
    let rest = test.path.strip_prefix(root).ok()?.with_extension("");
    let parts: Vec<&str> = rest.iter().filter_map(|p| p.to_str()).collect();
    let programs = match &parts[..] {
        ["tests", name, ..] => vec![format!("--test={name}")],
        ["src", module, ..] => {
            let lib = root.join("src/lib.rs");
            let bins = bins(root);
            // A file can be a part of the library and of a program.
            let in_lib = lib.is_file() && has_module(&lib, module);
            let in_bins = bins.iter().any(|b| has_module(b, module));
            let is_unknown = !in_lib && !in_bins;
            let lib = (lib.is_file() && (in_lib || is_unknown)).then(|| "--lib".to_string());
            let bins = (!bins.is_empty() && (in_bins || is_unknown)).then(|| "--bins".to_string());
            lib.into_iter().chain(bins).collect()
        }
        _ => return None,
    };
    (!programs.is_empty()).then_some((package, programs))
}

/// The first files of the programs in a package, and the other files in `src/bin`.
fn bins(root: &Path) -> Vec<PathBuf> {
    let list = |d: PathBuf| std::fs::read_dir(d).into_iter().flatten().flatten();
    let below = list(root.join("src/bin")).flat_map(|e| {
        let inside = list(e.path()).map(|e| e.path());
        std::iter::once(e.path()).chain(inside)
    });
    let all = std::iter::once(root.join("src/main.rs")).chain(below);
    all.filter(|p| p.is_file()).collect()
}

/// True if the crate that starts with this file can have the module `src/{module}`.
fn has_module(first: &Path, module: &str) -> bool {
    let is_first = first.file_stem().is_some_and(|s| s == module);
    let is_bin = module == "bin" && !first.ends_with("src/lib.rs");
    let text = std::fs::read_to_string(first).unwrap_or_default();
    // These can name each file.
    let is_open = text.contains("#[path") || text.contains("include!");
    let mut words = text.split(|c: char| !c.is_alphanumeric() && c != '_');
    let mut last = "";
    let is_named = words.any(|w| std::mem::replace(&mut last, w) == "mod" && w == module);
    is_first || is_bin || is_open || is_named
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
        let program = program_of(t);
        group.is_known = (first || group.is_known) && program.is_some();
        if let Some((package, programs)) = program {
            group.packages.insert(package);
            group.programs.extend(programs);
        }
    }
    out
}

/// Runs these tests, or all if there are no names.
pub fn test(root: &Path, group: &Group, limit: Duration) -> Result<Outcome, String> {
    if group.is_cmake {
        return cpp::test(root, group, limit);
    }
    let names = match group.names.len() <= MAX_NAMES {
        true => &group.names[..],
        false => &[],
    };
    cargo_test(root, group, limit, |c| {
        c.args(names);
    })
}

fn cargo_test(
    root: &Path,
    group: &Group,
    limit: Duration,
    more: impl Fn(&mut Command),
) -> Result<Outcome, String> {
    let start = |is_all: bool| {
        let mut command = Command::new("cargo");
        command.current_dir(root).arg("test");
        match is_all {
            true => drop(command.arg("--workspace")),
            false => drop(command.args(group.packages.iter().flat_map(|p| ["-p", p]))),
        }
        if !group.is_quick {
            command.arg("--no-fail-fast");
        }
        match group.is_known {
            true => command.args(&group.programs),
            false => command.arg("--tests"),
        };
        command.arg("--");
        more(&mut command);
        result_of(&mut command, limit)
    };
    match start(!group.is_known) {
        // A package can need a feature that only a different package turns on.
        Err(e) if group.is_known && e.starts_with(NO_START) => start(true),
        result => result,
    }
}

fn result_of(command: &mut Command, limit: Duration) -> Result<Outcome, String> {
    let (ok, out, err) = run(command, limit)?;
    let result = read(&out);
    if !ok && result.failed.is_empty() {
        let lines: Vec<&str> = err.lines().collect();
        let end = lines[lines.len().saturating_sub(15)..].join("\n");
        return Err(format!("{NO_START}:\n{end}"));
    }
    Ok(result)
}

/// Runs one test, and returns what its probes wrote.
pub fn alone(root: &Path, test: &Test, limit: Duration) -> Result<(Outcome, String), String> {
    let program = program_of(test);
    let is_known = program.is_some();
    let (package, programs) = program.unzip();
    let group = Group {
        names: vec![name_of(test)],
        is_known,
        packages: package.into_iter().collect(),
        programs: programs.into_iter().flatten().collect(),
        ..Group::default()
    };
    let file = tempfile::NamedTempFile::new().map_err(|e| format!("no file for `peek`: {e}"))?;
    // Test cases with a macro have a longer name, so the exact name finds none of them.
    for exact in [&["--exact"][..], &[]] {
        let result = cargo_test(root, &group, limit, |c| {
            c.args(&group.names).args(exact).env(VARIABLE, file.path());
        })?;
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
    fn programs_of_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        let programs = |name: &str| {
            let test = Test {
                path: dir.path().join(name),
                full: "a".into(),
            };
            let (package, programs) = program_of(&test).unwrap();
            assert_eq!(package, "pack");
            programs.join(" ")
        };
        write(
            "Cargo.toml",
            "[package]\nversion = \"1.0.0\"\nname = \"pack\"\n\n[lib]\nname = \"other\"\n",
        );
        write("src/lib.rs", "pub mod only_lib;\nmod both;\n");
        write(
            "src/main.rs",
            "use other::only_lib;\nmod both;\nmod only_bin;\n",
        );
        for (path, want) in [
            ("src/lib.rs", "--lib"),
            ("src/main.rs", "--bins"),
            ("src/bin/tool.rs", "--bins"),
            ("src/only_lib.rs", "--lib"),
            ("src/only_lib/deep.rs", "--lib"),
            ("src/only_bin.rs", "--bins"),
            ("src/both.rs", "--lib --bins"),
            ("src/nobody.rs", "--lib --bins"),
            ("tests/it/deep.rs", "--test=it"),
        ] {
            assert_eq!(programs(path), want, "{path}");
        }
        write(
            "src/bin/tool/main.rs",
            "#[path = \"../../only_lib.rs\"]\nmod x;\n",
        );
        assert_eq!(programs("src/only_lib.rs"), "--lib --bins");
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
