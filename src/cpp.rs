//! The check of C++ and its tests: the compile commands of CMake, the compiler, and `ctest`.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anchor_mcp::doc::Doc;
use anchor_mcp::lang::Lang;
use ignore::WalkBuilder;
use regex::Regex;
use serde_json::Value;

use crate::check::{CompileError, run};
use crate::commit::Transaction;
use crate::peek::VARIABLE;
use crate::testing::{Group, MAX_ROWS, Outcome};

const DATABASE: &str = "compile_commands.json";
/// The start of the name of `peek.h` in the code.
pub const HELPER: &str = "hcode_peek_";
pub const NO_DATABASE: &str = "there is no compile_commands.json. To make it: cmake -S . -B build -DCMAKE_EXPORT_COMPILE_COMMANDS=ON";

pub fn is_cpp(path: &Path) -> bool {
    Lang::from_path(path) == Some(Lang::Cpp)
}

/// `type`, `value`, or `container`, for the declaration at these bytes.
pub fn kind(doc: &Doc, span: &Range<usize>) -> &'static str {
    let root = doc.parsed().map(|p| p.root());
    let mut node = root.and_then(|r| r.descendant_for_byte_range(span.start, span.start + 1));
    // The span can have a `;` that is not in the node.
    while let Some(up) = node.and_then(|n| n.parent()) {
        if up.start_byte() != span.start || up.end_byte() > span.end {
            break;
        }
        node = Some(up);
    }
    while let Some(n) = node {
        let ty = n.child_by_field_name("type");
        return match n.kind() {
            "template_declaration" => {
                let mut cursor = n.walk();
                node = n.named_children(&mut cursor).last();
                continue;
            }
            "namespace_definition" | "linkage_specification" => "container",
            "class_specifier" | "struct_specifier" | "union_specifier" | "enum_specifier"
            | "alias_declaration" | "concept_definition" | "type_definition" => "type",
            // `enum Kind { A } kind;`
            _ if ty.is_some_and(|t| t.child_by_field_name("body").is_some()) => "type",
            _ => "value",
        };
    }
    "value"
}
/// The directory of the project and its database, in the places where `clangd` looks too.
pub fn database(path: &Path) -> Option<(PathBuf, PathBuf)> {
    path.ancestors().skip(1).find_map(|d| {
        let all = [d.join(DATABASE), d.join("build").join(DATABASE)];
        let found = all.into_iter().find_map(|p| p.canonicalize().ok())?;
        Some((d.to_path_buf(), found))
    })
}

/// The CMake builds of the changed files.
pub fn builds(t: &Transaction) -> BTreeSet<PathBuf> {
    let files = t.files.iter().map(|f| f.path.as_path());
    let is_part = |p: &&Path| is_cpp(p) || p.ends_with("CMakeLists.txt");
    files.filter(is_part).filter_map(build_of).collect()
}

pub fn build_of(path: &Path) -> Option<PathBuf> {
    let build = database(path)?.1.parent()?.to_path_buf();
    build.join("CMakeCache.txt").is_file().then_some(build)
}

#[derive(Debug, Clone)]
struct Unit {
    file: PathBuf,
    dir: PathBuf,
    command: String,
}

/// What the compiler must read after a change.
#[derive(Debug, Default)]
pub struct Units {
    all: Vec<Unit>,
    /// The changed files that no check sees, with the reason.
    pub notes: Vec<String>,
}

impl Units {
    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// The changed files, and all files that include them. The files of the transaction must be on
/// the disk.
pub fn units(t: &Transaction, show: impl Fn(&Path) -> String) -> Result<Units, String> {
    let mut out = Units::default();
    let mut projects: BTreeMap<(PathBuf, PathBuf), Vec<&Path>> = BTreeMap::new();
    for f in t.files.iter().filter(|f| is_cpp(&f.path)) {
        match database(&f.path) {
            Some(p) => projects.entry(p).or_default().push(&f.path),
            None => out.notes.push(format!(
                "check: none for {}, because {NO_DATABASE}",
                show(&f.path)
            )),
        }
    }
    for ((root, database), changed) in projects {
        let all = commands(&database)?;
        let includes = includes(&root);
        let mut wanted: HashSet<PathBuf> = HashSet::new();
        for path in changed {
            let reached = users(&includes, path);
            if path.exists() && !all.iter().any(|u| reached.contains(&u.file)) {
                let name = show(path);
                out.notes.push(format!(
                    "check: none for {name}, because no command in {DATABASE} compiles it"
                ));
            }
            wanted.extend(reached);
        }
        out.all
            .extend(all.into_iter().filter(|u| wanted.contains(&u.file)));
    }
    Ok(out)
}

fn commands(database: &Path) -> Result<Vec<Unit>, String> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", database.display());
    let text = std::fs::read_to_string(database).map_err(|e| bad(&e))?;
    let all: Vec<Value> = serde_json::from_str(&text).map_err(|e| bad(&e))?;
    let unit = |v: &Value| {
        let dir = PathBuf::from(v["directory"].as_str()?);
        let file = dir.join(v["file"].as_str()?);
        let command = match v["command"].as_str() {
            Some(c) => c.to_string(),
            None => {
                let quoted = |a: &Value| Some(format!("'{}'", a.as_str()?.replace('\'', r"'\''")));
                let all: Option<Vec<_>> = v["arguments"].as_array()?.iter().map(quoted).collect();
                all?.join(" ")
            }
        };
        Some(Unit {
            file: file.canonicalize().unwrap_or(file),
            dir,
            command,
        })
    };
    let units: Option<Vec<Unit>> = all.iter().map(unit).collect();
    units.ok_or_else(|| bad(&"an entry without a file or a command"))
}

