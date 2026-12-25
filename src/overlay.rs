//! The project as the script sees it: the files on the disk, plus the changes of the script.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anchor_mcp::deny::Deny;
use anchor_mcp::doc::Doc;
use anchor_mcp::store::Workspace;
use ignore::overrides::{Override, OverrideBuilder};
use ignore::{WalkBuilder, WalkState};

use crate::commit::{FileChange, State, Transaction};
use crate::par;

struct Entry {
    old: Option<State>,
    new: Option<State>,
    from: Option<PathBuf>,
}

pub enum Located {
    File(PathBuf),
    Dir(PathBuf),
    Missing(PathBuf),
}

/// The path in an answer. With `/` on Windows too, so that it is correct in the text of a script.
pub fn show(ws: &Workspace, path: &Path) -> String {
    let text = ws.show(path);
    match cfg!(windows) {
        true => text.replace('\\', "/"),
        false => text,
    }
}

pub struct Overlay<'w> {
    pub ws: &'w Workspace,
    /// Where a search looks.
    roots: &'w [PathBuf],
    deny: Deny,
    files: BTreeMap<PathBuf, Entry>,
}

impl<'w> Overlay<'w> {
    pub fn new(ws: &'w Workspace, roots: &'w [PathBuf]) -> Result<Overlay<'w>, String> {
        Ok(Overlay {
            ws,
            roots,
            deny: ws.deny()?,
            files: BTreeMap::new(),
        })
    }

    pub fn show(&self, path: &Path) -> String {
        show(self.ws, path)
    }

    pub fn locate(&self, path: &str) -> Result<Located, String> {
        let gone = |p: &Path| self.files.get(p).is_some_and(|e| e.new.is_none());
        match self.ws.resolve(path) {
            Ok(real) if gone(&real) => Ok(Located::Missing(real)),
            Ok(real) if real.is_dir() => Ok(Located::Dir(real)),
            Ok(real) => Ok(Located::File(real)),
            Err(e) if self.ws.exists(path) => Err(e),
            Err(_) => {
                let target = self.ws.resolve_new(path, None)?;
                Ok(match self.files.get(&target) {
                    Some(Entry { new: Some(_), .. }) => Located::File(target),
                    _ => Located::Missing(target),
                })
            }
        }
    }

    /// The text of the file after the earlier changes of the script.
    pub fn doc(&mut self, path: &Path) -> Result<Arc<Doc>, String> {
        if !self.files.contains_key(path) {
            // The path can come from the language server, which has no rules.
            if self.deny.blocks_read(path) || !self.ws.allows(path) {
                let name = self.show(path);
                return Err(format!(
                    "{name}: blocked by a deny rule, or outside the roots"
                ));
            }
            let doc = self.ws.load(path)?;
            let mode = fs::metadata(path).ok().map(|m| m.permissions());
            let state = State { doc, mode };
            let entry = Entry {
                old: Some(state.clone()),
                new: Some(state),
                from: None,
            };
            self.files.insert(path.to_path_buf(), entry);
        }
        let state = self.files[path].new.as_ref();
        state
            .map(|s| s.doc.clone())
            .ok_or_else(|| format!("{}: the script removed this file", self.show(path)))
    }

    /// The text at the start of the script.
    pub fn before(&self, path: &Path) -> Option<&Arc<Doc>> {
        self.files.get(path)?.old.as_ref().map(|s| &s.doc)
    }

    fn may_edit(&self, path: &Path) -> Result<(), String> {
        let name = path.to_str().ok_or("a path that is not UTF-8")?;
        match self.files.get(path) {
            // `create` did the check of a file that is not on the disk.
            Some(Entry { old: None, .. }) => Ok(()),
            _ => self.ws.resolve_edit(name).map(|_| ()),
        }
    }

    pub fn put(&mut self, path: &Path, doc: Doc) -> Result<(), String> {
        self.may_edit(path)?;
        self.doc(path)?;
        let entry = self.files.get_mut(path).expect("`doc` made the entry");
        if let Some(new) = &mut entry.new {
            new.doc = Arc::new(doc);
        }
        Ok(())
    }

    pub fn create(&mut self, path: &Path, text: &str) -> Result<(), String> {
        let doc = Arc::new(Doc::new(text.to_string(), path));
        self.insert(path, State { doc, mode: None }, None);
        Ok(())
    }

    fn insert(&mut self, path: &Path, state: State, from: Option<PathBuf>) {
        let entry = self.files.entry(path.to_path_buf()).or_insert(Entry {
            old: None,
            new: None,
            from: None,
        });
        entry.new = Some(State {
            // A file that the script removed keeps its permissions.
            mode: state
                .mode
                .or_else(|| entry.old.as_ref().and_then(|o| o.mode.clone())),
            doc: state.doc,
        });
        entry.from = from;
    }

    pub fn remove(&mut self, path: &Path) -> Result<(), String> {
        self.may_edit(path)?;
        self.doc(path)?;
        self.files
            .get_mut(path)
            .expect("`doc` made the entry")
            .new
            .take();
        Ok(())
    }

    /// Moves a file, or all files of a directory.
    pub fn rename(&mut self, from: &Path, to: &Path) -> Result<(), String> {
        if from.is_dir() {
            let below = walk(from, false);
            for file in below {
                let rest = file.strip_prefix(from).map_err(|e| e.to_string())?;
                self.rename(&file, &to.join(rest))?;
            }
            return Ok(());
        }
        let name = to.to_str().ok_or("a path that is not UTF-8")?;
        let Located::Missing(target) = self.locate(name)? else {
            return Err(format!("{}: the path already exists", self.show(to)));
        };
        self.doc(from)?;
        let entry = &self.files[from];
        let state = entry.new.clone().ok_or("the script removed this file")?;
        // Two moves in one script: the first name is the one on the disk.
        let first = entry.from.clone().unwrap_or_else(|| from.to_path_buf());
        self.remove(from)?;
        let doc = Arc::new(Doc::new(state.doc.raw(), &target));
        let mode = state.mode;
        self.insert(&target, State { doc, mode }, Some(first));
        Ok(())
    }

    /// Source files below `dir`, or below all roots. Without ignored and blocked files.
    pub fn files(&self, glob: Option<&str>, dir: Option<&Path>) -> Result<Vec<PathBuf>, String> {
        let only = glob.map(|g| self.glob(g)).transpose()?;
        let fits = |p: &Path| {
            only.as_ref()
                .is_none_or(|o| o.matched(p, false).is_whitelist())
        };
        let one = dir.map(|d| [d.to_path_buf()]);
        let dirs = one.as_ref().map_or(self.roots, |d| &d[..]);
        let mut all: BTreeSet<PathBuf> = dirs.iter().flat_map(|d| walk(d, true)).collect();
        for (path, entry) in &self.files {
            match (&entry.old, &entry.new) {
                (_, None) => drop(all.remove(path)),
                (None, Some(_)) if dirs.iter().any(|d| path.starts_with(d)) => {
                    all.insert(path.clone());
                }
                _ => {}
            }
        }
        // A search in all files must not find itself in the text of a command.
        let commands = self.ws.cwd.join(".hcode");
        let is_own = |p: &Path| dir.is_none() && p.starts_with(&commands);
        all.retain(|p| fits(p) && !is_own(p) && !self.deny.blocks_read(p));
        Ok(all.into_iter().collect())
    }

    fn glob(&self, glob: &str) -> Result<Override, String> {
        let bad = |e: ignore::Error| format!("bad glob `{glob}`: {e}");
        let mut only = OverrideBuilder::new(&self.ws.cwd);
        only.add(glob).map_err(bad)?;
        only.build().map_err(bad)
    }

    /// The files whose text passes the test. Files that are not text are not in the result.
    pub fn having(
        &mut self,
        glob: Option<&str>,
        dir: Option<&Path>,
        test: impl Fn(&str) -> bool + Sync,
    ) -> Result<Vec<(PathBuf, Arc<Doc>)>, String> {
        let mut out = Vec::new();
        let files = self.files(glob, dir)?;
        // Read first: a `Doc` for each file of a large project costs memory.
        let fits = par::map(&files, 64, |p| {
            self.files.contains_key(p) || fs::read_to_string(p).is_ok_and(|t| test(&t))
        });
        for (path, fits) in files.into_iter().zip(fits) {
            if !fits {
                continue;
            }
            let Ok(doc) = self.doc(&path) else { continue };
            if test(&doc.text) {
                out.push((path, doc));
            }
        }
        Ok(out)
    }

    /// The files that the script changed, with their text now.
    pub fn changed(&self) -> impl Iterator<Item = (&PathBuf, Option<&Arc<Doc>>)> {
        self.files.iter().filter_map(|(path, e)| {
            let text = |s: &Option<State>| s.as_ref().map(|s| s.doc.raw());
            (text(&e.old) != text(&e.new)).then_some((path, e.new.as_ref().map(|s| &s.doc)))
        })
    }

    pub fn transaction(&self) -> Transaction {
        let changed = self.changed().map(|(path, _)| {
            let e = &self.files[path];
            FileChange {
                path: path.clone(),
                old: e.old.clone(),
                new: e.new.clone(),
                from: e.from.clone(),
            }
        });
        Transaction {
            files: changed.collect(),
        }
    }
}

fn walk(dir: &Path, obey_git: bool) -> Vec<PathBuf> {
    let mut walk = WalkBuilder::new(dir);
    walk.standard_filters(obey_git)
        .hidden(false)
        .require_git(false)
        .filter_entry(|e| e.file_name() != ".git");
    let (send, found) = std::sync::mpsc::channel();
    walk.threads(0).build_parallel().run(|| {
        let send = send.clone();
        Box::new(move |entry| {
            if let Ok(e) = entry
                && e.file_type().is_some_and(|t| t.is_file())
            {
                let _ = send.send(e.into_path());
            }
            WalkState::Continue
        })
    });
    drop(send);
    let mut all: Vec<PathBuf> = found.into_iter().collect();
    all.sort();
    all
}
