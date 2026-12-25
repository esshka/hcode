//! What a change removed without saying so. A lost test does not fail, so nobody sees it.

use std::collections::HashMap;

use anchor_mcp::doc::Doc;
use regex::Regex;

use crate::commit::Transaction;
use crate::links::{is_test, symbol};
use crate::select::place_of;

const MAX_NAMES: usize = 10;

#[derive(Default)]
struct Names {
    all: HashMap<String, usize>,
    tests: HashMap<String, usize>,
}

impl Names {
    fn add(&mut self, doc: &Doc, path: &std::path::Path) {
        for s in doc.parsed().map_or(&[][..], |p| &p.symbols) {
            *self.all.entry(s.name.clone()).or_default() += 1;
            let p = place_of(path, doc, s);
            let runs = symbol(&p)
                .is_some_and(|i| is_test(doc, i) && !is_ignored(doc, s.start, i.node.start));
            if runs {
                *self.tests.entry(s.name.clone()).or_default() += 1;
            }
        }
    }
}

fn is_ignored(doc: &Doc, line: usize, end: usize) -> bool {
    doc.text[doc.lines[line].start..end].contains("#[ignore")
}

/// The names that are missing after the change, if the script does not have them. A symbol that
/// moved to a different file is not missing.
pub fn lost(t: &Transaction, script: &str) -> Vec<String> {
    let (mut old, mut new) = (Names::default(), Names::default());
    for f in &t.files {
        if let Some(s) = &f.old {
            old.add(&s.doc, &f.path);
        }
        if let Some(s) = &f.new {
            new.add(&s.doc, &f.path);
        }
    }
    let named = |name: &str| {
        let word = Regex::new(&format!(r"\b{}\b", regex::escape(name)));
        word.is_ok_and(|w| w.is_match(script))
    };
    let missing = |old: &HashMap<String, usize>, new: &HashMap<String, usize>| {
        let is_less = |(name, n): &(&String, &usize)| new.get(*name).copied().unwrap_or(0) < **n;
        let mut names: Vec<String> = old
            .iter()
            .filter(is_less)
            .map(|(name, _)| name.clone())
            .filter(|n| !named(n))
            .collect();
        names.sort();
        names
    };
    let tests = missing(&old.tests, &new.tests);
    let mut rest = missing(&old.all, &new.all);
    let (gone, off): (Vec<_>, Vec<_>) = tests.into_iter().partition(|n| rest.contains(n));
    rest.retain(|n| !gone.contains(n));
    let mut out = Vec::new();
    for (what, names) in [
        ("tests that are gone", gone),
        ("tests that do not run now", off),
        ("other symbols that are gone", rest),
    ] {
        if names.is_empty() {
            continue;
        }
        let more = match names.len().saturating_sub(MAX_NAMES) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        let shown = names[..names.len().min(MAX_NAMES)].join(", ");
        out.push(format!(
            "guard: {what}, and the script does not name them: {shown}{more}"
        ));
    }
    if !out.is_empty() {
        out.push("guard: if you did not want this, use `undo`".into());
    }
    out
}
