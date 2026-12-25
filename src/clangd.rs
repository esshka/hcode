//! What `clangd` needs to give all uses: its options, and an index without old parts.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::cpp::{includes, jobs, sources, users};
use crate::lsp::Program;

/// The files of a project, to see if one of them changed.
pub type Files = BTreeMap<PathBuf, (SystemTime, u64)>;

pub fn files(root: &Path, database: &Path) -> Files {
    let all = sources(root).chain([database.to_path_buf()]);
    let state = |p: PathBuf| {
        let data = p.metadata().ok()?;
        Some((p, (data.modified().ok()?, data.len())))
    };
    all.filter_map(state).collect()
}

pub fn program(database: &Path) -> Program {
    let build = database.parent().unwrap_or(database).display();
    Program {
        name: "clangd",
        language: "cpp",
        args: vec![
            "--background-index".into(),
            format!("--compile-commands-dir={build}"),
            format!("-j={}", jobs()),
            "--clang-tidy=false".into(),
            "--limit-references=0".into(),
            "--rename-file-limit=0".into(),
            "--log=error".into(),
        ],
        needs_file: true,
    }
}

/// Removes the parts of the index that are older than a file that they include. After a change of
/// a header, `clangd` reads only one of the files that include it, and the uses in the others
/// would be missing without an error.
pub fn drop_old(root: &Path, database: &Path, files: &Files) {
    let index = database.with_file_name(".cache/clangd/index");
    // A part has the name `store.cpp.80AB7A2FA20576C5.idx`.
    let part = |e: std::fs::DirEntry| {
        let name = e.file_name().into_string().ok()?;
        let source = name.strip_suffix(".idx")?.rsplit_once('.')?.0.to_string();
        Some((source, e.path(), e.metadata().ok()?.modified().ok()?))
    };
    let parts = std::fs::read_dir(index).into_iter().flatten().flatten();
    let parts: Vec<(String, PathBuf, SystemTime)> = parts.filter_map(part).collect();
    let Some(oldest) = parts.iter().map(|(.., time)| *time).min() else {
        return;
    };
    let includes = includes(root);
    for (path, (changed, _)) in files.iter().filter(|(_, (t, _))| *t >= oldest) {
        for user in users(&includes, path) {
            let is_old = |(source, _, time): &&(String, PathBuf, SystemTime)| {
                user.file_name().is_some_and(|n| n == &**source) && time <= changed
            };
            for (_, part, _) in parts.iter().filter(is_old) {
                // It can be gone already, because of a different header.
                let _ = std::fs::remove_file(part);
            }
        }
    }
}
