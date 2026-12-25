//! Sources and the steps that make a selection smaller or larger.

use std::collections::HashSet;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anchor_mcp::doc::Doc;
use anchor_mcp::edit::find_symbol;
use anchor_mcp::lang::{Lang, Symbol};
use regex::Regex;

use crate::change::{is_rust, lines_of};
use crate::cpp::is_cpp;
use crate::overlay::{Located, Overlay};
use crate::par;
use crate::script::{Source, Step};

#[derive(Debug, Clone, PartialEq)]
pub struct Sym {
    pub full: String,
    pub name: String,
    pub node: Range<usize>,
    pub body: Option<Range<usize>>,
    /// 0-based, `start..end`, with the comments above the symbol.
    pub lines: (usize, usize),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Symbol(Sym),
    Body(Sym),
    Text,
    Lines,
    File { is_link: bool },
    Dir,
    Missing,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Place {
    pub path: PathBuf,
    pub span: Range<usize>,
    pub kind: Kind,
}

#[derive(Debug, Default)]
pub struct Selection {
    pub places: Vec<Place>,
    /// The script says that it wants more than one place.
    pub many: bool,
}

const MAX_LIST: usize = 12;

impl Selection {
    /// `a.rs:3, a.rs:9, b.rs:1 and 4 more`
    pub fn list(&self, overlay: &mut Overlay) -> String {
        let shown: Vec<String> = self
            .places
            .iter()
            .take(MAX_LIST)
            .map(|p| {
                let name = overlay.show(&p.path);
                match overlay.doc(&p.path) {
                    Ok(doc) => format!("{name}:{}", doc.line_at(p.span.start) + 1),
                    Err(_) => name,
                }
            })
            .collect();
        let more = match self.places.len().saturating_sub(MAX_LIST) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        shown.join(", ") + &more
    }
}

pub fn place_of(path: &Path, doc: &Doc, s: &Symbol) -> Place {
    Place {
        path: path.to_path_buf(),
        span: doc.lines[s.start].start..doc.lines[s.end - 1].next,
        kind: Kind::Symbol(Sym {
            full: s.full_name(),
            name: s.name.clone(),
            node: s.node.clone(),
            body: s.body.clone(),
            lines: (s.start, s.end),
        }),
    }
}

pub fn source(overlay: &mut Overlay, source: &Source) -> Result<Selection, String> {
    let places = match source {
        Source::Sym(name) => vec![symbol(overlay, name)?],
        Source::File(path) => vec![file(overlay, path)?],
        Source::Find(text, glob) => search(overlay, &Pattern::Text(text), glob.as_deref(), None)?,
        Source::Help(_) | Source::Map(_) | Source::Test(_) => Vec::new(),
        Source::Match(re, glob) => search(overlay, &Pattern::Regex(re), glob.as_deref(), None)?,
    };
    Ok(Selection {
        places,
        many: false,
    })
}

fn file(overlay: &mut Overlay, path: &str) -> Result<Place, String> {
    let is_link = overlay.ws.is_link(path);
    let (path, span, kind) = match overlay.locate(path)? {
        Located::File(p) => {
            let size = overlay.doc(&p)?.text.len();
            (p, 0..size, Kind::File { is_link })
        }
        Located::Dir(p) => (p, 0..0, Kind::Dir),
        Located::Missing(p) => (p, 0..0, Kind::Missing),
    };
    Ok(Place { path, span, kind })
}

fn symbol(overlay: &mut Overlay, query: &str) -> Result<Place, String> {
    if let Some((path, name)) = query.split_once("::")
        && Lang::from_path(Path::new(path)).is_some()
    {
        let Located::File(real) = overlay.locate(path)? else {
            return Err(format!("{path}: no such file"));
        };
        let doc = overlay.doc(&real)?;
        if is_cpp(&real) {
            let all = doc.parsed().map_or(Vec::new(), |p| p.find(name));
            let all: Vec<Place> = all.iter().map(|s| place_of(&real, &doc, s)).collect();
            if all.len() > 1 {
                return definition(&all).ok_or_else(|| overloads(overlay, name, &all));
            }
        }
        let count = doc.parsed().map_or(0, |p| p.find(name).len());
        return match find_symbol(&doc, name) {
            Ok(s) => Ok(place_of(&real, &doc, s)),
            Err(_) if count == 0 => {
                let near = similar_names(&[(real, doc)], name);
                Err(format!("no symbol `{name}` in {path}{near}"))
            }
            Err(e) => Err(e),
        };
    }
    // The last word of the name is in each file that has the symbol.
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let last = query.trim_end_matches(|c| !word(c));
    let last = last.rsplit(|c| !word(c)).next().unwrap_or_default();
    let files = overlay.having(None, None, |t| t.contains(last))?;
    let mut found = Vec::new();
    parse_all(&files);
    for (path, doc) in &files {
        let all = doc.parsed().map_or(&[][..], |p| &p.symbols);
        let all = all.iter().filter(|s| s.matches(query).is_some());
        found.extend(all.map(|s| place_of(path, doc, s)));
    }
    if found.is_empty()
        && let Some((module, name)) = query.split_once("::")
    {
        // A Rust path such as `store::load`, where `store` is a file.
        for (path, doc) in &files {
            let is_name = |n: Option<&std::ffi::OsStr>| n.is_some_and(|n| n == module);
            let is_module = is_rust(path)
                && (is_name(path.file_stem()) || is_name(path.parent().and_then(Path::file_name)));
            let all = doc.parsed().filter(|_| is_module).map(|p| p.find(name));
            found.extend(all.into_iter().flatten().map(|s| place_of(path, doc, s)));
        }
    }
    if let Some(p) = definition(&found) {
        return Ok(p);
    }
    match found.len() {
        1 => Ok(found.remove(0)),
        0 => {
            let all = overlay.having(None, None, |_| true)?;
            parse_all(&all);
            let near = similar_names(&all, query);
            Err(format!("no symbol `{query}`{near}"))
        }
        _ if has_overloads(&found) => Err(overloads(overlay, query, &found)),
        n => {
            let names = found.iter().take(MAX_LIST).map(|p| match &p.kind {
                Kind::Symbol(s) => format!("\n  {}::{}", overlay.show(&p.path), s.full),
                _ => String::new(),
            });
            let names: String = names.collect();
            let more = match n.saturating_sub(MAX_LIST) {
                0 => String::new(),
                n => format!("\n  and {n} more"),
            };
            Err(format!(
                "`{query}` is the name of {n} symbols. Use one of:{names}{more}"
            ))
        }
    }
}

/// Each `Doc` keeps its symbols, so the next question about them is free.
fn parse_all(files: &[(PathBuf, Arc<Doc>)]) {
    par::map(files, 8, |(_, doc)| doc.parsed().is_some());
}

/// A C++ function has a declaration too, often in a header. The one place with the code is the
/// function.
fn definition(found: &[Place]) -> Option<Place> {
    let full = |p: &Place| match &p.kind {
        Kind::Symbol(s) => (s.full.clone(), s.body.is_some()),
        _ => (String::new(), false),
    };
    let mut code = found.iter().filter(|p| full(p).1);
    let first = code.next()?;
    let is_same = |p: &Place| is_cpp(&p.path) && full(p).0 == full(first).0;
    (code.next().is_none() && found.iter().all(is_same)).then(|| first.clone())
}

/// Two functions with one name in one file, so that a path does not select one of them.
fn has_overloads(found: &[Place]) -> bool {
    let mut known = HashSet::new();
    let mut names = found.iter().filter_map(|p| match &p.kind {
        Kind::Symbol(s) if is_cpp(&p.path) => Some((&p.path, &s.full)),
        _ => None,
    });
    names.any(|n| !known.insert(n))
}

fn overloads(overlay: &mut Overlay, name: &str, found: &[Place]) -> String {
    let mut rows = String::new();
    for p in found.iter().take(MAX_LIST) {
        if let (Kind::Symbol(s), Ok(doc)) = (&p.kind, overlay.doc(&p.path)) {
            let line = doc.line_at(s.node.start);
            let show = overlay.show(&p.path);
            rows += &format!("\n  {show}:{} {}", line + 1, doc.line(line).trim());
        }
    }
    let more = match found.len().saturating_sub(MAX_LIST) {
        0 => String::new(),
        n => format!("\n  and {n} more"),
    };
    format!(
        "`{name}` is the name of {} symbols:{rows}{more}\nSelect one with a part of its line: find(\"text\", \"path\") | up",
        found.len()
    )
}

const MAX_SIMILAR: usize = 5;

fn similar_names(files: &[(PathBuf, Arc<Doc>)], query: &str) -> String {
    let last = |n: &str| n.rsplit([':', '.', '#']).next().unwrap_or(n).to_lowercase();
    let want = last(query);
    let mut near: Vec<(usize, String)> = Vec::new();
    for (_, doc) in files {
        for s in doc.parsed().map_or(&[][..], |p| &p.symbols) {
            let name = last(&s.name);
            let far = distance(&want, &name);
            let is_near = far <= (want.chars().count() / 3).max(1);
            if is_near || want.len() > 2 && name.contains(&want) {
                near.push((far, s.full_name()));
            }
        }
    }
    near.sort();
    near.dedup();
    let names: Vec<_> = near.into_iter().take(MAX_SIMILAR).map(|(_, n)| n).collect();
    match names.is_empty() {
        true => String::new(),
        false => format!(". Similar: {}", names.join(", ")),
    }
}

/// The number of letters to change, add, or remove.
fn distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.chars().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, y) in b.iter().enumerate() {
            let change = diagonal + usize::from(x != *y);
            diagonal = row[j + 1];
            row[j + 1] = change.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

enum Pattern<'p> {
    Text(&'p str),
    Regex(&'p Regex),
}

impl Pattern<'_> {
    fn is_in(&self, text: &str) -> bool {
        match self {
            Pattern::Text(t) => text.contains(*t) || text.contains(&t.replace('\n', "\r\n")),
            Pattern::Regex(re) => re.is_match(text),
        }
    }

    fn matches(&self, doc: &Doc, span: Range<usize>) -> Vec<Range<usize>> {
        let text = &doc.text[span.clone()];
        let found: Vec<Range<usize>> = match self {
            Pattern::Text(t) => {
                let t = t.replace("\r\n", "\n").replace('\n', doc.eol());
                let all = text.match_indices(&t);
                all.map(|(i, m)| i..i + m.len()).collect()
            }
            Pattern::Regex(re) => {
                let all = re.find_iter(text).map(|m| m.range());
                all.filter(|r| !r.is_empty()).collect()
            }
        };
        let place = |r: Range<usize>| span.start + r.start..span.start + r.end;
        found.into_iter().map(place).collect()
    }
}

fn search(
    overlay: &mut Overlay,
    pattern: &Pattern,
    glob: Option<&str>,
    dir: Option<&Path>,
) -> Result<Vec<Place>, String> {
    let files = overlay.having(glob, dir, |t| pattern.is_in(t))?;
    let all = files.iter().flat_map(|(path, doc)| {
        let found = pattern.matches(doc, 0..doc.text.len()).into_iter();
        found.map(|span| Place {
            path: path.clone(),
            span,
            kind: Kind::Text,
        })
    });
    Ok(all.collect())
}

/// A step that changes the selection only. `refs` is in `servers.rs`.
pub fn narrow(overlay: &mut Overlay, from: Selection, step: &Step) -> Result<Selection, String> {
    let many = from.many;
    match step {
        Step::All => return Ok(Selection { many: true, ..from }),
        Step::Expect(n) if *n == from.places.len() => {
            return Ok(Selection { many: true, ..from });
        }
        Step::Expect(n) => {
            let (count, list) = (from.places.len(), from.list(overlay));
            return Err(format!("expected {n} places, found {count}: {list}"));
        }
        _ => {}
    }
    let mut places: Vec<Place> = Vec::new();
    let mut known = HashSet::new();
    for p in &from.places {
        let found = match (step, &p.kind) {
            (Step::Find(t), Kind::Dir) => search(overlay, &Pattern::Text(t), None, Some(&p.path))?,
            (Step::Match(re), Kind::Dir) => {
                search(overlay, &Pattern::Regex(re), None, Some(&p.path))?
            }
            _ => {
                let doc = text_of(overlay, p)?;
                inside(&doc, p, step)?
            }
        };
        for place in found {
            // Two matches can have the same line or the same symbol.
            if known.insert((place.path.clone(), place.span.start, place.span.end)) {
                places.push(place);
            }
        }
    }
    // These two can find more places than the script allowed before.
    let more = matches!(step, Step::Find(_) | Step::Match(_));
    Ok(Selection {
        places,
        many: many && !more,
    })
}

/// The file of a place, or the reason why it has no text.
pub fn text_of(overlay: &mut Overlay, p: &Place) -> Result<Arc<Doc>, String> {
    let name = overlay.show(&p.path);
    match p.kind {
        Kind::Dir => Err(format!(
            "{name} is a directory: use `outline`, `find`, or `match`"
        )),
        Kind::Missing => Err(format!("{name}: no such file")),
        _ => overlay.doc(&p.path),
    }
}

fn inside(doc: &Doc, p: &Place, step: &Step) -> Result<Vec<Place>, String> {
    let place = |span: Range<usize>, kind: Kind| Place {
        path: p.path.clone(),
        span,
        kind,
    };
    let texts = |found: Vec<Range<usize>>| {
        let all = found.into_iter().map(|span| place(span, Kind::Text));
        all.collect()
    };
    let rows = |a: usize, b: usize| place(doc.lines[a].start..doc.lines[b - 1].next, Kind::Lines);
    Ok(match step {
        Step::Body => match &p.kind {
            Kind::Symbol(s) => {
                let body = s.body.clone();
                let body = body.ok_or_else(|| format!("`{}` has no body", s.full))?;
                vec![place(body, Kind::Body(s.clone()))]
            }
            _ => return Err("`body` needs a symbol before it: use `sym(name)` or `up`".into()),
        },
        Step::Find(t) => texts(Pattern::Text(t).matches(doc, p.span.clone())),
        Step::Match(re) => texts(Pattern::Regex(re).matches(doc, p.span.clone())),
        Step::Line if doc.lines.is_empty() => Vec::new(),
        Step::Line => {
            let (a, b) = lines_of(doc, &p.span);
            vec![rows(a, b)]
        }
        Step::Up => up(doc, p).into_iter().collect(),
        Step::Span(first, last) => {
            let (a, b) = lines_of(doc, &p.span);
            let starts: Vec<usize> = (a..b).filter(|i| doc.line(*i).contains(first)).collect();
            let start = match starts[..] {
                [one] => one,
                [] => return Err(format!("no line with `{first}`")),
                _ => {
                    let list: Vec<_> = starts.iter().map(|i| (i + 1).to_string()).collect();
                    let list = list.join(", ");
                    return Err(format!("`{first}` is on more than one line: {list}"));
                }
            };
            let mut ends = (start + 1..b).filter(|i| doc.line(*i).contains(last));
            let end = ends
                .next()
                .ok_or_else(|| format!("no line with `{last}` after line {}", start + 1))?;
            vec![rows(start, end + 1)]
        }
        _ => return Err("this step does not change a selection".into()),
    })
}

/// The smallest symbol around a place.
fn up(doc: &Doc, p: &Place) -> Option<Place> {
    let (a, b) = lines_of(doc, &p.span);
    let is_around = |s: &&Symbol| match &p.kind {
        Kind::Symbol(inner) => {
            s.node.start <= inner.node.start && inner.node.end <= s.node.end && s.node != inner.node
        }
        _ => s.start <= a && b <= s.end,
    };
    let all = doc.parsed()?.symbols.iter().filter(is_around);
    let s = all.min_by_key(|s| (s.end - s.start, s.node.len()))?;
    Some(place_of(&p.path, doc, s))
}

/// The smallest symbol around a line.
pub fn around(path: &Path, doc: &Doc, line: usize) -> Option<Place> {
    let s = doc.parsed()?.enclosing(line)?;
    Some(place_of(path, doc, s))
}

/// The full name of the smallest symbol around a line.
pub fn home(doc: &Doc, line: usize) -> Option<String> {
    Some(doc.parsed()?.enclosing(line)?.full_name())
}
