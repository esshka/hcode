//! What the agent saw: the checksum of each symbol at its last output.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anchor_mcp::doc::Doc;

use crate::change::lines_of;
use crate::commit::Transaction;

/// Lines that are in an answer, 0-based.
pub struct Shown {
    pub path: PathBuf,
    pub doc: Arc<Doc>,
    pub rows: Vec<usize>,
}

#[derive(Clone, Default)]
pub struct Seen {
    files: HashMap<PathBuf, HashMap<String, (u32, u64)>>,
}

/// Two symbols with one full name are not in the result, because the name does not tell which.
pub fn sums(doc: &Doc) -> HashMap<String, u32> {
    let mut out = HashMap::new();
    let mut twice = HashSet::new();
    for s in doc.parsed().map_or(&[][..], |p| &p.symbols) {
        let sum = doc.checksum(s.start, s.end);
        if out.insert(s.full_name(), sum).is_some() {
            twice.insert(s.full_name());
        }
    }
    out.retain(|name, _| !twice.contains(name));
    out
}

impl Seen {
    /// `now` is the text after the script. It is different if a later statement changed it.
    pub fn show(&mut self, shown: &Shown, now: &Doc, call: u64) {
        let rows: HashSet<usize> = shown.rows.iter().copied().collect();
        let doc = &shown.doc;
        let sums = sums(now);
        let known = self.files.entry(shown.path.clone()).or_default();
        for s in doc.parsed().map_or(&[][..], |p| &p.symbols) {
            let all = |a: usize, b: usize| a < b && (a..b).all(|i| rows.contains(&i));
            let body = s.body.as_ref().map(|b| lines_of(doc, b));
            let has_body = body.is_some_and(|(a, b)| all(a + 1, b.saturating_sub(1)));
            let name = s.full_name();
            if let (true, Some(sum)) = (all(s.start, s.end) || has_body, sums.get(&name)) {
                known.insert(name, (*sum, call));
            }
        }
    }

    /// `None` if the agent never saw the symbol here.
    pub fn is_current(&self, path: &Path, doc: &Doc, name: &str) -> Option<bool> {
        let (known, _) = self.files.get(path)?.get(name)?;
        Some(sums(doc).get(name) == Some(known))
    }

    /// The call that showed the symbol, or changed it.
    pub fn call(&self, path: &Path, name: &str) -> Option<u64> {
        Some(self.files.get(path)?.get(name)?.1)
    }

    /// The agent knows the result of its own changes, but not the changes of others.
    pub fn changed(&mut self, t: &Transaction, call: u64) {
        for f in &t.files {
            let source = f.from.as_ref().unwrap_or(&f.path);
            let known = self.files.get(source).cloned().unwrap_or_default();
            let Some(new) = &f.new else { continue };
            let moved = t.files.iter().find(|s| s.path == *source);
            let old = moved.and_then(|s| s.old.as_ref());
            let old = old.map(|s| sums(&s.doc)).unwrap_or_default();
            let mut next = HashMap::new();
            for (name, sum) in sums(&new.doc) {
                match (old.get(&name), known.get(&name)) {
                    (Some(o), Some(k)) if *o != k.0 || *o == sum => drop(next.insert(name, *k)),
                    (Some(o), None) if *o == sum => {}
                    _ => drop(next.insert(name, (sum, call))),
                }
            }
            self.files.insert(f.path.clone(), next);
        }
    }
}
