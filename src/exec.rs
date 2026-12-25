//! Runs the statements of a script over the overlay. It writes nothing.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anchor_mcp::doc::Doc;
use anchor_mcp::lang::Lang;
use regex::Regex;

use crate::change::{edit, inner_lines, is_rust, lines_of, splice};
use crate::commands::{Commands, store};
use crate::context::context;
use crate::cpp::is_cpp;
use crate::links::{self, Test};
use crate::map::map;
use crate::memory::{Focus, Memory};
use crate::overlay::Overlay;
use crate::peek::Peek;
use crate::report::Output;
use crate::script::{Change, Item, Output as Out, Source, Statement, Step, Tests};
use crate::seen::{Seen, Shown};
use crate::select::{Kind, Place, Selection, home, narrow, place_of, source, text_of};
use crate::servers::Servers;
use crate::testing::Plan;

const MAX_PEEKS: usize = 10;
const MAX_STAYS: usize = 5;
/// With more changed symbols, `test` runs all tests.
const MAX_CHANGED: usize = 60;

#[derive(Default)]
pub struct Done {
    pub outputs: Vec<Output>,
    /// Facts about the changes that the list of places does not show.
    pub notes: Vec<String>,
    /// The symbols that go on the map.
    pub focused: Vec<Focus>,
    pub plan: Option<Plan>,
    pub peeks: Vec<Peek>,
    /// The tests that reach the places of `peek`, the closest first.
    pub near: Vec<Test>,
}

pub struct Fault {
    pub text: String,
    /// Code that the agent must see before the next try.
    pub current: Vec<Output>,
}

impl From<String> for Fault {
    fn from(text: String) -> Fault {
        Fault {
            text,
            current: Vec::new(),
        }
    }
}

/// What a script works with. Only the overlay changes.
pub struct Env<'a, 'w> {
    pub overlay: &'a mut Overlay<'w>,
    pub servers: &'a mut Servers,
    pub commands: &'a Commands,
    pub memory: &'a Memory,
}

pub fn exec(script: &[Item], env: &mut Env) -> Result<Done, Fault> {
    let mut done = Done::default();
    let mut test_changes = None;
    for item in script {
        let s = match item {
            Item::Def(def) => {
                store(env.overlay, def).map_err(|e| def.pos.error(e))?;
                continue;
            }
            Item::Statement(s) => s,
        };
        let at = |e: String| s.source.pos.error(e);
        match &s.source.what {
            Source::Help(word) => {
                let language = include_str!("../docs/language.md");
                let text = env.commands.help(word.as_deref(), language).map_err(at)?;
                done.outputs.push(Output::Text(text));
            }
            Source::Map(signatures) => {
                let mut focus = env.memory.focus.clone();
                focus.retain(|f| !done.focused.contains(f));
                focus.extend(done.focused.iter().cloned());
                // The answer has this code, but the memory does not have it yet.
                let mut seen = env.memory.seen.clone();
                for output in &done.outputs {
                    if let Output::Code {
                        path, doc, rows, ..
                    } = output
                    {
                        let shown = Shown {
                            path: path.clone(),
                            doc: doc.clone(),
                            rows: rows.clone(),
                        };
                        let now = env.overlay.doc(path).unwrap_or_else(|_| doc.clone());
                        seen.show(&shown, &now, env.memory.call);
                    }
                }
                let text = map(
                    env.overlay,
                    env.servers,
                    env.memory,
                    &focus,
                    &seen,
                    *signatures,
                );
                done.outputs.push(Output::Text(text.map_err(at)?));
            }
            Source::Test(Tests::All) => done.plan.get_or_insert_default().is_all = true,
            Source::Test(Tests::Named(name)) => {
                let plan = done.plan.get_or_insert_default();
                plan.names.push(name.clone());
            }
            Source::Test(Tests::Changes) => test_changes = Some(&s.source.pos),
            _ => run(s, env, &mut done)?,
        }
    }
    // After all statements: a test that a later one adds counts too.
    if let Some(pos) = test_changes {
        plan_changes(env, &mut done).map_err(|e| pos.error(e))?;
    }
    Ok(done)
}

