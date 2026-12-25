//! A selection and a text to a new version of the file.

use std::ops::Range;
use std::path::Path;

use anchor_mcp::doc::Doc;
use anchor_mcp::edit::{Change as Splicing, Edit, Op, Proof, apply, plan};
use anchor_mcp::lang::{Lang, Splice};
use anchor_mcp::syntax;
use similar::{Algorithm, capture_diff_slices};

use crate::commit::Transaction;
use crate::script::Change;
use crate::select::{Kind, Place, Sym};

/// The new version of one file. All places are in it.
pub fn edit(doc: &Doc, path: &Path, places: &[&Place], change: &Change) -> Result<Doc, String> {
    let mut changes = Vec::new();
    for (index, place) in places.iter().enumerate() {
        changes.extend(one(doc, place, change, index)?);
    }
    finish(doc, path, changes)
}

/// Replaces these bytes.
pub fn splice(doc: &Doc, path: &Path, parts: Vec<(Range<usize>, String)>) -> Result<Doc, String> {
    let parts = parts.into_iter().enumerate();
    let changes = parts.map(|(i, (span, text))| splicing(doc, span, &text, i));
    finish(doc, path, changes.collect())
}

fn finish(doc: &Doc, path: &Path, mut changes: Vec<Splicing>) -> Result<Doc, String> {
    changes.sort_by_key(|c| (c.splice.span.start, !c.insert, c.index));
    let ends = |w: &[Splicing]| w[0].splice.span.end > w[1].splice.span.start;
    if changes.windows(2).any(ends) {
        return Err("two places of the selection overlap".into());
    }
    let (text, _) = apply(doc, &changes);
    Ok(Doc::after(doc, &text, &changes, path))
}

fn splicing(doc: &Doc, span: Range<usize>, text: &str, index: usize) -> Splicing {
    let text = text.replace("\r\n", "\n").replace('\n', doc.eol());
    Splicing {
        insert: span.is_empty(),
        splice: Splice { span, text },
        index,
        op: Op::Replace,
        moved: None,
    }
}

/// The lines `a..b` of the bytes, 0-based.
pub fn lines_of(doc: &Doc, span: &Range<usize>) -> (usize, usize) {
    if doc.lines.is_empty() {
        return (0, 0);
    }
    let last = doc.lines.len() - 1;
    let a = doc.line_at(span.start).min(last);
    let b = doc.line_at(span.end.max(span.start + 1) - 1).min(last);
    (a, b + 1)
}

fn one(doc: &Doc, place: &Place, change: &Change, index: usize) -> Result<Vec<Splicing>, String> {
    let (a, b) = lines_of(doc, &place.span);
    let at = match (&place.kind, a == b) {
        (Kind::Symbol(s), _) => symbol_at(doc, s),
        (_, true) => "0".to_string(),
        _ => doc.anchor_sum(a, b),
    };
    let edit = |op, at: String, find: Option<&str>, text: Option<&str>| {
        let edit = Edit {
            op,
            at,
            find: find.map(str::to_string),
            text: text.map(str::to_string),
        };
        let mut made = plan(doc, &Proof::Current, &[edit]).map_err(reason)?;
        made.iter_mut().for_each(|c| c.index = index);
        Ok::<_, String>(made)
    };
    let direct = |span: Range<usize>, text: &str| Ok(vec![splicing(doc, span, text, index)]);
    match (change, &place.kind) {
        (Change::Replace(t), Kind::Symbol(_) | Kind::Lines) => edit(Op::Replace, at, None, Some(t)),
        (Change::Replace(t), Kind::Body(s)) => {
            edit(Op::ReplaceBody, symbol_at(doc, s), None, Some(t))
        }
        (Change::Replace(t), _) => direct(place.span.clone(), t),
        (Change::Sub(old, new), kind) => {
            let mut made = edit(Op::Substitute, at, Some(old), Some(new)).map_err(|e| {
                e.replace("`find` does not occur", &format!("`{old}` does not occur"))
            })?;
            if !matches!(kind, Kind::Symbol(_)) {
                let inside =
                    |s: &Range<usize>| place.span.start <= s.start && s.end <= place.span.end;
                made.retain(|c| inside(&c.splice.span));
            }
            match made.is_empty() {
                true => Err(format!("`{old}` does not occur there as a whole word")),
                false => Ok(made),
            }
        }
        (Change::Before(t) | Change::After(t), Kind::Body(s)) => {
            let Some((a, b)) = inner_lines(doc, s)? else {
                return edit(Op::ReplaceBody, symbol_at(doc, s), None, Some(t));
            };
            let op = match change {
                Change::Before(_) => Op::InsertBefore,
                _ => Op::InsertAfter,
            };
            edit(op, doc.anchor_sum(a, b), None, Some(t))
        }
        (Change::Before(t), Kind::File { .. }) => edit(Op::InsertAfter, "0".into(), None, Some(t)),
        (Change::Before(t), _) => edit(Op::InsertBefore, at, None, Some(t)),
        (Change::After(t), _) => edit(Op::InsertAfter, at, None, Some(t)),
        (Change::Delete, Kind::Symbol(_) | Kind::Lines) => edit(Op::Delete, at, None, None),
        (Change::Delete, Kind::Body(_)) => match braces(doc, &place.span) {
            true => direct(place.span.start + 1..place.span.end - 1, ""),
            false => Err("a body without braces cannot be empty: use `replace`".into()),
        },
        (Change::Delete, _) => direct(place.span.clone(), ""),
        (Change::Create(_) | Change::Rename(_), _) => {
            Err("this step does not change the text of a file".into())
        }
    }
}