/// True if a command compiles this file itself.
pub fn is_compiled(database: &Path, path: &Path) -> Result<bool, String> {
    Ok(commands(database)?.iter().any(|u| u.file == path))
}

/// The C++ files below this directory.
pub fn sources(root: &Path) -> impl Iterator<Item = PathBuf> {
    let files = WalkBuilder::new(root).build().filter_map(Result::ok);
    files.map(|f| f.into_path()).filter(|p| is_cpp(p))
}
/// Each file of the project, with the names of the files that it includes.
pub fn includes(root: &Path) -> Vec<(PathBuf, Vec<String>)> {
    static INCLUDE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?m)^[ \t]*#[ \t]*include[ \t]*["<]([^">\n]+)[">]"#).expect("a valid pattern")
    });
    sources(root)
        .filter_map(|path| {
            let bytes = std::fs::read(&path).ok()?;
            let text = String::from_utf8_lossy(&bytes);
            let names = INCLUDE.captures_iter(&text);
            let names = names.map(|c| c[1].rsplit('/').next().unwrap_or_default().to_string());
            let names = names.collect();
            Some((path, names))
        })
        .collect()
}

/// The file and all files that include it, also through others. Only the last part of a path
/// counts, so there can be too many files, but not too few.
pub fn users(includes: &[(PathBuf, Vec<String>)], path: &Path) -> HashSet<PathBuf> {
    let name = |p: &Path| p.file_name().map(|n| n.to_string_lossy().into_owned());
    let mut out = HashSet::from([path.to_path_buf()]);
    let mut queue: Vec<String> = name(path).into_iter().collect();
    while let Some(next) = queue.pop() {
        for (file, names) in includes {
            if names.contains(&next) && out.insert(file.clone()) {
                queue.extend(name(file));
            }
        }
    }
    out
}

/// The errors of these files, and the files that have them. The compiler writes nothing.
///
/// Only these files matter for the old state. The compiler reads each file alone, so an error in
/// one of them never hides an error in a different one.
pub fn check(units: &Units, limit: Duration) -> Result<(Vec<CompileError>, Units), String> {
    // A script can add a file, so the old state does not have it.
    let all: Vec<&Unit> = units.all.iter().filter(|u| u.file.is_file()).collect();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs().min(all.len()) {
            s.spawn(|| {
                while let Some(unit) = all.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let result = compile(unit, limit).map(|e| (e, Unit::clone(unit)));
                    results.lock().expect("no panic").push(result);
                }
            });
        }
    });
    let results = results.into_inner().expect("no panic");
    let results: Vec<(Vec<CompileError>, Unit)> = results.into_iter().collect::<Result<_, _>>()?;
    let bad = results.into_iter().filter(|(errors, _)| !errors.is_empty());
    let (errors, all): (Vec<_>, Vec<_>) = bad.unzip();
    let mut errors = errors.concat();
    // More than one file can have the error of a header.
    let place = |e: &CompileError| (e.path.clone(), e.line, e.column, e.message.clone());
    errors.sort_by_key(place);
    errors.dedup_by_key(|e| place(e));
    let failed = Units {
        all,
        notes: Vec::new(),
    };
    Ok((errors, failed))
}

/// Half of the processors, because a compiler needs much memory.
pub fn jobs() -> usize {
    std::thread::available_parallelism().map_or(2, |n| n.get().div_ceil(2))
}

