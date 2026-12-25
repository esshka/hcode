//! The programs of a CMake build and their files, from the File API of CMake.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use serde_json::Value;

use crate::check::run;
use crate::cpp::is_cpp;
use crate::overlay::Overlay;

const API: &str = ".cmake/api/v1";

pub struct Program {
    /// The name for `cmake --build`.
    pub name: String,
    pub path: PathBuf,
    /// The file with `main`.
    pub main: PathBuf,
}

struct Target {
    id: String,
    name: String,
    /// Only for a program.
    program: Option<PathBuf>,
    sources: Vec<PathBuf>,
    needs: Vec<String>,
}

/// A program that has one of these files, itself or in a library. First the one with the file
/// itself, then a test.
pub fn program(
    overlay: &mut Overlay,
    build: &Path,
    files: &HashSet<PathBuf>,
    limit: Duration,
) -> Result<Program, String> {
    // The answer of an earlier run can be older than a new file.
    for is_new in [false, true] {
        let all = targets(build, is_new, limit)?;
        let has_file = |t: &Target| t.sources.iter().any(|s| files.contains(s));
        let owners: HashSet<&str> = all.iter().filter(|t| has_file(t)).map(|t| &*t.id).collect();
        let mut found = Vec::new();
        for t in &all {
            let Some(path) = &t.program else { continue };
            if reached(&all, &t.id).is_disjoint(&owners) {
                continue;
            }
            if let Some(main) = main_of(overlay, t) {
                let is_test = [&*t.name, &*main.to_string_lossy()]
                    .iter()
                    .any(|n| n.contains("test") || n.contains("check"));
                let program = Program {
                    name: t.name.clone(),
                    path: path.clone(),
                    main,
                };
                found.push(((!has_file(t), !is_test), program));
            }
        }
        if let Some((_, program)) = found.into_iter().min_by_key(|(rank, _)| *rank) {
            return Ok(program);
        }
    }
    Err("`eval` needs a program of this CMake build that uses the file and has its own `main`, and there is none".into())
}

fn reached<'t>(all: &'t [Target], from: &'t str) -> HashSet<&'t str> {
    let mut out = HashSet::from([from]);
    let mut queue = vec![from];
    while let Some(id) = queue.pop() {
        for t in all.iter().filter(|t| t.id == id) {
            queue.extend(t.needs.iter().map(|n| &**n).filter(|n| out.insert(n)));
        }
    }
    out
}

fn main_of(overlay: &mut Overlay, t: &Target) -> Option<PathBuf> {
    let mut all = t.sources.iter().filter(|s| is_cpp(s));
    all.find(|path| {
        // Most files do not have the word, and to parse all of them takes time.
        let has_word = std::fs::read_to_string(path).is_ok_and(|t| t.contains("main"));
        has_word
            && overlay.doc(path).is_ok_and(|doc| {
                let all = doc.parsed().map_or(&[][..], |p| &p.symbols);
                all.iter()
                    .any(|s| s.full_name() == "main" && s.body.is_some())
            })
    })
    .cloned()
}

fn targets(build: &Path, is_new: bool, limit: Duration) -> Result<Vec<Target>, String> {
    let api = build.join(API);
    if is_new || index(&api).is_none() {
        let query = api.join("query");
        std::fs::create_dir_all(&query)
            .and_then(|_| std::fs::write(query.join("codemodel-v2"), ""))
            .map_err(|e| format!("{}: {e}", query.display()))?;
        let (ok, _, err) = run(Command::new("cmake").arg(".").current_dir(build), limit)?;
        if !ok {
            return Err(format!("cmake cannot read the project:\n{err}"));
        }
    }
    let bad = || "cmake does not tell the programs of this build".to_string();
    let index = json(&index(&api).ok_or_else(bad)?)?;
    let reply = |v: &Value| Some(api.join("reply").join(v["jsonFile"].as_str()?));
    let model = json(&reply(&index["reply"]["codemodel-v2"]).ok_or_else(bad)?)?;
    let source = PathBuf::from(model["paths"]["source"].as_str().ok_or_else(bad)?);
    let list = model["configurations"][0]["targets"].as_array();
    let mut out = Vec::new();
    for v in list.ok_or_else(bad)? {
        let t = json(&reply(v).ok_or_else(bad)?)?;
        let texts = |list: &str, key: &str| -> Vec<String> {
            let all = t[list].as_array().into_iter().flatten();
            all.filter_map(|v| Some(v[key].as_str()?.to_string()))
                .collect()
        };
        let is_program = t["type"] == "EXECUTABLE";
        let real = |p: String| {
            let path = source.join(p);
            path.canonicalize().unwrap_or(path)
        };
        out.push(Target {
            id: t["id"].as_str().unwrap_or_default().to_string(),
            name: t["name"].as_str().unwrap_or_default().to_string(),
            program: texts("artifacts", "path")
                .first()
                .filter(|_| is_program)
                .map(|p| build.join(p)),
            sources: texts("sources", "path").into_iter().map(real).collect(),
            needs: texts("dependencies", "id"),
        });
    }
    Ok(out)
}

/// The newest answer of CMake. The time is a part of its name.
fn index(api: &Path) -> Option<PathBuf> {
    let all = std::fs::read_dir(api.join("reply")).ok()?.flatten();
    let is_index = |e: &std::fs::DirEntry| e.file_name().to_string_lossy().starts_with("index-");
    all.filter(is_index).map(|e| e.path()).max()
}

fn json(path: &Path) -> Result<Value, String> {
    let bad = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let text = std::fs::read_to_string(path).map_err(|e| bad(&e))?;
    serde_json::from_str(&text).map_err(|e| bad(&e))
}
