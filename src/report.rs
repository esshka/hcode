//! The text of an answer, with its size limit.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anchor_mcp::doc::Doc;

use crate::change::hunks;
use crate::commit::{FileChange, Transaction};
use crate::seen::Shown;
use crate::select::home;

pub const DEFAULT_BUDGET: usize = 8000;
// ponytail: 3 bytes for each token is a safe estimate for code, not a tokenizer.
const BYTES_PER_TOKEN: usize = 3;
/// A smaller answer cannot say what is missing.
const MIN_BYTES: usize = 600;
/// The space for the list of what is missing.
const REST: usize = 300;
const MAX_LINE: usize = 1000;
const MAX_PLACES: usize = 12;

pub enum Output {
    Text(Vec<String>),
    Code {
        path: PathBuf,
        doc: Arc<Doc>,
        title: Option<String>,
        /// 0-based.
        rows: Vec<usize>,
        /// These are matches, and a long line is cut.
        is_match: bool,
    },
}

struct Row {
    text: String,
    /// The output and the line of the file.
    from: Option<(usize, usize)>,
}

type Show<'s> = &'s dyn Fn(&Path) -> String;

fn code_row(doc: &Doc, i: usize, cut: bool) -> String {
    let line = doc.line(i);
    let end = line.char_indices().nth(MAX_LINE).filter(|_| cut);
    match end {
        Some((at, _)) => {
            let more = line.len() - at;
            format!("{}|{}[+{more} bytes]", i + 1, &line[..at])
        }
        None => format!("{}|{line}", i + 1),
    }
}

/// `head` comes first, because it has the errors and the result of the check.
pub fn render(
    show: Show,
    head: &[String],
    outputs: &[Output],
    budget: Option<usize>,
) -> (String, Vec<Shown>) {
    let mut rows: Vec<Row> = Vec::new();
    let plain = |text: &str| Row {
        text: text.to_string(),
        from: None,
    };
    rows.extend(head.iter().flat_map(|h| h.lines()).map(plain));
    let mut file = None;
    for (index, output) in outputs.iter().enumerate() {
        match output {
            Output::Text(lines) => {
                rows.extend(lines.iter().map(|l| plain(l)));
                file = None;
            }
            Output::Code {
                path,
                doc,
                title,
                rows: code,
                is_match,
            } => {
                // The titles go with their first line, so a line is never below a wrong title.
                let mut titles = String::new();
                if file != Some(path) {
                    titles += &format!("{}\n", show(path));
                    file = Some(path);
                }
                if let Some(title) = title {
                    titles += &format!("# {title}\n");
                }
                for &i in code {
                    let line = code_row(doc, i, *is_match);
                    rows.push(Row {
                        text: std::mem::take(&mut titles) + &line,
                        from: Some((index, i)),
                    });
                }
                rows.extend((!titles.is_empty()).then(|| plain(&(titles + "(empty)"))));
            }
        }
    }
    let total = budget.unwrap_or(DEFAULT_BUDGET);
    let total = total.saturating_mul(BYTES_PER_TOKEN).max(MIN_BYTES);
    let size: usize = rows.iter().map(|r| r.text.len() + 1).sum();
    let limit = if size <= total { total } else { total - REST };
    let mut used = 0;
    let fits = |r: &&Row| {
        used += r.text.len() + 1;
        used <= limit
    };
    let count = rows.iter().take_while(fits).count();
    let mut text: Vec<String> = rows[..count].iter().map(|r| r.text.clone()).collect();
    if count < rows.len() {
        text.push(missing(show, outputs, &rows[count..]));
    }
    let shown = outputs.iter().enumerate().filter_map(|(index, o)| {
        let Output::Code { path, doc, .. } = o else {
            return None;
        };
        let mine = rows[..count].iter().filter_map(|r| r.from);
        Some(Shown {
            path: path.clone(),
            doc: doc.clone(),
            rows: mine.filter(|(o, _)| *o == index).map(|(_, i)| i).collect(),
        })
    });
    let shown = shown.collect();
    (text.join("\n"), shown)
}