/// Plans the tests that reach the changes. Without a change, the tests of the map.
fn plan_changes(env: &mut Env, done: &mut Done) -> Result<(), String> {
    let mut symbols = links::changed(env.overlay);
    if env.overlay.changed().next().is_none() {
        for f in env.memory.focus.iter().chain(&done.focused) {
            let Ok(doc) = env.overlay.doc(&f.path) else {
                continue;
            };
            let all = doc.parsed().map_or(&[][..], |p| &p.symbols);
            let found = all.iter().find(|s| s.full_name() == f.name);
            symbols.extend(found.map(|s| place_of(&f.path, &doc, s)));
        }
    }
    let plan = done.plan.get_or_insert_default();
    let is_all_cpp = !symbols.is_empty() && symbols.iter().all(|p| is_cpp(&p.path));
    let has_cpp = is_all_cpp || env.overlay.changed().any(|(p, _)| is_cpp(p));
    symbols.retain(|p| !is_cpp(&p.path));
    if has_cpp && !plan.is_all && plan.names.is_empty() {
        return Err(links::NO_CPP_TESTS.into());
    }
    if symbols.len() > MAX_CHANGED {
        plan.is_all = true;
        return Ok(());
    }
    let found = links::tests(env.overlay, env.servers, &symbols)?;
    plan.is_cut |= found.is_cut;
    plan.tests.extend(found.found);
    Ok(())
}

fn run(statement: &Statement, env: &mut Env, done: &mut Done) -> Result<(), Fault> {
    let Env {
        overlay,
        servers,
        memory,
        ..
    } = env;
    let start = &statement.source;
    let changes = statement.change().is_some();
    let empty = |s: &Selection, name: &str| match changes && s.places.is_empty() {
        true => Err(format!("`{name}` selects nothing")),
        false => Ok(()),
    };
    let first = source(overlay, &start.what);
    let mut selection = first
        .and_then(|s| empty(&s, &start.name).map(|_| s))
        .map_err(|e| start.pos.error(e))?;
    for call in &statement.steps {
        let at = |e: String| call.pos.error(e);
        match &call.what {
            Step::Output(Out::Context(is_full)) if !selection.places.is_empty() => {
                let places = links::targets(overlay, &selection.places).map_err(at)?;
                let shown = context(overlay, servers, &memory.seen, &places, *is_full);
                done.outputs.extend(shown.map_err(at)?);
                let names = places.iter().filter_map(|p| {
                    let name = links::symbol(p)?.full.clone();
                    let path = p.path.clone();
                    Some(Focus { path, name })
                });
                done.focused.extend(names);
                return Ok(());
            }
            Step::Output(Out::Test) => {
                let places = links::targets(overlay, &selection.places).map_err(at)?;
                let found = links::tests(overlay, servers, &places).map_err(at)?;
                let plan = done.plan.get_or_insert_default();
                plan.is_cut |= found.is_cut;
                plan.tests.extend(found.found);
                return Ok(());
            }
            Step::Peek(values) => {
                if selection.places.is_empty() || selection.places.len() > MAX_PEEKS {
                    let n = selection.places.len();
                    let what = format!("`peek` needs 1 to {MAX_PEEKS} places, found {n}");
                    return Err(at(what).into());
                }
                if selection.places.iter().any(|p| !links::has_links(&p.path)) {
                    return Err(at("`peek` is for Rust and C++ only".into()).into());
                }
                let rust = selection.places.iter().filter(|p| is_rust(&p.path));
                let rust: Vec<Place> = rust.cloned().collect();
                if !rust.is_empty() {
                    let symbols = links::targets(overlay, &rust).map_err(at)?;
                    done.near
                        .extend(links::tests(overlay, servers, &symbols).map_err(at)?.found);
                }
                done.peeks.extend(selection.places.iter().map(|p| Peek {
                    place: p.clone(),
                    values: values.clone(),
                    is_eval: false,
                }));
                return Ok(());
            }
            Step::Eval(values) => {
                done.peeks.push(Peek {
                    place: only(overlay, &selection, "eval").map_err(at)?,
                    values: values.clone(),
                    is_eval: true,
                });
                return Ok(());
            }
            Step::Output(out) => {
                let shown = output(overlay, &selection, *out).map_err(at)?;
                done.outputs.extend(shown);
                return Ok(());
            }
            Step::Change(change) => {
                let made = apply(
                    overlay,
                    servers,
                    &memory.seen,
                    &selection,
                    change,
                    &call.name,
                );
                let notes = made.map_err(|f| Fault {
                    text: at(f.text),
                    ..f
                })?;
                done.notes.extend(notes);
                return Ok(());
            }
            Step::Refs => {
                let place = only(overlay, &selection, "refs").map_err(at)?;
                let places = servers.refs(overlay, &place).map_err(at)?;
                selection = Selection {
                    places,
                    many: false,
                };
            }
            step => selection = narrow(overlay, selection, step).map_err(at)?,
        }
        empty(&selection, &call.name).map_err(at)?;
    }
    done.outputs
        .extend(output(overlay, &selection, Out::Show).map_err(|e| start.pos.error(e))?);
    Ok(())
}

