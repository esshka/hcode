//! What an agent needs before it changes a symbol: the code, the types, the calls, the uses, and
//! the tests. For Rust and C++.

use std::collections::{BTreeMap, HashSet};
use std::path::PathBuf;

use anchor_mcp::doc::Doc;

use crate::cpp::is_cpp;
use crate::links::{Key, declaration, is_other_half, is_test, key, symbol, tests};
use crate::overlay::Overlay;
use crate::report::Output;
use crate::seen::Seen;
use crate::select::{Place, Sym, around, home};
use crate::servers::Servers;

/// The signature stands for a larger type or function.
const MAX_CODE: usize = 60;
/// The lines of all functions that the code calls.
const MAX_CALLED: usize = 250;
const SHORT: usize = 8;
const MAX_USES: usize = 30;
const MAX_TESTS: usize = 20;

fn code(path: PathBuf, doc: std::sync::Arc<Doc>, s: &Sym) -> Output {
    Output::Code {
        path,
        doc,
        title: Some(s.full.clone()),
        rows: (s.lines.0..s.lines.1).collect(),
        is_match: false,
    }
}

fn title(text: &str) -> Output {
    Output::Text(vec![format!("-- {text}")])
}

/// `places` are from `targets`. Types and functions that the agent saw are only names, if not
/// `is_full`.
pub fn context(
    overlay: &mut Overlay,
    servers: &mut Servers,
    seen: &Seen,
    places: &[Place],
    is_full: bool,
) -> Result<Vec<Output>, String> {
    let own: HashSet<Key> = places.iter().map(key).collect();
    let mut out = vec![title("code")];
    let mut used: BTreeMap<Key, Place> = BTreeMap::new();
    let mut uses: Vec<Place> = Vec::new();
    for p in places {
        let doc = overlay.doc(&p.path)?;
        out.extend(symbol(p).map(|s| code(p.path.clone(), doc, s)));
        for place in servers.definitions(overlay, p)? {
            used.insert(key(&place), place);
        }
        uses.extend(servers.refs(overlay, p)?);
    }
    // The declaration of a function is not code that it calls.
    let is_half = |p: &Place| places.iter().any(|o| is_other_half(o, p));
    let halves: Vec<Place> = used.values().filter(|p| is_half(p)).cloned().collect();
    used.retain(|_, p| !is_half(p));
    if !halves.is_empty() {
        out.push(title("its other part: the declaration, or the code"));
    }
    for p in &halves {
        let doc = overlay.doc(&p.path)?;
        out.extend(symbol(p).map(|s| code(p.path.clone(), doc, s)));
    }
    // A short function often only passes the work on, so the code behind it matters too.
    for p in used.clone().into_values() {
        let doc = overlay.doc(&p.path)?;
        let is_long = symbol(&p).is_some_and(|s| s.lines.1 - s.lines.0 > SHORT);
        let from_short = places
            .iter()
            .filter_map(symbol)
            .all(|s| s.lines.1 - s.lines.0 <= SHORT);
        let is_value = symbol(&p).is_some_and(|s| declaration(&doc, s).0 == "value");
        if is_long && from_short && is_value {
            for place in servers.definitions(overlay, &p)? {
                used.insert(key(&place), place);
            }
        }
    }
    used.retain(|k, _| !own.contains(k));
    // A member without code is in the class already, if the class is not too large to show.
    let is_member = |p: &Place, class: &Place| {
        let (Some(s), Some(c)) = (symbol(p), symbol(class)) else {
            return false;
        };
        let is_inside = c.node.start < s.node.start && s.node.end <= c.node.end;
        is_inside && s.body.is_none() && p.path == class.path && c.lines.1 - c.lines.0 <= MAX_CODE
    };
    let classes: Vec<Place> = used.values().filter(|p| is_cpp(&p.path)).cloned().collect();
    used.retain(|_, p| !classes.iter().any(|c| is_member(p, c)));
    let mut known = Vec::new();
    if !is_full {
        for (k, p) in &used {
            let doc = overlay.doc(&p.path)?;
            if let Some(s) = symbol(p)
                && declaration(&doc, s).0 != "container"
                && seen.is_current(&p.path, &doc, &s.full) == Some(true)
            {
                known.push((k.clone(), s.full.clone()));
            }
        }
    }
    used.retain(|k, _| !known.iter().any(|(o, _)| o == k));
    for (name, list) in declarations(overlay, used)? {
        if !list.is_empty() {
            out.push(title(name));
            out.extend(list);
        }
    }
    if !known.is_empty() {
        let names: Vec<String> = known.into_iter().map(|(_, n)| n).collect();
        let names = names.join(", ");
        out.push(title(&format!(
            "you saw this code, and it is the same: {names}. context(\"all\") shows it again"
        )));
    }
    out.extend(callers(overlay, &own, &uses)?);
    let (cpp, places): (Vec<Place>, Vec<Place>) =
        places.iter().cloned().partition(|p| is_cpp(&p.path));
    if !cpp.is_empty() {
        out.push(title(
            "tests: hcode does not know which ones reach C++ code. Name them: test(\"name\")",
        ));
    }
    if places.is_empty() {
        return Ok(out);
    }
    let tests = tests(overlay, servers, &places)?;
    let name = |t: &crate::links::Test| format!("{}::{}", overlay.show(&t.path), t.full);
    let shown: Vec<String> = tests.found.iter().take(MAX_TESTS).map(name).collect();
    let more = tests.found.len() - shown.len();
    out.push(title(match tests.found.is_empty() {
        true => "tests: found none that reach this code",
        false => "tests that reach this code, the closest first",
    }));
    out.push(Output::Text(shown));
    if more > 0 {
        out.push(Output::Text(vec![format!("and {more} more tests")]));
    }
    Ok(out)
}

