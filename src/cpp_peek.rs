//! `peek` and `eval` for C++: where the probes go. `peek.h` makes the text of a value.

use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::PathBuf;
use std::time::Duration;

use anchor_mcp::doc::Doc;
use tempfile::TempPath;

use crate::change::splice;
use crate::cmake::{Program, program};
use crate::cpp::{HELPER, NO_DATABASE, build_of, database, includes, is_compiled, kind, users};
use crate::overlay::Overlay;
use crate::peek::{Peek, Probes, one_line};
use crate::select::{Kind, text_of};

/// How to run the probes.
pub struct Run {
    pub build: PathBuf,
    /// The program that runs the code of `eval`.
    pub program: Option<Program>,
    /// The file exists as long as this value.
    _helper: TempPath,
}

/// A text at a place. The one for the larger part of the code comes first.
type Part = (usize, Reverse<usize>, String);

/// Puts the probes into the overlay.
pub fn insert(
    overlay: &mut Overlay,
    peeks: &[Peek],
    limit: Duration,
) -> Result<(Probes, Run), String> {
    let first = &peeks.first().ok_or("nothing to show")?.place.path;
    let build = build_of(first).ok_or(NO_DATABASE)?;
    let mut names = Vec::new();
    let mut files: BTreeMap<PathBuf, Vec<Part>> = BTreeMap::new();
    let mut host = None;
    for peek in peeks {
        let place = &peek.place;
        let doc = text_of(overlay, place)?;
        if peek.is_eval {
            if host.is_some() {
                return Err(
                    "for C++, a script can have one `eval`. It can have more values: eval(\"f(1)\", \"f(2)\")"
                        .into(),
                );
            }
            let (root, database) = database(&place.path).ok_or(NO_DATABASE)?;
            let is_compiled = is_compiled(&database, &place.path)?;
            let users = match is_compiled {
                true => HashSet::from([place.path.clone()]),
                false => users(&includes(&root), &place.path),
            };
            let program = program(overlay, &build, &users, limit)?;
            let first = names.len();
            names.extend(peek.values.iter().map(|v| one_line(v)));
            let mut code = String::from("\n");
            // Each file that includes a header would have the function.
            let file = match is_compiled {
                true => &place.path,
                false => {
                    code += &format!("#include \"{}\"\n", place.path.display());
                    &program.main
                }
            };
            code += &function(&namespace(&doc, &place.span), first, &peek.values);
            let end = overlay.doc(file)?.text.len();
            let parts = files.entry(file.clone()).or_default();
            parts.push((end, Reverse(0), code));
            let main = overlay.doc(&program.main)?;
            let all = main.parsed().map_or(&[][..], |p| &p.symbols);
            let body = all.iter().find(|s| s.full_name() == "main");
            let body = body
                .and_then(|s| s.body.clone())
                .ok_or("`main` has no code")?;
            let call = "{ void hcode_eval(); hcode_eval(); } ".to_string();
            let parts = files.entry(program.main.clone()).or_default();
            parts.push((body.start + 1, Reverse(body.len()), call));
            host = Some(program);
            continue;
        }
        let mut name = |at: usize, value: &str| {
            let line = doc.line_at(at) + 1;
            let show = overlay.show(&place.path);
            names.push(format!("{show}:{line} {}", one_line(value)));
            names.len() - 1
        };
        let mut all: Vec<Part> = Vec::new();
        if peek.values.is_empty() {
            let span = place.span.clone();
            if place.kind != Kind::Text || !is_expression(&doc, &span) {
                return Err("`peek` needs a value here, for example peek(\"x\"). Without one, select a full expression with `find`".into());
            }
            let id = name(span.start, &doc.text[span.clone()]);
            let open = format!("(::hcode_peek::At({id}), (");
            all.push((span.start, Reverse(span.len()), open));
            all.push((span.end, Reverse(0), "))".into()));
        } else {
            let (at, is_alone) = match &place.kind {
                Kind::Symbol(s) | Kind::Body(s) => {
                    let body = s.body.clone().filter(|b| {
                        doc.text[b.start..].starts_with('{') && kind(&doc, &s.node) == "value"
                    });
                    let body = body.ok_or_else(|| format!("`{}` has no code", s.full))?;
                    (body.start + 1..body.end, false)
                }
                _ => statement(&doc, &place.span)
                    .ok_or("`peek` needs a place in the code of a function")?,
            };
            let probes = peek.values.iter().map(|v| show(name(at.start, v), v));
            let probes: String = probes.collect();
            // In `if (a) f(x);`, a second statement would be outside of the `if`.
            let (open, close) = match is_alone {
                true => ("{ ", " }"),
                false => ("", ""),
            };
            all.push((at.start, Reverse(at.len() + 1), format!("{open}{probes} ")));
            all.push((at.end, Reverse(0), close.into()));
        }
        files.entry(place.path.clone()).or_default().extend(all);
    }
    let helper = tempfile::Builder::new()
        .prefix(HELPER)
        .suffix(".h")
        .tempfile()
        .and_then(|f| {
            std::fs::write(f.path(), include_str!("peek.h"))?;
            Ok(f.into_temp_path())
        })
        .map_err(|e| format!("no file for `peek`: {e}"))?;
    for (path, mut parts) in files {
        let doc = overlay.doc(&path)?;
        // `#line` keeps the line numbers of the file in all messages.
        let head = format!("#include \"{}\"\n#line 1\n", helper.display());
        parts.push((0, Reverse(usize::MAX), head));
        parts.sort_by_key(|(at, size, _)| (*at, *size));
        let parts = parts.into_iter().filter(|(.., text)| !text.is_empty());
        let parts = parts.map(|(at, _, text)| (at..at, text)).collect();
        overlay.put(&path, splice(&doc, &path, parts)?)?;
    }
    let probes = Probes {
        names,
        evals: Vec::new(),
    };
    let run = Run {
        build,
        program: host,
        _helper: helper,
    };
    Ok((probes, run))
}

