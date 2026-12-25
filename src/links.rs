//! How symbols belong together: what they are, who uses them, and which tests reach them.

use std::collections::{HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use anchor_mcp::doc::Doc;
use anchor_mcp::lang::Lang;
use regex::Regex;

use crate::change::is_rust;
use crate::cpp::{self, is_cpp};
use crate::overlay::Overlay;
use crate::seen::sums;
use crate::select::{Kind, Place, Sym, around, place_of, text_of};
use crate::servers::Servers;

const MAX_SYMBOLS: usize = 8;
/// The search for tests goes from caller to caller.
const MAX_LEVELS: usize = 12;
const MAX_VISITS: usize = 500;
pub const NO_CPP_TESTS: &str = "`test` cannot find the tests that reach C++ code. Name them, one in each statement: test(\"name\"), or run all: test(\"all\")";

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Test {
    pub path: PathBuf,
    pub full: String,
}

#[derive(Debug, Default)]
pub struct Tests {
    /// First the tests that are about the code by their name, then the nearest.
    pub found: Vec<Test>,
    /// The search stopped at its limit, so there can be more.
    pub is_cut: bool,
}

pub type Key = (PathBuf, usize);

pub fn key(p: &Place) -> Key {
    match &p.kind {
        Kind::Symbol(s) => (p.path.clone(), s.node.start),
        _ => (p.path.clone(), p.span.start),
    }
}

pub fn symbol(p: &Place) -> Option<&Sym> {
    match &p.kind {
        Kind::Symbol(s) => Some(s),
        _ => None,
    }
}

/// The languages with a server that knows the links.
pub fn has_links(path: &Path) -> bool {
    is_rust(path) || is_cpp(path)
}

/// In C++, a function can have a declaration in a header and its code in a different file.
pub fn is_other_half(a: &Place, b: &Place) -> bool {
    let (Some(x), Some(y)) = (symbol(a), symbol(b)) else {
        return false;
    };
    // A namespace can be around one of them only, with `using namespace` in the other file.
    let ends = |long: &Sym, short: &Sym| long.full.ends_with(&format!("::{}", short.full));
    let is_same = x.full == y.full || ends(x, y) || ends(y, x);
    is_cpp(&a.path) && is_cpp(&b.path) && is_same && x.body.is_some() != y.body.is_some()
}
/// `type`, `value`, or `container`, and the signature.
pub fn declaration(doc: &Doc, s: &Sym) -> (&'static str, String) {
    static KIND: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(fn|struct|enum|union|trait|type|mod|impl)\b").expect("a valid pattern")
    });
    let end = s.body.as_ref().map_or(s.node.end, |b| b.start);
    let head = &doc.text[s.node.start..end];
    let kind = match KIND.find(head).map(|m| m.as_str()) {
        _ if doc.lang == Some(Lang::Cpp) => cpp::kind(doc, &s.node),
        Some("struct" | "enum" | "union" | "trait" | "type") => "type",
        Some("mod" | "impl") => "container",
        _ => "value",
    };
    let head = head.split_whitespace().collect::<Vec<_>>().join(" ");
    (kind, head.trim_end_matches('{').trim_end().to_string())
}

pub fn is_test(doc: &Doc, s: &Sym) -> bool {
    static TEST: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"#\[\s*(\w+::)*(test|rstest)\b").expect("a valid pattern"));
    TEST.is_match(&doc.text[doc.lines[s.lines.0].start..s.node.start])
}

