//! The map: the symbols in focus, their links, and what is still open. The links are always from
//! the code as it is now.

use std::collections::HashSet;

use anchor_mcp::doc::Doc;

use crate::cpp::is_cpp;
use crate::links::{Key, declaration, has_links, is_other_half, is_test, key, symbol, tests};
use crate::memory::{Focus, Memory, TestState};
use crate::overlay::Overlay;
use crate::seen::{Seen, sums};
use crate::select::{Place, around, place_of};
use crate::servers::Servers;
use crate::testing::name_of;

const MAX_NAMES: usize = 12;

fn joined(mut names: Vec<String>, separator: &str) -> String {
    let more = names.len().saturating_sub(MAX_NAMES);
    names.truncate(MAX_NAMES);
    if more > 0 {
        names.push(format!("and {more} more"));
    }
    names.join(separator)
}

struct Map<'a, 'w> {
    overlay: &'a mut Overlay<'w>,
    servers: &'a mut Servers,
    memory: &'a Memory,
    /// With the code that this script showed.
    seen: &'a Seen,
    signatures: bool,
}

/// One part for each focus, the newest first.
pub fn map(
    overlay: &mut Overlay,
    servers: &mut Servers,
    memory: &Memory,
    focus: &[Focus],
    seen: &Seen,
    signatures: bool,
) -> Result<Vec<String>, String> {
    if focus.is_empty() {
        return Ok(vec![
            "the map is empty. `context` puts its symbols on the map".into(),
        ]);
    }
    let mut map = Map {
        overlay,
        servers,
        memory,
        seen,
        signatures,
    };
    let mut out = Vec::new();
    for f in focus.iter().rev() {
        out.extend(map.part(f)?);
    }
    out.push("(a name without a mark: you saw its current code)".into());
    Ok(out)
}

impl Map<'_, '_> {
    /// The script itself can have changed the symbol, which is not in the memory yet.
    fn is_mine(&self, p: &Place, doc: &Doc, name: &str) -> bool {
        let old = self.overlay.before(&p.path);
        let old = old.and_then(|d| sums(d).get(name).copied());
        old != sums(doc).get(name).copied()
    }

    fn part(&mut self, f: &Focus) -> Result<Vec<String>, String> {
        let show = self.overlay.show(&f.path);
        let Ok(doc) = self.overlay.doc(&f.path) else {
            return Ok(vec![format!("{}  {show}  GONE, with its file", f.name)]);
        };
        let found = doc.parsed().and_then(|p| {
            let mut all = p.symbols.iter();
            all.find(|s| s.full_name() == f.name)
        });
        let Some(s) = found else {
            return Ok(vec![format!("{}  {show}  GONE", f.name)]);
        };
        let place = place_of(&f.path, &doc, s);
        let changed = self.memory.changed_at(&f.path, &f.name);
        let mine = changed.is_some() || self.is_mine(&place, &doc, &f.name);
        let state = match (mine, self.mark(&place, None)?) {
            (true, Some(m)) if m != "changed by you" => format!("changed by you, {m}"),
            (true, _) => "changed by you".into(),
            (false, Some(m)) => m,
            (false, None) => "seen".into(),
        };
        let lines = format!("{}-{}", s.start + 1, s.end);
        let mut out = vec![format!("{}  {show}:{lines}  {state}", f.name)];
        if !has_links(&f.path) {
            return Ok(out);
        }
        let all = doc.parsed().map_or(&[][..], |p| &p.symbols);
        let same = all.iter().filter(|s| s.full_name() == f.name).count();
        if is_cpp(&f.path) && same > 1 {
            out.push(format!(
                "  no links: {same} functions in this file have this name"
            ));
            return Ok(out);
        }
        match self.links(&place, changed) {
            Ok(rows) => out.extend(rows),
            Err(e) => out.push(format!("  no links: {e}")),
        }
        Ok(out)
    }