fn compile(unit: &Unit, limit: Duration) -> Result<Vec<CompileError>, String> {
    // The build must not get a list of headers from here.
    let list = match unit.command.contains(" -MF ") {
        true => " -MF /dev/null",
        false => "",
    };
    let mut command = Command::new("sh");
    command
        .arg("-c")
        .arg(format!("{} -fsyntax-only{list}", unit.command))
        .current_dir(&unit.dir)
        .env("LC_ALL", "C");
    let name = unit.file.display();
    let (ok, _, err) = run(&mut command, limit).map_err(|e| format!("{name}: {e}"))?;
    let errors = read(&unit.dir, &err);
    match !ok && errors.is_empty() {
        true => Err(format!("{name} does not compile:\n{}", end(&err))),
        false => Ok(errors),
    }
}

fn end(text: &str) -> String {
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    lines[lines.len().saturating_sub(15)..].join("\n")
}

/// The errors in the output of `clang` or `gcc`.
fn read(dir: &Path, text: &str) -> Vec<CompileError> {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(.+?):(\d+):(\d+): (?:fatal )?(error|note): (.*)$").expect("a valid pattern")
    });
    let mut out: Vec<CompileError> = Vec::new();
    let mut is_named = true;
    for row in text.lines().filter_map(|l| ROW.captures(l)) {
        let number = |i: usize| row[i].parse().unwrap_or_default();
        if &row[4] == "note" {
            // The error is in a template of a library, and the note has the code that uses it.
            let is_use = row[5].starts_with("in instantiation of");
            if let (true, false, Some(e)) = (is_use, is_named, out.last_mut())
                && !is_library(Path::new(&row[1]))
            {
                e.message += &format!(" (from {}:{})", &row[1], &row[2]);
                is_named = true;
            }
            continue;
        }
        let path = dir.join(&row[1]);
        let path = path.canonicalize().unwrap_or(path);
        is_named = !is_library(&path);
        let source = std::fs::read(&path).unwrap_or_default();
        let source = String::from_utf8_lossy(&source);
        // `cpp_peek.rs` adds two lines that the numbers do not count.
        let first = source.lines().next().unwrap_or_default();
        let more = 2 * usize::from(first.starts_with("#include") && first.contains(HELPER));
        out.push(CompileError {
            source: source
                .lines()
                .nth(number(2) - 1 + more)
                .unwrap_or_default()
                .into(),
            path,
            line: number(2),
            column: number(3),
            code: String::new(),
            message: row[5].to_string(),
        });
    }
    out
}

fn is_library(path: &Path) -> bool {
    let parts = [
        "/usr/",
        "/Library/",
        "/Applications/",
        "/opt/",
        "/c++/",
        HELPER,
    ];
    let path = path.to_string_lossy();
    parts.iter().any(|p| path.contains(p))
}

/// Builds all targets, and runs these tests, or all if there are no names.
pub fn test(build: &Path, group: &Group, limit: Duration) -> Result<Outcome, String> {
    with_build(build, None, limit, |made| {
        made?;
        ctest(build, &group.names, None, limit)
    })
}

/// Builds one target, or all, and works with the result.
pub fn with_build<T>(
    build: &Path,
    target: Option<&str>,
    limit: Duration,
    work: impl FnOnce(Result<(), String>) -> T,
) -> T {
    let made = make(build, target, limit);
    let end = SystemTime::now();
    let out = work(made);
    // Old versions of `make` compare full seconds. A file that changes in the second of this
    // build would look built, and the next tests would run the old program. Ninja compares all.
    let cache = std::fs::read_to_string(build.join("CMakeCache.txt")).unwrap_or_default();
    if !cache.contains("CMAKE_GENERATOR:INTERNAL=Ninja") {
        let part = end
            .duration_since(UNIX_EPOCH)
            .map_or(0, |n| n.subsec_millis());
        let next = end + Duration::from_millis(u64::from(1001 - part));
        std::thread::sleep(next.duration_since(SystemTime::now()).unwrap_or_default());
    }
    out
}

fn make(build: &Path, target: Option<&str>, limit: Duration) -> Result<(), String> {
    let mut command = Command::new("cmake");
    command
        .args(["--build", ".", "--parallel", &jobs().to_string()])
        .args(target.into_iter().flat_map(|t| ["--target", t]))
        .current_dir(build);
    let (ok, out, err) = run(&mut command, limit)?;
    if ok {
        return Ok(());
    }
    let text = format!("{out}\n{err}");
    let errors = text.lines().filter(|l| l.contains("error"));
    let errors: Vec<&str> = errors.take(MAX_ROWS).collect();
    Err(match errors.is_empty() {
        true => format!("the build failed:\n{}", end(&text)),
        false => format!("the build failed:\n{}", errors.join("\n")),
    })
}

