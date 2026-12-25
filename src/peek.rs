//! `peek`: values of the code while its tests run. A probe goes into the code, and out again.

use std::ops::Range;
use std::path::Path;
use std::sync::LazyLock;

use anchor_mcp::doc::Doc;
use regex::Regex;

use crate::change::{is_rust, lines_of, splice};
use crate::links::Test;
use crate::overlay::Overlay;
use crate::select::{Kind, Place, text_of};

/// The variable with the path of the file for the values. The probe does not use stdout, because
/// a test can start a program and read its output.
pub const VARIABLE: &str = "HCODE_PEEK";
const END_OF_ID: char = '\u{1f}';
const END_OF_VALUE: char = '\u{1e}';
const MAX_ROWS: usize = 20;
const MAX_VALUE: usize = 300;

#[derive(Debug)]
pub struct Peek {
    pub place: Place,
    /// Empty: the result of the selected expression.
    pub values: Vec<String>,
    /// The values are code for a temporary test in the module of the place.
    pub is_eval: bool,
}

/// What `insert` added to the code.
#[derive(Debug, Default)]
pub struct Probes {
    /// A name for each value.
    pub names: Vec<String>,
    /// The temporary tests of `eval`.
    pub evals: Vec<Test>,
}

/// Code that writes a value. It is on one line, so the line numbers of the file stay correct.
fn probe(id: usize, value: &str) -> String {
    let form = r#""{}\u{1f}{}\u{1e}""#;
    format!(
        "{{ let hcode_value = ::std::format!(\"{{:?}}\", &({value})); \
         if let Some(p) = ::std::env::var_os(\"{VARIABLE}\") {{ \
         if let Ok(mut f) = ::std::fs::OpenOptions::new().append(true).open(p) {{ \
         let _ = ::std::io::Write::write_all(&mut f, \
         ::std::format!({form}, {id}, hcode_value).as_bytes()); }} }} }}"
    )
}

/// True if the bytes are exactly one call, macro, or operation.
fn is_call(doc: &Doc, span: &Range<usize>) -> bool {
    let node = doc.parsed().and_then(|p| {
        let root = p.root();
        root.descendant_for_byte_range(span.start, span.end)
    });
    node.is_some_and(|n| {
        let kinds = ["call_expression", "macro_invocation", "binary_expression"];
        n.byte_range() == *span && kinds.contains(&n.kind())
    })
}

/// The end of the module around the place, and the names of the modules in this file.
fn module_of(doc: &Doc, place: &Place) -> (usize, Vec<String>) {
    let span = match &place.kind {
        Kind::Symbol(s) | Kind::Body(s) => &s.node,
        _ => &place.span,
    };
    let mut end = doc.text.len();
    let mut names = Vec::new();
    let Some(parsed) = doc.parsed() else {
        return (end, names);
    };
    let root = parsed.root();
    let mut node = root.descendant_for_byte_range(span.start, span.end);
    while let Some(n) = node {
        let parts = (n.child_by_field_name("name"), n.child_by_field_name("body"));
        if let ("mod_item", (Some(name), Some(body))) = (n.kind(), parts) {
            if names.is_empty() {
                end = body.end_byte() - 1;
            }
            names.insert(0, doc.text[name.byte_range()].to_string());
        }
        node = n.parent();
    }
    (end, names)
}