/// The symbols of a selection. A match stands for the symbol around it.
pub fn targets(overlay: &mut Overlay, places: &[Place]) -> Result<Vec<Place>, String> {
    let mut all: Vec<Place> = Vec::new();
    for p in places {
        let doc = text_of(overlay, p)?;
        let found = match p.kind {
            Kind::Symbol(_) => Some(p.clone()),
            _ => around(&p.path, &doc, doc.line_at(p.span.start)),
        };
        all.extend(found.filter(|f| has_links(&f.path) && !all.iter().any(|a| key(a) == key(f))));
    }
    if all.is_empty() {
        return Err("`context` needs symbols of Rust or C++, or matches in them".into());
    }
    let mut code = Vec::new();
    for p in &all {
        let doc = overlay.doc(&p.path)?;
        let is_code =
            symbol(p).is_some_and(|s| !is_test(&doc, s) && declaration(&doc, s).0 != "container");
        code.extend(is_code.then(|| p.clone()));
    }
    // Tests and modules count only if there is nothing else.
    let all = if code.is_empty() { all } else { code };
    if all.len() > MAX_SYMBOLS {
        let names = all.iter().take(30).filter_map(symbol);
        let names: Vec<&str> = names.map(|s| s.full.as_str()).collect();
        return Err(format!(
            "`context` is for {MAX_SYMBOLS} symbols or fewer, found {}: {}",
            all.len(),
            names.join(", ")
        ));
    }
    Ok(all)
}

/// The symbols of Rust files that the script changed or added, without modules and `impl` blocks.
pub fn changed(overlay: &Overlay) -> Vec<Place> {
    let t = overlay.transaction();
    let mut out = Vec::new();
    for f in t.files.iter().filter(|f| is_rust(&f.path)) {
        let Some(new) = &f.new else { continue };
        let source = f.from.as_ref().unwrap_or(&f.path);
        let old = t.files.iter().find(|s| s.path == *source);
        let old = old.and_then(|s| s.old.as_ref());
        let old = old.map(|s| sums(&s.doc)).unwrap_or_default();
        for s in new.doc.parsed().map_or(&[][..], |p| &p.symbols) {
            let sum = new.doc.checksum(s.start, s.end);
            let p = place_of(&f.path, &new.doc, s);
            let is_code = symbol(&p).is_some_and(|s| declaration(&new.doc, s).0 != "container");
            if is_code && old.get(&s.full_name()) != Some(&sum) {
                out.push(p);
            }
        }
    }
    out
}

/// The tests that reach these symbols, also through other functions. A symbol can be a test.
pub fn tests(
    overlay: &mut Overlay,
    servers: &mut Servers,
    symbols: &[Place],
) -> Result<Tests, String> {
    if symbols.iter().any(|p| is_cpp(&p.path)) {
        return Err(NO_CPP_TESTS.into());
    }
    let mut out = Tests::default();
    let mut known: HashSet<Key> = HashSet::new();
    let start = symbols.iter().map(|p| (p.clone(), 0));
    let mut queue: VecDeque<(Place, usize)> = start.collect();
    // The types that stand for a method without a caller.
    let mut owners: HashSet<Key> = HashSet::new();
    while let Some((p, level)) = queue.pop_front() {
        let Some(s) = symbol(&p) else { continue };
        if !known.insert(key(&p)) {
            continue;
        }
        let doc = overlay.doc(&p.path)?;
        if is_test(&doc, s) {
            out.found.push(Test {
                path: p.path.clone(),
                full: s.full.clone(),
            });
            continue;
        }
        let is_value = declaration(&doc, s).0 == "value";
        if level > 0 && !is_value && !owners.contains(&key(&p)) {
            continue;
        }
        if level >= MAX_LEVELS || known.len() > MAX_VISITS {
            out.is_cut = true;
            continue;
        }
        let mut uses = match level {
            0 => servers.refs(overlay, &p)?,
            _ => servers.refs_again(overlay, &p)?,
        };
        uses.extend(uses_of_helper(overlay, &p.path, &s.name)?);
        if s.full == "main" {
            uses.extend(starts_of_program(overlay, &p.path)?);
        }
        let mut from = Vec::new();
        for u in uses {
            let doc = overlay.doc(&u.path)?;
            let user = around(&u.path, &doc, doc.line_at(u.span.start));
            from.extend(user.filter(|f| key(f) != key(&p)));
        }
        if from.is_empty() && is_value {
            from = owners_of(overlay, servers, &p)?;
            owners.extend(from.iter().map(key));
        }
        queue.extend(from.into_iter().map(|f| (f, level + 1)));
    }
    out.found.sort_by_key(|t| !is_about(t, symbols));
    Ok(out)
}

