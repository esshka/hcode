//! From one state of the files to another one. The only module that writes project files.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fs::{File, Permissions};
use std::path::PathBuf;
use std::sync::Arc;

use anchor_mcp::doc::Doc;
use anchor_mcp::store::{Workspace, readable};

const MAX_HISTORY: usize = 100;

#[derive(Clone)]
pub struct State {
    pub doc: Arc<Doc>,
    pub mode: Option<Permissions>,
}

#[derive(Clone)]
pub struct FileChange {
    pub path: PathBuf,
    /// `None`: the file does not exist.
    pub old: Option<State>,
    pub new: Option<State>,
    /// The path on the disk before a move.
    pub from: Option<PathBuf>,
}

#[derive(Clone, Default)]
pub struct Transaction {
    pub files: Vec<FileChange>,
}

#[derive(Debug, PartialEq)]
pub enum Failure {
    /// All files are as before.
    Rejected(String),
    /// Some files keep the new state.
    Failed(String),
}

impl Transaction {
    pub fn reversed(&self) -> Transaction {
        let back = |f: &FileChange| FileChange {
            path: f.path.clone(),
            old: f.new.clone(),
            new: f.old.clone(),
            from: None,
        };
        Transaction {
            files: self.files.iter().map(back).collect(),
        }
    }
}

fn same(a: &Option<State>, b: &Option<State>) -> bool {
    let raw = |s: &Option<State>| s.as_ref().map(|s| s.doc.raw());
    raw(a) == raw(b)
}

pub fn commit(ws: &Workspace, t: &Transaction) -> Result<(), Failure> {
    let rejected = Failure::Rejected;
    // Always in the same sequence, so that two programs cannot wait for each other.
    let paths: BTreeSet<&PathBuf> = t.files.iter().map(|f| &f.path).collect();
    let locks = paths.into_iter().map(|p| ws.lock(p));
    let _locks: Vec<File> = locks.collect::<Result<_, _>>().map_err(rejected)?;
    for f in &t.files {
        unchanged(ws, f).map_err(rejected)?;
        if let Some(new) = &f.new {
            readable(new.doc.raw().as_bytes()).map_err(|e| {
                rejected(format!(
                    "{}: the result is a {e}",
                    crate::overlay::show(ws, &f.path)
                ))
            })?;
        }
    }
    // New files first: if the process stops in a move, there are two copies and not zero.
    let (last, first): (Vec<_>, Vec<_>) = t.files.iter().partition(|f| f.new.is_none());
    let mut done: Vec<&FileChange> = Vec::new();
    for f in first.into_iter().chain(last) {
        if let Err(e) = write(ws, &f.path, &f.old, &f.new) {
            let undo = done.iter().rev();
            let left: Vec<String> = undo
                .filter_map(|f| write(ws, &f.path, &f.new, &f.old).err())
                .collect();
            return Err(match left.is_empty() {
                true => rejected(e),
                false => Failure::Failed(format!(
                    "{e}\nsome files keep the new state: {}",
                    left.join("; ")
                )),
            });
        }
        done.push(f);
    }
    Ok(())
}

fn unchanged(ws: &Workspace, f: &FileChange) -> Result<(), String> {
    let name = crate::overlay::show(ws, &f.path);
    let is_same = match &f.old {
        Some(old) => ws.load(&f.path).is_ok_and(|now| now.raw() == old.doc.raw()),
        None => f.path.symlink_metadata().is_err(),
    };
    match is_same {
        true => Ok(()),
        false => Err(format!("{name}: a different program changed this file")),
    }
}

fn write(
    ws: &Workspace,
    path: &std::path::Path,
    old: &Option<State>,
    new: &Option<State>,
) -> Result<(), String> {
    match (old, new) {
        (Some(old), Some(new)) => ws.replace(path, &old.doc, &new.doc),
        (None, Some(new)) => ws.create(path, &new.doc, new.mode.clone()),
        (Some(old), None) => ws.remove(path, &old.doc),
        (None, None) => Ok(()),
    }
}

#[derive(Default)]
pub struct History {
    /// With the number of the call.
    done: VecDeque<(Transaction, u64)>,
}

impl History {
    pub fn push(&mut self, t: Transaction, call: u64) {
        self.done.push_back((t, call));
        if self.done.len() > MAX_HISTORY {
            self.done.pop_front();
        }
    }

    /// The newest first.
    pub fn all(&self) -> impl Iterator<Item = &(Transaction, u64)> {
        self.done.iter().rev()
    }

    /// Takes back the last `n` transactions as one, and returns it.
    pub fn undo(&mut self, ws: &Workspace, n: usize) -> Result<Transaction, Failure> {
        let have = self.done.len();
        if have == 0 {
            return Err(Failure::Rejected("there is nothing to undo".into()));
        }
        if n == 0 || n > have {
            let what = format!("`n` must be from 1 to {have}, the number of transactions");
            return Err(Failure::Rejected(what));
        }
        let back = joined(self.done.iter().rev().take(n).map(|(t, _)| t)).map_err(|path| {
            let name = crate::overlay::show(ws, &path);
            Failure::Rejected(format!("{name}: a different program changed this file"))
        })?;
        commit(ws, &back)?;
        self.done.truncate(have - n);
        Ok(back)
    }
}

/// One transaction that goes back over all of these, newest first. The error is the path of a
/// file that is not the same between two of them.
fn joined<'t>(newest_first: impl Iterator<Item = &'t Transaction>) -> Result<Transaction, PathBuf> {
    let mut files: BTreeMap<PathBuf, FileChange> = BTreeMap::new();
    for f in newest_first.flat_map(|t| t.reversed().files) {
        match files.get_mut(&f.path) {
            None => drop(files.insert(f.path.clone(), f)),
            Some(known) if same(&known.new, &f.old) => known.new = f.new,
            Some(_) => return Err(f.path),
        }
    }
    let files = files.into_values().filter(|f| !same(&f.old, &f.new));
    Ok(Transaction {
        files: files.collect(),
    })
}