fn symbol_at(doc: &Doc, s: &Sym) -> String {
    format!("{}@{:08x}", s.full, doc.checksum(s.lines.0, s.lines.1))
}

fn braces(doc: &Doc, body: &Range<usize>) -> bool {
    let text = &doc.text[body.clone()];
    text.len() >= 2 && text.starts_with('{') && text.ends_with('}')
}

/// The lines of the code in a body. `None` if there is no code.
pub fn inner_lines(doc: &Doc, s: &Sym) -> Result<Option<(usize, usize)>, String> {
    let body = s.body.clone().ok_or("this symbol has no body")?;
    let (a, b) = lines_of(doc, &body);
    if braces(doc, &body) {
        return match b - a {
            1 if doc.text[body.start + 1..body.end - 1].trim().is_empty() => Ok(None),
            1 => Err("the body is on one line: use `replace`".into()),
            2 => Ok(None),
            _ => Ok(Some((a + 1, b - 1))),
        };
    }
    match doc.text[doc.lines[a].start..body.start].trim().is_empty() {
        true => Ok(Some((a, b))),
        false => Err("the body starts on the line of the declaration: use `replace`".into()),
    }
}

/// `anchor-mcp` names the edit and its own steps. The script has other names for them.
fn reason(e: String) -> String {
    let line = e.lines().next().unwrap_or_default();
    let line = line.split_once("`: ").map_or(line, |(_, rest)| rest);
    line.replace("a line anchor or `substitute`", "`find` or `sub`")
        .replace("a line anchor", "`find`")
        .replace("`replace_body`", "`body | replace`")
}

/// The changed lines of two versions, with their line ends.
pub fn hunks(old: &Doc, new: &Doc) -> Vec<(Range<usize>, Range<usize>)> {
    let lines = |d: &Doc| -> Vec<String> {
        let all = d.lines.iter();
        all.map(|l| d.text[l.start..l.next].to_string()).collect()
    };
    let ops = capture_diff_slices(Algorithm::Myers, &lines(old), &lines(new));
    ops.iter()
        .filter(|op| op.tag() != similar::DiffTag::Equal)
        .map(|op| (op.old_range(), op.new_range()))
        .collect()
}

/// Rejects a result with a new syntax error. `skip` is for the files that a compiler reads later.
pub fn check_syntax(
    t: &Transaction,
    show: impl Fn(&Path) -> String,
    skip: impl Fn(&Path) -> bool,
) -> Result<(), String> {
    let mut problems = Vec::new();
    for f in t.files.iter().filter(|f| !skip(&f.path)) {
        let Some(new) = &f.new else { continue };
        let moved = f.from.as_ref().and_then(|from| {
            let source = t.files.iter().find(|s| s.path == *from)?;
            source.old.as_ref()
        });
        let empty = Doc::new(String::new(), &f.path);
        let old = f.old.as_ref().or(moved).map_or(&empty, |s| &s.doc);
        let bytes = |d: &Doc, r: &Range<usize>| {
            let at = |i: usize| d.lines.get(i).map_or(d.text.len(), |l| l.start);
            at(r.start)..at(r.end)
        };
        let all = hunks(old, &new.doc);
        let changes: Vec<Splicing> = all
            .iter()
            .enumerate()
            .map(|(index, (o, n))| Splicing {
                splice: Splice {
                    span: bytes(old, o),
                    text: new.doc.text[bytes(&new.doc, n)].to_string(),
                },
                insert: o.is_empty(),
                index,
                op: Op::Replace,
                moved: None,
            })
            .collect();
        let spans: Vec<_> = all.iter().map(|(_, n)| bytes(&new.doc, n)).collect();
        if let Err(e) = syntax::check(old, &new.doc, &changes, &spans) {
            problems.push(format!("{}: {e}", show(&f.path)));
        }
    }
    match problems.is_empty() {
        true => Ok(()),
        false => Err(problems.join("\n")),
    }
}

pub fn is_rust(path: &Path) -> bool {
    Lang::from_path(path) == Some(Lang::Rust)
}