/// The types, the functions, and the signatures of what is too large, each with a title.
fn declarations(
    overlay: &mut Overlay,
    used: BTreeMap<Key, Place>,
) -> Result<Vec<(&'static str, Vec<Output>)>, String> {
    let (mut types, mut functions, mut rows) = (Vec::new(), Vec::new(), Vec::new());
    let mut lines = 0;
    for p in used.into_values() {
        let Some(s) = symbol(&p) else { continue };
        let doc = overlay.doc(&p.path)?;
        let (kind, head) = declaration(&doc, s);
        let (a, b) = s.lines;
        let fits = b - a <= MAX_CODE;
        match kind {
            "container" => {}
            "type" if fits => types.push(code(p.path.clone(), doc, s)),
            "value" if fits && lines + b - a <= MAX_CALLED => {
                lines += b - a;
                functions.push(code(p.path.clone(), doc, s));
            }
            _ => rows.push(format!(
                "{}:{}-{b} {}: {head}",
                overlay.show(&p.path),
                a + 1,
                s.full
            )),
        }
    }
    let rows = (!rows.is_empty()).then_some(Output::Text(rows));
    Ok(vec![
        ("types", types),
        ("code that it calls", functions),
        (
            "signatures of other code that it uses",
            rows.into_iter().collect(),
        ),
    ])
}

/// The uses that are not in tests and not in the code itself.
fn callers(
    overlay: &mut Overlay,
    targets: &HashSet<Key>,
    uses: &[Place],
) -> Result<Vec<Output>, String> {
    let mut found: Vec<(PathBuf, usize)> = Vec::new();
    for p in uses {
        let doc = overlay.doc(&p.path)?;
        let line = doc.line_at(p.span.start);
        let inside = around(&p.path, &doc, line);
        let skip = inside.as_ref().is_some_and(|i| {
            targets.contains(&key(i)) || symbol(i).is_some_and(|s| is_test(&doc, s))
        });
        if !skip && !found.contains(&(p.path.clone(), line)) {
            found.push((p.path.clone(), line));
        }
    }
    let mut out = Vec::new();
    if !found.is_empty() {
        out.push(title("uses"));
    }
    for (path, line) in found.iter().take(MAX_USES) {
        let doc = overlay.doc(path)?;
        let name = home(&doc, *line);
        if let Some(Output::Code {
            path: p,
            title,
            rows,
            ..
        }) = out.last_mut()
            && (&*p, &*title) == (path, &name)
        {
            rows.push(*line);
            continue;
        }
        out.push(Output::Code {
            path: path.clone(),
            title: name,
            doc,
            rows: vec![*line],
            is_match: true,
        });
    }
    if found.len() > MAX_USES {
        let more = found.len() - MAX_USES;
        out.push(Output::Text(vec![format!(
            "and {more} more uses: see `refs`"
        )]));
    }
    Ok(out)
}