fn only(overlay: &mut Overlay, s: &Selection, step: &str) -> Result<Place, String> {
    match &s.places[..] {
        [one] => Ok(one.clone()),
        all => {
            let list = s.list(overlay);
            let n = all.len();
            Err(format!(
                "`{step}` needs exactly one symbol, found {n}: {list}"
            ))
        }
    }
}

fn by_file(places: &[Place]) -> BTreeMap<&PathBuf, Vec<&Place>> {
    let mut files: BTreeMap<&PathBuf, Vec<&Place>> = BTreeMap::new();
    for p in places {
        files.entry(&p.path).or_default().push(p);
    }
    files
}

fn apply(
    overlay: &mut Overlay,
    servers: &mut Servers,
    seen: &Seen,
    selection: &Selection,
    change: &Change,
    name: &str,
) -> Result<Vec<String>, Fault> {
    if let Change::Rename(new) = change {
        let place = only(overlay, selection, name)?;
        return Ok(rename(overlay, servers, &place, new)?);
    }
    let count = selection.places.len();
    if count > 1 && !selection.many {
        let list = selection.list(overlay);
        return Err(format!(
            "`{name}` would change {count} places: {list}. Add `all` or `expect({count})` before it"
        )
        .into());
    }
    if let Change::Create(text) = change {
        for p in &selection.places {
            if p.kind != Kind::Missing {
                let path = overlay.show(&p.path);
                return Err(format!("{path}: the path already exists").into());
            }
            overlay.create(&p.path, text)?;
        }
        return Ok(Vec::new());
    }
    let notes = known(overlay, seen, selection, change)?;
    for (path, places) in by_file(&selection.places) {
        let doc = text_of(overlay, places[0])?;
        match (&places[0].kind, change) {
            (Kind::File { is_link: true }, Change::Delete) => {
                let path = overlay.show(path);
                return Err(format!("{path}: a symbolic link. Use a shell command").into());
            }
            (Kind::File { .. }, Change::Delete) => overlay.remove(path)?,
            _ => {
                let show = overlay.show(path);
                let new = edit(&doc, path, &places, change).map_err(|e| format!("{show}: {e}"))?;
                overlay.put(path, new)?;
            }
        }
    }
    Ok(notes)
}

/// Rejects a change that removes code which others changed after the agent saw it.
fn known(
    overlay: &mut Overlay,
    seen: &Seen,
    selection: &Selection,
    change: &Change,
) -> Result<Vec<String>, Fault> {
    let mut notes = Vec::new();
    if !matches!(change, Change::Replace(_) | Change::Delete) {
        return Ok(notes);
    }
    for p in &selection.places {
        let (Kind::Symbol(s) | Kind::Body(s)) = &p.kind else {
            continue;
        };
        // A symbol that an earlier statement made is not in the text at the start.
        let Some(doc) = overlay.before(&p.path).cloned() else {
            continue;
        };
        let old = doc.parsed().and_then(|all| {
            let mut all = all.symbols.iter();
            all.find(|o| o.full_name() == s.full)
        });
        let Some(old) = old else { continue };
        match seen.is_current(&p.path, &doc, &s.full) {
            Some(true) => {}
            None => notes.push(format!(
                "{}: {} lines replaced or removed, not shown before",
                s.full,
                old.end - old.start
            )),
            Some(false) => {
                let code = Output::Code {
                    path: p.path.clone(),
                    title: Some(s.full.clone()),
                    rows: (old.start..old.end).collect(),
                    doc: doc.clone(),
                    is_match: false,
                };
                return Err(Fault {
                    text: format!(
                        "`{}` changed after you saw it. This is the code now",
                        s.full
                    ),
                    current: vec![code],
                });
            }
        }
    }
    Ok(notes)
}