    fn links(&mut self, place: &Place, changed: Option<u64>) -> Result<Vec<String>, String> {
        let own = key(place);
        let mut known: HashSet<Key> = HashSet::from([own.clone()]);
        let (mut calls, mut types) = (Vec::new(), Vec::new());
        for p in self.servers.definitions(self.overlay, place)? {
            let doc = self.overlay.doc(&p.path)?;
            let Some((kind, head)) = symbol(&p).map(|s| declaration(&doc, s)) else {
                continue;
            };
            let is_field = is_cpp(&p.path) && kind == "value" && !head.contains('(');
            if kind == "container" || is_field || is_other_half(place, &p) || !known.insert(key(&p))
            {
                continue;
            }
            match kind {
                "type" => types.push(self.name(&p, None)?),
                _ => calls.push(self.name(&p, None)?),
            }
        }
        let mut users = Vec::new();
        let mut known: HashSet<Key> = HashSet::from([own]);
        for u in self.servers.refs(self.overlay, place)? {
            let doc = self.overlay.doc(&u.path)?;
            let Some(p) = around(&u.path, &doc, doc.line_at(u.span.start)) else {
                continue;
            };
            let is_test = symbol(&p).is_some_and(|s| is_test(&doc, s));
            if !is_test && known.insert(key(&p)) {
                users.push(self.name(&p, changed)?);
            }
        }
        let mut out = Vec::new();
        for (title, names) in [("calls", calls), ("types", types), ("used by", users)] {
            if names.is_empty() {
                continue;
            }
            out.push(match self.signatures {
                true => format!("  {title}:\n    {}", joined(names, "\n    ")),
                false => format!("  {title}: {}", joined(names, ", ")),
            });
        }
        out.push(self.tests(place)?);
        Ok(out)
    }

    fn name(&mut self, p: &Place, changed: Option<u64>) -> Result<String, String> {
        let mark = self.mark(p, changed)?;
        let mark = mark.map_or(String::new(), |m| format!(" ({m})"));
        let Some(s) = symbol(p) else {
            return Ok(mark);
        };
        if !self.signatures {
            return Ok(format!("{}{mark}", s.full));
        }
        let doc = self.overlay.doc(&p.path)?;
        let (_, head) = declaration(&doc, s);
        let place = format!(
            "{}:{}-{}",
            self.overlay.show(&p.path),
            s.lines.0 + 1,
            s.lines.1
        );
        Ok(format!("{place} {}: {head}{mark}", s.full))
    }

    /// Why the agent should look at this symbol. `changed` is the last change of the symbol that
    /// this one uses.
    fn mark(&mut self, p: &Place, changed: Option<u64>) -> Result<Option<String>, String> {
        let Some(s) = symbol(p) else { return Ok(None) };
        let doc = self.overlay.doc(&p.path)?;
        if self.is_mine(p, &doc, &s.full) {
            return Ok(Some("changed by you".into()));
        }
        let seen = self.seen;
        let looked = seen.call(&p.path, &s.full);
        Ok(match seen.is_current(&p.path, &doc, &s.full) {
            None => Some("not seen".into()),
            Some(false) => Some("changed by someone else".into()),
            Some(true) if changed > looked => Some("not looked at since your change".into()),
            Some(true) => None,
        })
    }

    fn tests(&mut self, place: &Place) -> Result<String, String> {
        if is_cpp(&place.path) {
            return Ok("  tests: not known for C++".into());
        }
        let found = tests(self.overlay, self.servers, std::slice::from_ref(place))?.found;
        if found.is_empty() {
            return Ok("  tests: none reach it".into());
        }
        let is_new = self.overlay.changed().next().is_some();
        let mut parts = Vec::new();
        for (state, title) in [
            (TestState::Failed, "FAILED"),
            (TestState::Passed, "passed"),
            (TestState::Old, "not run since the last change"),
            (TestState::Unknown, "not run"),
        ] {
            let has = |t: &&crate::links::Test| match self.memory.test_state(&name_of(t)) {
                TestState::Passed | TestState::Failed if is_new => state == TestState::Old,
                s => s == state,
            };
            let names: Vec<String> = found.iter().filter(has).map(|t| t.full.clone()).collect();
            if !names.is_empty() {
                parts.push(format!("{} {title}: {}", names.len(), joined(names, ", ")));
            }
        }
        Ok(format!("  tests: {}", parts.join("; ")))
    }
}