/// A trait or a macro calls a method that nobody calls by name. Then the uses of its type, and of
/// its trait, are the uses of the method.
fn owners_of(
    overlay: &mut Overlay,
    servers: &mut Servers,
    method: &Place,
) -> Result<Vec<Place>, String> {
    let Some(s) = symbol(method) else {
        return Ok(Vec::new());
    };
    let doc = overlay.doc(&method.path)?;
    let all = doc.parsed().map_or(&[][..], |p| &p.symbols);
    let blocks = all.iter().filter(|b| {
        b.name.starts_with("impl") && b.node.start < s.node.start && s.node.end <= b.node.end
    });
    let Some(block) = blocks.min_by_key(|b| b.node.len()) else {
        return Ok(Vec::new());
    };
    let end = block.body.as_ref().map_or(block.node.end, |b| b.start);
    let head = Place {
        path: method.path.clone(),
        span: block.node.start..end,
        kind: Kind::Text,
    };
    let mut out = Vec::new();
    for p in servers.definitions(overlay, &head)? {
        let doc = overlay.doc(&p.path)?;
        let is_type = symbol(&p).is_some_and(|s| declaration(&doc, s).0 == "type");
        out.extend(is_type.then_some(p));
    }
    Ok(out)
}

/// The places in the tests of a package that start its program.
fn starts_of_program(overlay: &mut Overlay, main: &Path) -> Result<Vec<Place>, String> {
    let has_manifest = |d: &&Path| d.join("Cargo.toml").is_file();
    let Some(root) = main.ancestors().skip(1).find(has_manifest) else {
        return Ok(Vec::new());
    };
    let start = Regex::new(r"CARGO_BIN_EXE_|\bcargo_bin").map_err(|e| e.to_string())?;
    matches(overlay, &root.join("tests"), &start)
}

/// True if a test has the name of a symbol or of its file, or is in this file.
fn is_about(test: &Test, symbols: &[Place]) -> bool {
    let stem = |p: &Path| p.file_stem().map(|s| s.to_string_lossy().to_lowercase());
    let words = format!("_{}_", test.full.replace("::", "_").to_lowercase());
    let has = |w: &str| words.contains(&format!("_{}_", w.to_lowercase()));
    symbols.iter().any(|p| {
        let module = stem(&p.path).filter(|m| !matches!(&**m, "lib" | "main" | "mod"));
        let by_file = module.is_some_and(|m| has(&m) || stem(&test.path) == Some(m));
        by_file || test.path == p.path || symbol(p).is_some_and(|s| has(&s.name))
    })
}

/// A helper file below `tests` is a part of each test program, but `rust-analyzer` finds its uses
/// in one of them only. Here, the name is sufficient.
fn uses_of_helper(overlay: &mut Overlay, path: &Path, name: &str) -> Result<Vec<Place>, String> {
    let is_tests = |d: &&Path| d.file_name().is_some_and(|n| n == "tests");
    let Some(dir) = path.ancestors().skip(1).find(is_tests) else {
        return Ok(Vec::new());
    };
    // A constant has no `(` after its name.
    let end = if name.contains(char::is_lowercase) {
        r"\("
    } else {
        r"\b"
    };
    let word =
        Regex::new(&format!(r"\b{}{end}", regex::escape(name))).map_err(|e| e.to_string())?;
    matches(overlay, dir, &word)
}

fn matches(overlay: &mut Overlay, dir: &Path, word: &Regex) -> Result<Vec<Place>, String> {
    let mut out = Vec::new();
    for (path, doc) in overlay.having(Some("*.rs"), Some(dir), |t| word.is_match(t))? {
        out.extend(word.find_iter(&doc.text).map(|m| Place {
            path: path.clone(),
            span: m.range(),
            kind: Kind::Text,
        }));
    }
    Ok(out)
}