/// A test that writes these values. Each value has its own lines, so a message of the compiler
/// shows it without the probe.
fn eval_test(name: &str, values: &[(usize, &String)]) -> String {
    let all = values.iter().map(|(id, value)| {
        // Without the braces, a value can borrow from a temporary one.
        let (open, close) = match value.contains(';') {
            true => ("({", "})"),
            false => ("(", ")"),
        };
        let probe = probe(*id, "&hcode_it");
        format!("match {open}\n{value}\n{close} {{ hcode_it =>\n{probe}\n}}\n")
    });
    let all: String = all.collect();
    // The full path: a file can have a different `test`, such as the one of `tokio`.
    format!("\n#[::std::prelude::v1::test] #[allow(warnings)] fn {name}() {{\n{all}}}\n")
}
/// The line of code without the probes, for a message of the compiler.
pub fn clean(line: &str) -> String {
    static PROBE: LazyLock<Regex> = LazyLock::new(|| {
        let end = r"hcode_value\)\.as_bytes\(\)\); \} \} \} ?";
        Regex::new(&format!(r"\{{ let hcode_value = .*?{end}")).expect("a valid pattern")
    });
    static RESULT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\(match (.*?) \{ hcode_it => \{ hcode_it \} \}\)").expect("a valid pattern")
    });
    let line = PROBE.replace_all(line, "");
    RESULT.replace_all(&line, "$1").into_owned()
}
/// A value on one line, as its name in the answer.
pub fn one_line(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Puts the probes into the overlay.
pub fn insert(overlay: &mut Overlay, peeks: &[Peek]) -> Result<Probes, String> {
    let Probes {
        mut names,
        mut evals,
    } = Probes::default();
    let mut files: Vec<(&Path, Vec<_>)> = Vec::new();
    for peek in peeks {
        let place = &peek.place;
        let doc = text_of(overlay, place)?;
        let mut name = |at: Option<usize>, value: &str| {
            let one_line = one_line(value);
            names.push(match at {
                Some(at) => {
                    let line = doc.line_at(at) + 1;
                    format!("{}:{line} {one_line}", overlay.show(&place.path))
                }
                None => one_line,
            });
            names.len() - 1
        };
        let part = if peek.is_eval {
            if !is_rust(&place.path) {
                return Err("`eval` is for Rust and C++ only".into());
            }
            let (end, mut full) = module_of(&doc, place);
            let test = format!("hcode_eval_{}", evals.len());
            let values: Vec<_> = peek.values.iter().map(|v| (name(None, v), v)).collect();
            let text = eval_test(&test, &values);
            full.push(test);
            evals.push(Test {
                path: place.path.clone(),
                full: full.join("::"),
            });
            (end..end, text)
        } else if peek.values.is_empty() {
            if place.kind != Kind::Text {
                return Err("`peek` needs a value here, for example peek(\"x\"). Without one, select an expression with `find`".into());
            }
            let text = &doc.text[place.span.clone()];
            let probe = probe(name(Some(place.span.start), text), "&hcode_it");
            let new = format!("(match {text} {{ hcode_it => {{ {probe} hcode_it }} }})");
            (place.span.clone(), new)
        } else {
            let at = match &place.kind {
                Kind::Symbol(s) | Kind::Body(s) => {
                    let body = s.body.as_ref();
                    let body = body.filter(|b| doc.text[b.start..].starts_with('{'));
                    body.ok_or_else(|| format!("`{}` has no code", s.full))?
                        .start
                        + 1
                }
                _ => {
                    let (a, _) = lines_of(&doc, &place.span);
                    let line = doc.line(a);
                    doc.lines[a].start + line.len() - line.trim_start().len()
                }
            };
            let is_call = place.kind == Kind::Text && is_call(&doc, &place.span);
            let at = if is_call { place.span.start } else { at };
            let probes = peek.values.iter().map(|v| probe(name(Some(at), v), v));
            let probes = probes.collect::<Vec<_>>().join(" ");
            match is_call {
                // In a closure, the values exist only here and not at the start of the line.
                true => {
                    let text = &doc.text[place.span.clone()];
                    (place.span.clone(), format!("{{ {probes} {text} }}"))
                }
                false => (at..at, probes + " "),
            }
        };
        match files.iter_mut().find(|(p, _)| *p == place.path) {
            Some((_, parts)) => parts.push(part),
            None => files.push((&place.path, vec![part])),
        }
    }
    for (path, parts) in files {
        let doc = overlay.doc(path)?;
        overlay.put(path, splice(&doc, path, parts)?)?;
    }
    Ok(Probes { names, evals })
}

/// The values in the sequence of the run. Equal values one after the other are one row.
pub fn rows(names: &[String], text: &str) -> Vec<String> {
    let mut all: Vec<(String, usize)> = Vec::new();
    for part in text.split(END_OF_VALUE) {
        let Some((id, value)) = part.split_once(END_OF_ID) else {
            continue;
        };
        let name = id.parse().ok().and_then(|i: usize| names.get(i));
        let cut = value.char_indices().nth(MAX_VALUE).map(|(i, _)| i);
        let value = match cut {
            Some(i) => format!("{}[+{} bytes]", &value[..i], value.len() - i),
            None => value.to_string(),
        };
        let row = format!("{} = {value}", name.map_or("?", |n| n));
        match all.last_mut() {
            Some((last, count)) if *last == row => *count += 1,
            _ => all.push((row, 1)),
        }
    }
    let more = all.len().saturating_sub(MAX_ROWS);
    let shown = all.into_iter().take(MAX_ROWS).map(|(row, n)| match n {
        1 => row,
        n => format!("{row} ({n} times)"),
    });
    let mut out: Vec<String> = shown.collect();
    if more > 0 {
        out.push(format!("and {more} more values"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_of_a_run() {
        let names = ["a.rs:1 x".to_string(), "a.rs:2 y".to_string()];
        let long = "z".repeat(MAX_VALUE + 5);
        let text = format!("0\u{1f}1\u{1e}0\u{1f}1\u{1e}1\u{1f}\"a\nb\"\u{1e}0\u{1f}{long}\u{1e}");
        let rows = rows(&names, &text);
        assert_eq!(rows[..2], ["a.rs:1 x = 1 (2 times)", "a.rs:2 y = \"a\nb\""]);
        assert!(rows[2].ends_with("z[+5 bytes]"), "{}", rows[2]);
        let many: String = (0..30).map(|i| format!("0\u{1f}{i}\u{1e}")).collect();
        assert_eq!(
            super::rows(&names, &many).last().unwrap(),
            "and 10 more values"
        );
    }
}