fn missing(show: Show, outputs: &[Output], rest: &[Row]) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut plain = 0;
    let mut at = 0;
    while at < rest.len() {
        let Some((index, first)) = rest[at].from else {
            plain += 1;
            at += 1;
            continue;
        };
        let mine = rest[at..].iter().map_while(|r| r.from);
        let mine: Vec<usize> = mine.take_while(|(o, _)| *o == index).map(|r| r.1).collect();
        at += mine.len();
        let Output::Code { path, is_match, .. } = &outputs[index] else {
            continue;
        };
        let name = show(path);
        parts.push(match is_match {
            true => format!("{} matches in {name}", mine.len()),
            false => format!(
                "file(\"{name}\") | lines({}, {})",
                first + 1,
                mine[mine.len() - 1] + 1
            ),
        });
    }
    if plain > 0 {
        parts.insert(0, format!("{plain} lines"));
    }
    let mut out = "not shown (budget): ".to_string();
    for (i, part) in parts.iter().enumerate() {
        if out.len() + part.len() + 20 > REST {
            out += &format!("and {} more", parts.len() - i);
            break;
        }
        out += part;
        out += if i + 1 < parts.len() { "; " } else { "" };
    }
    out
}

/// One line for each changed file.
pub fn changes(show: Show, t: &Transaction) -> Vec<String> {
    let moved = |p: &PathBuf| t.files.iter().any(|f| f.from.as_ref() == Some(p));
    let mut out = Vec::new();
    for f in &t.files {
        let name = show(&f.path);
        match (&f.old, &f.new) {
            (_, None) if moved(&f.path) => {}
            (_, None) => out.push(format!("{name}: removed")),
            (Some(old), Some(new)) => {
                out.push(format!("{name}: {}", places(&old.doc, &new.doc)));
            }
            (None, Some(new)) => out.push(match source(t, f) {
                Some((from, old)) => {
                    let places = match old.raw() == new.doc.raw() {
                        true => String::new(),
                        false => format!(": {}", places(old, &new.doc)),
                    };
                    format!("{name}: moved from {}{places}", show(from))
                }
                None => format!("{name}: created, {} lines", new.doc.lines.len()),
            }),
        }
    }
    out
}

/// The file before its move.
fn source<'t>(t: &'t Transaction, f: &'t FileChange) -> Option<(&'t PathBuf, &'t Doc)> {
    let from = f.from.as_ref()?;
    let old = t.files.iter().find(|s| s.path == *from)?.old.as_ref()?;
    Some((from, &old.doc))
}

fn places(old: &Doc, new: &Doc) -> String {
    let all: Vec<String> = hunks(old, new).iter().map(|(_, n)| place(new, n)).collect();
    let shown = all[..all.len().min(MAX_PLACES)].join(", ");
    match all.len().saturating_sub(MAX_PLACES) {
        0 => shown,
        n => format!("{shown} and {n} more"),
    }
}

fn place(new: &Doc, rows: &Range<usize>) -> String {
    let lines = match rows.len() {
        0 if rows.start == 0 => return "deleted at the start".into(),
        0 => return format!("deleted after {}", rows.start),
        1 => format!("{}", rows.start + 1),
        _ => format!("{}-{}", rows.start + 1, rows.end),
    };
    // The first line of an insert is often empty, and is then not in the symbol.
    let code = rows.clone().find(|i| !new.line(*i).trim().is_empty());
    match code.and_then(|i| home(new, i)) {
        Some(name) => format!("{lines} {name}"),
        None => lines,
    }
}

/// The changed lines of each file: `-` with old numbers, `+` with new numbers.
pub fn difference(show: Show, t: &Transaction) -> Vec<String> {
    let mut out = Vec::new();
    for f in &t.files {
        let empty = Doc::new(String::new(), &f.path);
        let moved = source(t, f);
        let old = f.old.as_ref().map(|s| &*s.doc);
        let old = old.or(moved.map(|(_, d)| d)).unwrap_or(&empty);
        let name = show(&f.path);
        out.push(match (&f.new, moved) {
            (None, _) => {
                out.push(format!("{name}: removed"));
                continue;
            }
            (_, Some((from, _))) => format!("{name}: moved from {}", show(from)),
            _ if f.old.is_none() => format!("{name}: created"),
            _ => name,
        });
        let new = f.new.as_ref().map_or(&empty, |s| &*s.doc);
        for (o, n) in hunks(old, new) {
            out.extend(o.map(|i| format!("-{}", code_row(old, i, true))));
            out.extend(n.map(|i| format!("+{}", code_row(new, i, true))));
        }
    }
    out
}
