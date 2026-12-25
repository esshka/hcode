//! `cargo check`, and the comparison of its errors before and after a change.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

use serde_json::Value;

use crate::change::is_rust;
use crate::commit::Transaction;

#[derive(Debug, Clone, PartialEq)]
pub struct CompileError {
    pub path: PathBuf,
    pub line: usize,
    pub column: usize,
    pub code: String,
    pub message: String,
    /// The line of code.
    pub source: String,
}

impl CompileError {
    /// The line number is not a part, because a change moves the lines below it. The message is
    /// not a part, because it can be different for the library and for its tests. C++ has no codes.
    fn key(&self) -> (PathBuf, String, String) {
        let source = self.source.trim().to_string();
        let what = match self.code.is_empty() {
            true => &self.message,
            false => &self.code,
        };
        (self.path.clone(), what.clone(), source)
    }
}

#[derive(Debug, PartialEq)]
pub enum Verdict {
    /// The number of errors from before, and the errors that were not visible before.
    Keep(usize, Vec<CompileError>),
    Reject(Vec<CompileError>),
}

/// The errors in the messages of `cargo check`: one for each code and place.
pub fn read(root: &Path, json: &str) -> Vec<CompileError> {
    let mut known = HashSet::new();
    let messages = json
        .lines()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok());
    let errors = messages.filter_map(|m| {
        let m = &m["message"];
        let message = m["message"].as_str()?;
        if m["level"] != "error" || message.starts_with("aborting due to") {
            return None;
        }
        let spans = m["spans"].as_array().map_or(&[][..], |s| s);
        let span = spans.iter().find(|s| s["is_primary"] == true);
        let span = span.unwrap_or(&Value::Null);
        let text = |v: &Value| v.as_str().unwrap_or_default().to_string();
        let number = |v: &Value| v.as_u64().unwrap_or_default() as usize;
        let label = match text(&span["label"]) {
            label if label.is_empty() || message.contains(&label) => String::new(),
            label => format!(": {label}"),
        };
        Some(CompileError {
            path: root.join(text(&span["file_name"])),
            line: number(&span["line_start"]),
            column: number(&span["column_start"]),
            code: text(&m["code"]["code"]),
            message: format!("{message}{label}"),
            source: text(&span["text"][0]["text"]),
        })
    });
    errors
        .filter(|e| {
            // Without a place, only the message tells two errors apart.
            let message = if e.line == 0 {
                e.message.clone()
            } else {
                String::new()
            };
            known.insert((e.path.clone(), e.line, e.column, e.code.clone(), message))
        })
        .collect()
}

pub fn compare(before: &[CompileError], after: Vec<CompileError>) -> Verdict {
    let mut old: HashMap<_, usize> = HashMap::new();
    for e in before {
        *old.entry(e.key()).or_default() += 1;
    }
    let count = after.len();
    let mut new = Vec::new();
    for e in after {
        match old.get_mut(&e.key()) {
            Some(n) if *n > 0 => *n -= 1,
            _ => new.push(e),
        }
    }
    let is_repair = old.values().any(|n| *n > 0);
    match new.is_empty() || is_repair {
        true => Verdict::Keep(count - new.len(), new),
        false => Verdict::Reject(new),
    }
}

/// The manifests above a file, the nearest first, with the time and the size.
type Manifests = Vec<(PathBuf, SystemTime, u64)>;

/// The Cargo workspace of a file, if there is one.
pub fn workspace_of(path: &Path) -> Option<PathBuf> {
    let has_manifest = |d: &&Path| d.join("Cargo.toml").is_file();
    let near = path.ancestors().skip(1).find(has_manifest)?;
    // The answer of Cargo is a function of these files. A question costs 25 ms, and one script
    // can have hundreds of them.
    let manifests: Manifests = near
        .ancestors()
        .filter_map(|d| {
            let path = d.join("Cargo.toml");
            let data = path.metadata().ok()?;
            Some((path, data.modified().ok()?, data.len()))
        })
        .collect();
    static KNOWN: Mutex<BTreeMap<Manifests, PathBuf>> = Mutex::new(BTreeMap::new());
    if let Some(root) = KNOWN.lock().expect("no panic").get(&manifests) {
        return Some(root.clone());
    }
    let mut ask = Command::new("cargo");
    ask.args(["locate-project", "--workspace", "--message-format", "plain"]);
    let answer = ask.current_dir(near).stdin(Stdio::null()).output();
    let found = answer.ok().filter(|o| o.status.success()).and_then(|o| {
        let manifest = PathBuf::from(String::from_utf8(o.stdout).ok()?.trim());
        let root = manifest.parent()?;
        // On Windows, the session has `\\?\C:\a`, and Cargo answers `C:\a`.
        Some(root.canonicalize().unwrap_or_else(|_| root.to_path_buf()))
    });
    if let Some(root) = &found {
        let mut known = KNOWN.lock().expect("no panic");
        known.insert(manifests, root.clone());
    }
    // With a damaged manifest, the check itself gives the reason.
    Some(found.unwrap_or_else(|| near.to_path_buf()))
}