/// A statement that writes a value.
fn show(id: usize, value: &str) -> String {
    format!("(::hcode_peek::Show({id}), ({value}));")
}

/// The function that `main` calls. Each value has its own lines, so a message of the compiler
/// shows it without the probe.
fn function(namespace: &str, first: usize, values: &[String]) -> String {
    let using = match namespace.is_empty() {
        true => String::new(),
        false => format!("using namespace {namespace};\n"),
    };
    let rows = values.iter().enumerate().map(|(i, value)| {
        let value = match value.contains(';') {
            // The value of the last expression, as in Rust.
            true => {
                let value = value.trim_end_matches(|c: char| c == ';' || c.is_whitespace());
                format!("__extension__({{\n{value}\n;}})")
            }
            false => format!("\n{value}\n"),
        };
        show(first + i, &value) + "\n"
    });
    let rows: String = rows.collect();
    format!("void hcode_eval();\nvoid hcode_eval() {{\n{using}{rows}::hcode_peek::end();\n}}\n")
}

/// The named namespaces around these bytes, as `a::b`.
fn namespace(doc: &Doc, span: &Range<usize>) -> String {
    let start = first_code(doc, span);
    let root = doc.parsed().map(|p| p.root());
    let mut node = root.and_then(|r| r.descendant_for_byte_range(start, start + 1));
    let mut names = Vec::new();
    while let Some(n) = node {
        if let ("namespace_definition", Some(name)) = (n.kind(), n.child_by_field_name("name")) {
            names.insert(0, &doc.text[name.byte_range()]);
        }
        node = n.parent();
    }
    names.join("::")
}

fn first_code(doc: &Doc, span: &Range<usize>) -> usize {
    let text = &doc.text[span.clone()];
    span.start + text.len() - text.trim_start().len()
}

fn is_expression(doc: &Doc, span: &Range<usize>) -> bool {
    let root = doc.parsed().map(|p| p.root());
    let node = root.and_then(|r| r.descendant_for_byte_range(span.start, span.end));
    node.is_some_and(|n| {
        let kind = n.kind();
        let is_name = matches!(kind, "identifier" | "qualified_identifier" | "this");
        let is_value = is_name || kind.ends_with("_expression") || kind.ends_with("_literal");
        // In `int x = f();`, `x` is not a value, but `f()` is one.
        let is_declared = n.parent().is_some_and(|p| {
            p.kind().ends_with("declarator") && p.child_by_field_name("value") != Some(n)
                || p.kind().ends_with("declaration")
        });
        n.byte_range() == *span && is_value && !is_declared
    })
}

/// The smallest statement around the first byte. True if it is the only one after `if`, `else`,
/// or the head of a loop, without braces.
fn statement(doc: &Doc, span: &Range<usize>) -> Option<(Range<usize>, bool)> {
    let start = first_code(doc, span);
    let root = doc.parsed()?.root();
    let mut node = root.descendant_for_byte_range(start, start + 1);
    while let Some(n) = node {
        let up = n.parent()?;
        let kind = n.kind();
        let is_statement = kind.ends_with("_statement") && kind != "compound_statement"
            || matches!(kind, "declaration" | "for_range_loop");
        let is_part = |field: &str| up.child_by_field_name(field) == Some(n);
        if is_statement && matches!(up.kind(), "compound_statement" | "case_statement") {
            return Some((n.byte_range(), false));
        }
        if is_statement && (up.kind() == "else_clause" || is_part("body") || is_part("consequence"))
        {
            return Some((n.byte_range(), true));
        }
        node = Some(up);
    }
    None
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_probe_does_not_leave_its_if() {
        let text = "\
void f(int a) {
    if (a > 1)
        g(a);
    else if (a) h(a);
    for (int i = 0; i < a; i++) k(i);
    auto l = [&](int z) { return z + a; };
    switch (a) {
        case 1: m(a);
    }
}
int x = 1;
";
        let doc = Doc::new(text.into(), Path::new("a.cpp"));
        for (find, want) in [
            ("g(a)", Some(("g(a);", true))),
            ("a > 1", Some(("if (a > 1)", false))),
            ("h(a)", Some(("h(a);", true))),
            ("if (a) h", Some(("if (a) h(a);", true))),
            ("i < a", Some(("for (int", false))),
            ("k(i)", Some(("k(i);", true))),
            ("z + a", Some(("return z + a;", false))),
            ("m(a)", Some(("m(a);", false))),
            ("x = 1", None),
        ] {
            let at = text.find(find).unwrap();
            let found = statement(&doc, &(at..at + find.len()));
            let start = want.map(|(w, alone)| (text.find(w).unwrap(), alone));
            assert_eq!(found.map(|(s, alone)| (s.start, alone)), start, "{find}");
        }
        for (find, want) in [
            ("z + a", true),
            ("k(i)", true),
            ("k(i);", false),
            ("x", false),
            ("> 1", false),
        ] {
            let at = text.rfind(find).unwrap();
            assert_eq!(is_expression(&doc, &(at..at + find.len())), want, "{find}");
        }
    }
}