fn rename(
    overlay: &mut Overlay,
    servers: &mut Servers,
    place: &Place,
    new: &str,
) -> Result<Vec<String>, String> {
    let made = servers.rename(overlay, place, new)?;
    for (path, parts) in made.edits {
        let doc = overlay.doc(&path)?;
        overlay.put(&path, splice(&doc, &path, parts)?)?;
    }
    for (from, to) in made.moves {
        overlay.rename(&from, &to)?;
    }
    let old = &made.old_name;
    let word = Regex::new(&format!(r"\b{}\b", regex::escape(old))).map_err(|e| e.to_string())?;
    let mut stays = Vec::new();
    for (path, doc) in overlay.having(None, None, |t| word.is_match(t))? {
        let all = word
            .find_iter(&doc.text)
            .map(|m| doc.line_at(m.start()) + 1);
        stays.extend(all.map(|line| format!("{}:{line}", overlay.show(&path))));
    }
    if stays.is_empty() {
        return Ok(Vec::new());
    }
    let first = stays[..stays.len().min(MAX_STAYS)].join(", ");
    let more = match stays.len().saturating_sub(MAX_STAYS) {
        0 => String::new(),
        n => format!(" and {n} more"),
    };
    let count = stays.len();
    Ok(vec![format!(
        "the word `{old}` stays in {count} places, as text or as a different symbol: {first}{more}"
    )])
}

fn output(overlay: &mut Overlay, s: &Selection, out: Out) -> Result<Vec<Output>, String> {
    if out == Out::Count {
        let files: BTreeSet<&PathBuf> = s.places.iter().map(|p| &p.path).collect();
        let text = format!("{} places in {} files", s.places.len(), files.len());
        return Ok(vec![Output::Text(vec![text])]);
    }
    if s.places.is_empty() {
        return Ok(vec![Output::Text(vec!["no matches".into()])]);
    }
    let mut all: Vec<Output> = Vec::new();
    for p in &s.places {
        match out {
            Out::Outline => all.push(Output::Text(outline(overlay, p)?)),
            Out::Lines(a, b) => {
                if !matches!(p.kind, Kind::File { .. }) {
                    text_of(overlay, p)?;
                    return Err("`lines` needs `file(path)` before it".into());
                }
                let doc = overlay.doc(&p.path)?;
                let count = doc.lines.len();
                if a > count {
                    let name = overlay.show(&p.path);
                    return Err(format!("{name} has {count} lines only"));
                }
                all.push(Output::Code {
                    path: p.path.clone(),
                    rows: (a - 1..b.min(count)).collect(),
                    doc,
                    title: None,
                    is_match: false,
                });
            }
            _ => {
                let doc = text_of(overlay, p)?;
                let (a, b) = lines_of(&doc, &p.span);
                let (title, (a, b)) = match &p.kind {
                    Kind::Symbol(s) => (Some(s.full.clone()), s.lines),
                    Kind::Body(s) => {
                        let inner = inner_lines(&doc, s).ok().flatten();
                        (Some(s.full.clone()), inner.unwrap_or((a, b)))
                    }
                    Kind::Text | Kind::Lines => (home(&doc, a), (a, b)),
                    _ => (None, (a, b)),
                };
                let is_match = p.kind == Kind::Text;
                // Matches in one symbol go below one title.
                if let Some(Output::Code {
                    path,
                    title: last,
                    rows,
                    is_match: true,
                    ..
                }) = all.last_mut()
                    && is_match
                    && *path == p.path
                    && *last == title
                {
                    let next = rows.last().map_or(a, |r| r + 1);
                    rows.extend(a.max(next)..b);
                    continue;
                }
                all.push(Output::Code {
                    path: p.path.clone(),
                    doc,
                    title,
                    rows: (a..b).collect(),
                    is_match,
                });
            }
        }
    }
    Ok(all)
}

fn outline(overlay: &mut Overlay, p: &Place) -> Result<Vec<String>, String> {
    if p.kind == Kind::Dir {
        let mut rows = Vec::new();
        for file in overlay.files(None, Some(&p.path))? {
            if Lang::from_path(&file).is_none() {
                continue;
            }
            if let Ok(doc) = overlay.doc(&file) {
                rows.extend(outline_of(&overlay.show(&file), &doc, (0, doc.lines.len())));
            }
        }
        if rows.is_empty() {
            rows.push("no source files".into());
        }
        return Ok(rows);
    }
    let doc = text_of(overlay, p)?;
    let name = overlay.show(&p.path);
    Ok(outline_of(&name, &doc, lines_of(&doc, &p.span)))
}

fn outline_of(name: &str, doc: &Doc, (a, b): (usize, usize)) -> Vec<String> {
    let count = doc.lines.len();
    let Some(parsed) = doc.parsed() else {
        return vec![format!(
            "{name} {count} lines, no outline for this file type"
        )];
    };
    let inside = parsed.symbols.iter().filter(|s| a <= s.start && s.end <= b);
    let rows = inside.map(|s| {
        let indent = "  ".repeat(s.scope.len());
        format!("{indent}{}-{} {}", s.start + 1, s.end, s.signature)
    });
    std::iter::once(format!("{name} {count} lines"))
        .chain(rows)
        .collect()
}