/// The Cargo workspaces that a transaction can break.
pub fn workspaces(t: &Transaction) -> BTreeSet<PathBuf> {
    let counts = |p: &Path| {
        let name = p.file_name().and_then(|n| n.to_str());
        is_rust(p) || matches!(name, Some("Cargo.toml" | "Cargo.lock"))
    };
    let paths = t.files.iter().map(|f| f.path.as_path());
    paths
        .filter(|p| counts(p))
        .filter_map(workspace_of)
        .collect()
}

pub fn check(root: &Path, limit: Duration) -> Result<Vec<CompileError>, String> {
    let mut command = Command::new("cargo");
    command.args([
        "check",
        "--workspace",
        "--all-targets",
        "--message-format=json",
    ]);
    let (ok, out, err) = run(command.current_dir(root), limit)?;
    let errors = read(root, &out);
    if !ok && errors.is_empty() {
        let lines: Vec<&str> = err.lines().collect();
        let end = lines[lines.len().saturating_sub(15)..].join("\n");
        return Err(format!("cargo check cannot run:\n{end}"));
    }
    Ok(errors)
}

/// Runs a program to its end, or stops it and all its children at the time limit.
pub fn run(command: &mut Command, limit: Duration) -> Result<(bool, String, String), String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(command, 0);
    let name = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .spawn()
        .map_err(|e| format!("cannot start {name}: {e}"))?;
    let all = |from: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            if let Some(mut from) = from {
                let _ = from.read_to_end(&mut bytes);
            }
            String::from_utf8_lossy(&bytes).into_owned()
        })
    };
    let out = all(child.stdout.take().map(|s| Box::new(s) as _));
    let err = all(child.stderr.take().map(|s| Box::new(s) as _));
    let end = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            break status;
        }
        if Instant::now() >= end {
            stop(&mut child);
            let seconds = limit.as_secs();
            return Err(format!("{name} needs more than {seconds} s"));
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let text = |t: std::thread::JoinHandle<String>| t.join().unwrap_or_default();
    Ok((status.success(), text(out), text(err)))
}

fn stop(child: &mut Child) {
    // Cargo starts compilers. They are in its process group.
    #[cfg(unix)]
    let _ = Command::new("kill")
        .args(["-KILL", "--", &format!("-{}", child.id())])
        .stderr(Stdio::null())
        .status();
    let _ = child.kill();
    let _ = child.wait();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn error(path: &str, line: usize, code: &str, source: &str) -> CompileError {
        CompileError {
            path: path.into(),
            line,
            column: 1,
            code: code.into(),
            message: "m".into(),
            source: source.into(),
        }
    }

    #[test]
    fn verdicts() {
        let a = || error("a.rs", 5, "E1", "  x.foo();");
        let moved = || error("a.rs", 9, "E1", "x.foo();");
        let test = || error("tests/t.rs", 1, "E2", "y();");
        for (name, before, after, want) in [
            ("clean", vec![], vec![], Verdict::Keep(0, vec![])),
            ("new error", vec![], vec![a()], Verdict::Reject(vec![a()])),
            (
                "only moved",
                vec![a()],
                vec![moved()],
                Verdict::Keep(1, vec![]),
            ),
            (
                "one more",
                vec![a()],
                vec![a(), test()],
                Verdict::Reject(vec![test()]),
            ),
            (
                "the same twice",
                vec![a()],
                vec![a(), moved()],
                Verdict::Reject(vec![moved()]),
            ),
            (
                "repair",
                vec![a()],
                vec![test()],
                Verdict::Keep(0, vec![test()]),
            ),
        ] {
            assert_eq!(compare(&before, after), want, "{name}");
        }
    }

    #[test]
    fn one_error_for_the_library_and_its_tests() {
        let message = |text: &str| {
            format!(
                r#"{{"reason":"compiler-message","message":{{"level":"error","message":"{text}","code":{{"code":"E0599"}},"spans":[{{"is_primary":true,"file_name":"src/store.rs","line_start":185,"column_start":14,"label":"method not found","text":[{{"text":"        self.remembr(path, &doc);"}}]}}]}}}}"#
            )
        };
        let json = [
            r#"{"reason":"compiler-artifact"}"#.to_string(),
            message("no method named `remembr` found for reference `&Workspace`"),
            message("no method named `remembr` found for reference `&store::Workspace`"),
            r#"{"reason":"compiler-message","message":{"level":"error","message":"aborting due to 1 previous error","code":null,"spans":[]}}"#.to_string(),
            r#"{"reason":"compiler-message","message":{"level":"warning","message":"unused","code":null,"spans":[]}}"#.to_string(),
        ];
        let found = read(Path::new("/p"), &json.join("\n"));
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].path, Path::new("/p/src/store.rs"));
        assert_eq!((found[0].line, &*found[0].code), (185, "E0599"));
        assert!(found[0].message.ends_with(": method not found"));
    }

    #[test]
    fn a_slow_program_is_stopped() {
        let start = Instant::now();
        let mut command = Command::new("sh");
        command.args(["-c", "sleep 30 & sleep 30"]);
        let e = run(&mut command, Duration::from_millis(100)).unwrap_err();
        assert!(e.contains("more than 0 s"), "{e}");
        assert!(start.elapsed() < Duration::from_secs(10));
    }
}