/// Runs these tests, or all. The probes of `peek` write to the file `values`.
pub fn ctest(
    build: &Path,
    names: &[String],
    values: Option<&Path>,
    limit: Duration,
) -> Result<Outcome, String> {
    let mut command = Command::new("ctest");
    command.arg("--output-on-failure").current_dir(build);
    command.envs(values.map(|v| (VARIABLE, v)));
    if !names.is_empty() {
        let names: Vec<String> = names.iter().map(|n| regex::escape(n)).collect();
        command.args(["-R", &format!("^({})$", names.join("|"))]);
    }
    let (ok, out, err) = run(&mut command, limit)?;
    let result = results(&out);
    match !ok && result.failed.is_empty() {
        true => Err(format!(
            "ctest cannot run:\n{}",
            end(&format!("{out}\n{err}"))
        )),
        false => Ok(result),
    }
}

/// Runs a program whose `main` starts with the code of `eval`. The error is its last output.
pub fn start(
    program: &Path,
    build: &Path,
    values: &Path,
    limit: Duration,
) -> Result<Result<(), String>, String> {
    let mut command = Command::new(program);
    command.current_dir(build).env(VARIABLE, values);
    let (ok, _, err) = run(&mut command, limit)?;
    Ok(match (ok, err.trim().is_empty()) {
        (true, _) => Ok(()),
        (_, true) => Err("the program stopped without a message, as after a bad pointer".into()),
        _ => Err(end(&err)),
    })
}

fn results(out: &str) -> Outcome {
    static ROW: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^\s*\d+/\d+ Test\s+#\d+: (.+?) \.+\s*(Passed|[\w ]*\*\*\*.*?)\s+\d+\.\d+ sec")
            .expect("a valid pattern")
    });
    let mut result = Outcome::default();
    let mut open: Option<(String, Vec<&str>)> = None;
    let close = |open: &mut Option<(String, Vec<&str>)>, result: &mut Outcome| {
        if let Some((name, lines)) = open.take() {
            let first = lines.len().saturating_sub(MAX_ROWS);
            result.failed.insert(name, lines[first..].join("\n"));
        }
    };
    for line in out.lines() {
        let row = ROW.captures(line);
        let is_end = line.trim_start().starts_with("Start ") || line.contains("% tests passed");
        if row.is_some() || is_end {
            close(&mut open, &mut result);
        }
        let Some(row) = row else {
            if let (Some((_, lines)), false) = (&mut open, line.trim().is_empty()) {
                lines.push(line);
            }
            continue;
        };
        let name = row[1].to_string();
        match row[2].trim_start_matches('*') {
            "Passed" => drop(result.passed.insert(name)),
            "Skipped" | "Not Run (Disabled)" => result.ignored += 1,
            _ => {
                let state = row.get(2).map_or(0, |m| m.start());
                open = Some((name, vec![line[state..].trim()]));
            }
        }
    }
    close(&mut open, &mut result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_of_ctest() {
        let out = "\
Test project /p/build
      Start  1: fire
 1/5 Test  #1: fire .............................   Passed    0.31 sec
      Start  2: air
 2/5 Test  #2: air ..............................***Failed    0.01 sec
air: 3 is not 4

      Start  3: a very long name
 3/5 Test  #3: a very long name .................***Exception: SegFault  0.12 sec

      Start  6: assert
 6/6 Test  #6: assert ...........................Subprocess aborted***Exception:   0.27 sec
Assertion failed: x
      Start  4: off
 4/5 Test  #4: off ..............................***Not Run (Disabled)   0.00 sec
      Start  5: skip
 5/5 Test  #5: skip .............................***Skipped   0.00 sec

33% tests passed, 2 tests failed out of 3
Errors while running CTest
";
        let r = results(out);
        assert_eq!(r.passed, BTreeSet::from(["fire".to_string()]));
        assert_eq!(r.failed["air"], "***Failed    0.01 sec\nair: 3 is not 4");
        assert_eq!(
            r.failed["a very long name"],
            "***Exception: SegFault  0.12 sec"
        );
        assert_eq!(
            r.failed["assert"],
            "Subprocess aborted***Exception:   0.27 sec\nAssertion failed: x"
        );
        assert_eq!((r.failed.len(), r.ignored), (3, 2));
    }

    #[test]
    fn an_error_in_a_library_names_the_code_that_uses_it() {
        let text = "\
/usr/include/c++/v1/memory:9:5: error: no matching constructor
/usr/include/c++/v1/memory:20:1: note: in instantiation of function template specialization 'x' requested here
/p/a.cpp:3:7: note: in instantiation of function template specialization 'y' requested here
/p/b.cpp:4:2: fatal error: 'no.h' file not found
/p/b.cpp:1:1: warning: unused
";
        let all = read(Path::new("/p"), text);
        assert_eq!(all.len(), 2, "{all:?}");
        assert_eq!(all[0].message, "no matching constructor (from /p/a.cpp:3)");
        assert_eq!(
            (all[1].line, &*all[1].message),
            (4, "'no.h' file not found")
        );
    }
}
