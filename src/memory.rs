//! All that the session knows from its earlier calls.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use anchor_mcp::doc::Doc;

use crate::commit::{FileChange, History, Transaction};
use crate::seen::{Seen, sums};
use crate::testing::is_same;

const MAX_FOCUS: usize = 8;

/// A symbol that the agent works on. Its links are not stored: `map` finds them in the code.
#[derive(Debug, Clone, PartialEq)]
pub struct Focus {
    pub path: PathBuf,
    pub name: String,
}

#[derive(Default)]
pub struct Memory {
    /// The number of the call.
    pub call: u64,
    pub seen: Seen,
    pub history: History,
    /// The newest last.
    pub focus: Vec<Focus>,
    /// The results by the name in the test program.
    tests: HashMap<String, (bool, u64)>,
    last_change: u64,
    /// The last script of `run` that wrote nothing.
    pub kept: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum TestState {
    Passed,
    Failed,
    /// The code changed after the last run.
    Old,
    Unknown,
}

impl Memory {
    /// True if this call changed files.
    pub fn has_written(&self) -> bool {
        self.last_change == self.call
    }
    pub fn focus(&mut self, f: Focus) {
        self.focus.retain(|o| *o != f);
        self.focus.push(f);
        if self.focus.len() > MAX_FOCUS {
            self.focus.remove(0);
        }
    }

    /// After a write or an undo.
    pub fn wrote(&mut self, t: &Transaction) {
        self.seen.changed(t, self.call);
        self.last_change = self.call;
        for f in &mut self.focus {
            follow(f, t);
        }
    }

    pub fn tested(&mut self, name: String, passed: bool) {
        self.tests.insert(name, (passed, self.call));
    }

    pub fn test_state(&self, name: &str) -> TestState {
        let all = self.tests.iter().filter(|(n, _)| is_same(n, name));
        // One failed case is a failure of the test.
        let worst = all
            .map(|(_, r)| r)
            .max_by_key(|(passed, call)| (*call, !*passed));
        match worst {
            None => TestState::Unknown,
            Some((_, call)) if *call < self.last_change => TestState::Old,
            Some((true, _)) => TestState::Passed,
            Some((false, _)) => TestState::Failed,
        }
    }

    /// The last call of the agent that changed this symbol and is not undone.
    pub fn changed_at(&self, path: &Path, name: &str) -> Option<u64> {
        let changes = |t: &Transaction| {
            let mut files = t.files.iter().filter(|f| f.path == path);
            files.any(|f| {
                let sum = |d: Option<&Doc>| d.and_then(|d| sums(d).get(name).copied());
                let new = sum(f.new.as_ref().map(|s| &*s.doc));
                new.is_some() && new != sum(before(t, f))
            })
        };
        let found = self.history.all().find(|(t, _)| changes(t));
        found.map(|(_, call)| *call)
    }
}

/// The text of a file before the transaction, also if it had a different path.
fn before<'t>(t: &'t Transaction, f: &'t FileChange) -> Option<&'t Doc> {
    let source = f.from.as_ref().unwrap_or(&f.path);
    let old = t.files.iter().find(|s| s.path == *source)?;
    old.old.as_ref().map(|s| &*s.doc)
}

/// A focus stays on its symbol after a rename or a move.
fn follow(focus: &mut Focus, t: &Transaction) {
    let moved = t
        .files
        .iter()
        .find(|f| f.from.as_ref() == Some(&focus.path));
    let same = t.files.iter().find(|f| f.path == focus.path);
    let Some(f) = moved.or(same) else { return };
    let (Some(old), Some(new)) = (before(t, f), &f.new) else {
        return;
    };
    focus.path = f.path.clone();
    let names = |d: &Doc| -> Vec<String> {
        let all = d.parsed().map_or(&[][..], |p| &p.symbols);
        all.iter().map(|s| s.full_name()).collect()
    };
    let (old, new) = (names(old), names(&new.doc));
    // With the same number of symbols, a new name at the same place is the new name of the symbol.
    if !new.contains(&focus.name)
        && old.len() == new.len()
        && let Some(i) = old.iter().position(|n| *n == focus.name)
    {
        focus.name = new[i].clone();
    }
}
