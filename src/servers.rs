//! `rename`, `refs`, and definitions, with `rust-analyzer` for Rust and `clangd` for C++.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::thread::JoinHandle;
use std::time::Duration;

use anchor_mcp::doc::Doc;
use regex::Regex;
use serde_json::{Value, json};

use crate::change::is_rust;
use crate::check::workspace_of;
use crate::clangd::{self, Files, drop_old};
use crate::cpp::{NO_DATABASE, database, is_cpp};
use crate::lsp::{Client, Program, from_uri, to_uri};
use crate::overlay::Overlay;
use crate::select::{Kind, Place, around};

const LIMIT: Duration = Duration::from_secs(120);
/// Each round opens the files of the last answer. More rounds than this are an error.
const MAX_ROUNDS: usize = 5;

struct Running {
    root: PathBuf,
    client: Client,
    /// C++ only: the files when the server started, and the directory of the build.
    files: Files,
    build: Option<PathBuf>,
}

pub struct Servers {
    is_off: bool,
    rust: Option<Running>,
    /// `rust-analyzer` for the project with this root, which possibly is not ready.
    early: Option<(PathBuf, JoinHandle<Result<Client, String>>)>,
    is_warm: bool,
    cpp: Option<Running>,
    /// Files that `hcode` wrote after the last request, for `rust-analyzer`.
    written: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Rename {
    pub old_name: String,
    pub edits: BTreeMap<PathBuf, Vec<(Range<usize>, String)>>,
    pub moves: Vec<(PathBuf, PathBuf)>,
}

impl Servers {
    pub fn new(is_off: bool) -> Servers {
        Servers {
            is_off,
            rust: None,
            early: None,
            is_warm: false,
            cpp: None,
            written: Vec::new(),
        }
    }

    /// Starts `rust-analyzer` one time, because it reads a project for seconds.
    pub fn warm(&mut self, cwd: &Path) {
        if self.is_off || std::mem::replace(&mut self.is_warm, true) {
            return;
        }
        self.early = workspace_of(&cwd.join("any")).map(|root| {
            let at = root.clone();
            (root, std::thread::spawn(move || start_rust(&at)))
        });
    }

    pub fn wrote(&mut self, paths: impl Iterator<Item = PathBuf>) {
        if self.rust.is_some() || self.early.is_some() {
            self.written.extend(paths);
        }
    }

    fn running(&mut self, path: &Path) -> &mut Option<Running> {
        match is_cpp(path) {
            true => &mut self.cpp,
            false => &mut self.rust,
        }
    }

    pub fn rename(
        &mut self,
        overlay: &mut Overlay,
        place: &Place,
        new: &str,
    ) -> Result<Rename, String> {
        let (old_name, at) = target(overlay, place, "rename")?;
        self.prepare(overlay, &place.path)?;
        let extra = json!({"newName": new});
        let method = "textDocument/rename";
        let answer = self.ask(overlay, &place.path, at, method, extra, rename_paths)?;
        let mut out = Rename {
            old_name,
            ..Rename::default()
        };
        for change in answer["documentChanges"].as_array().into_iter().flatten() {
            if change["kind"] == "rename" {
                let path = |key: &str| change[key].as_str().and_then(from_uri);
                let (from, to) = (path("oldUri"), path("newUri"));
                out.moves
                    .push((from.ok_or("bad path")?, to.ok_or("bad path")?));
            }
        }
        for (path, edits) in file_edits(&answer) {
            let doc = overlay.doc(&path)?;
            let edits = edits.as_array().into_iter().flatten().map(|e| {
                let text = e["newText"].as_str().unwrap_or_default().to_string();
                Ok((bytes(&doc, &e["range"])?, text))
            });
            let edits: Vec<_> = edits.collect::<Result<_, String>>()?;
            out.edits.entry(path).or_default().extend(edits);
        }
        if out.edits.is_empty() && out.moves.is_empty() {
            return Err("the language server found nothing to rename there".into());
        }
        Ok(out)
    }

    /// All uses, without the declaration. Files that the script cannot open are not in it.
    pub fn refs(&mut self, overlay: &mut Overlay, place: &Place) -> Result<Vec<Place>, String> {
        let (_, at) = target(overlay, place, "refs")?;
        is_on_disk(overlay, &place.path)?;
        self.prepare(overlay, &place.path)?;
        self.uses(overlay, &place.path, at)
    }

    /// As `refs`, for a server that has the texts of the script already.
    pub fn refs_again(
        &mut self,
        overlay: &mut Overlay,
        place: &Place,
    ) -> Result<Vec<Place>, String> {
        match target(overlay, place, "refs") {
            Ok((_, at)) => self.uses(overlay, &place.path, at),
            Err(_) => Ok(Vec::new()),
        }
    }

    fn uses(
        &mut self,
        overlay: &mut Overlay,
        path: &Path,
        at: usize,
    ) -> Result<Vec<Place>, String> {
        let extra = json!({"context": {"includeDeclaration": false}});
        self.locations(overlay, path, at, "textDocument/references", extra)
    }

    /// The symbols of the project whose names are in the code of this place.
    pub fn definitions(
        &mut self,
        overlay: &mut Overlay,
        place: &Place,
    ) -> Result<Vec<Place>, String> {
        static NAME: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(r"\b[A-Za-z_]\w*").expect("a valid pattern"));
        is_on_disk(overlay, &place.path)?;
        self.prepare(overlay, &place.path)?;
        let doc = overlay.doc(&place.path)?;
        let mut out: Vec<Place> = Vec::new();
        // For a word in a comment, `clangd` guesses.
        let is_name = |at: usize| {
            let root = doc.parsed().map(|p| p.root());
            let node = root.and_then(|r| r.descendant_for_byte_range(at, at + 1));
            node.is_some_and(|n| n.kind().ends_with("identifier"))
        };
        let names = NAME.find_iter(&doc.text[place.span.clone()]);
        for name in names.filter(|n| n.as_str() != "self") {
            let at = place.span.start + name.start();
            if is_cpp(&place.path) && !is_name(at) {
                continue;
            }
            let method = "textDocument/definition";
            for found in self.locations(overlay, &place.path, at, method, json!({}))? {
                let doc = overlay.doc(&found.path)?;
                // A module is a full file. It has no name at its place.
                let is_name = !doc.text[found.span.clone()].contains(char::is_whitespace);
                let line = doc.line_at(found.span.start);
                out.extend(around(&found.path, &doc, line).filter(|_| is_name));
            }
        }
        Ok(out)
    }

    /// Places in the project, in file order.
    fn locations(
        &mut self,
        overlay: &mut Overlay,
        path: &Path,
        at: usize,
        method: &str,
        extra: Value,
    ) -> Result<Vec<Place>, String> {
        let server = self.running(path).as_ref();
        let root = server.map(|s| s.root.clone());
        let build = server.and_then(|s| s.build.clone());
        let all = |a: &Value| -> Vec<(PathBuf, Value)> {
            let list = a.as_array().into_iter().flatten();
            let place = |r: &Value| Some((real(from_uri(r["uri"].as_str()?)?), r["range"].clone()));
            let inside = |p: &PathBuf| {
                let is_built = build.as_ref().is_some_and(|b| p.starts_with(b));
                !is_built && root.as_ref().is_some_and(|r| p.starts_with(r))
            };
            list.filter_map(place).filter(|(p, _)| inside(p)).collect()
        };
        let paths = |a: &Value| all(a).into_iter().map(|(p, _)| p).collect();
        let answer = self.ask(overlay, path, at, method, extra, paths)?;
        let mut out = Vec::new();
        for (path, range) in all(&answer) {
            let Ok(doc) = overlay.doc(&path) else {
                continue;
            };
            out.push(Place {
                path,
                span: bytes(&doc, &range)?,
                kind: Kind::Text,
            });
        }
        out.sort_by(|a, b| (&a.path, a.span.start).cmp(&(&b.path, b.span.start)));
        out.dedup();
        Ok(out)
    }

    /// Starts the server for the project of this file, and gives it the texts of the script.
    fn prepare(&mut self, overlay: &mut Overlay, path: &Path) -> Result<(), String> {
        if self.is_off {
            return Err(
                "`rename`, `refs`, and `context` are off, because hcode runs with --no-exec".into(),
            );
        }
        if is_cpp(path) {
            return self.prepare_cpp(overlay, path);
        }
        let root = workspace_of(path)
            .ok_or_else(|| format!("{}: not in a Cargo project", overlay.show(path)))?;
        if self.rust.as_ref().is_none_or(|s| s.root != root) {
            self.rust = None;
            let early = self.early.take().filter(|(r, _)| *r == root);
            if early.is_none() {
                self.written.clear();
            }
            let client = match early.map(|(_, start)| start.join()) {
                Some(Ok(client)) => client?,
                _ => start_rust(&root)?,
            };
            self.rust = Some(Running {
                root,
                client,
                files: Files::new(),
                build: None,
            });
        }
        let written = std::mem::take(&mut self.written);
        let server = self.rust.as_mut().ok_or("no language server")?;
        let sent = send_texts(&mut server.client, overlay, written, is_rust);
        self.keep(path, sent)
    }

    /// `clangd` does not look at files that change, so each state of the files needs a new start.
    /// It keeps its index on the disk, and reads only what is new.
    fn prepare_cpp(&mut self, overlay: &mut Overlay, path: &Path) -> Result<(), String> {
        let (root, database) =
            database(path).ok_or_else(|| format!("{}: {NO_DATABASE}", overlay.show(path)))?;
        let files = clangd::files(&root, &database);
        let is_same = |s: &Running| s.root == root && s.files == files;
        if !self.cpp.as_ref().is_some_and(is_same) {
            self.cpp = None;
            drop_old(&root, &database, &files);
            let client = Client::start(&clangd::program(&database), &root, LIMIT)
                .map_err(|e| format!("{e}. `clangd` is a part of LLVM and of Xcode"))?;
            let build = database.parent().filter(|b| *b != root);
            self.cpp = Some(Running {
                build: build.map(Path::to_path_buf),
                root,
                client,
                files,
            });
        }
        let server = self.cpp.as_mut().ok_or("no language server")?;
        let sent = send_texts(&mut server.client, overlay, Vec::new(), is_cpp);
        self.keep(path, sent)
    }

    /// A server that stopped or hangs must not get the next request.
    fn keep<T>(&mut self, path: &Path, result: Result<T, String>) -> Result<T, String> {
        let is_lost = |e: &String| {
            e.contains("the language server is not") || e.contains("the language server stopped")
        };
        if !result.as_ref().is_err_and(is_lost) {
            return result;
        }
        *self.running(path) = None;
        result.map_err(|e| match is_cpp(path) {
            true => format!("{e}. `clangd` keeps the parts of its index that are ready: try again"),
            false => e,
        })
    }

    /// Sends the request until each file of the answer is open with the text of the script, so
    /// that all positions are positions in this text.
    fn ask(
        &mut self,
        overlay: &mut Overlay,
        path: &Path,
        at: usize,
        method: &str,
        extra: Value,
        paths: impl Fn(&Value) -> Vec<PathBuf>,
    ) -> Result<Value, String> {
        let result = self.rounds(overlay, path, at, method, extra, paths);
        self.keep(path, result)
    }

    fn rounds(
        &mut self,
        overlay: &mut Overlay,
        path: &Path,
        at: usize,
        method: &str,
        extra: Value,
        paths: impl Fn(&Value) -> Vec<PathBuf>,
    ) -> Result<Value, String> {
        let server = self.running(path).as_mut().ok_or("no language server")?;
        let client = &mut server.client;
        let doc = overlay.doc(path)?;
        client.open(path, &doc.text)?;
        let line = doc.line_at(at);
        let mut params = extra;
        params["textDocument"] = json!({"uri": to_uri(path)});
        params["position"] = json!({"line": line, "character": at - doc.lines[line].start});
        if is_cpp(path) {
            // The other files are the same on the disk, or `prepare` opened them.
            client.wait_checked(LIMIT)?;
            return client.request(method, params, LIMIT);
        }
        // A file that the script cannot open stays closed.
        let mut blocked: HashSet<PathBuf> = HashSet::new();
        for _ in 0..MAX_ROUNDS {
            let answer = client.request(method, params.clone(), LIMIT)?;
            let mut is_known = true;
            for path in paths(&answer) {
                if client.is_open(&path) || blocked.contains(&path) {
                    continue;
                }
                is_known = false;
                match overlay.doc(&path) {
                    Ok(doc) => client.open(&path, &doc.text)?,
                    Err(_) => drop(blocked.insert(path)),
                }
            }
            if is_known {
                return Ok(answer);
            }
        }
        Err("rust-analyzer gives a different answer each time: try again".into())
    }
}

fn start_rust(root: &Path) -> Result<Client, String> {
    let program = Program {
        name: "rust-analyzer",
        args: Vec::new(),
        language: "rust",
        needs_file: false,
    };
    Client::start(&program, root, LIMIT)
        .map_err(|e| format!("{e}. To install the server: rustup component add rust-analyzer"))
}

/// The server must know each text that is different from its own.
fn send_texts(
    client: &mut Client,
    overlay: &mut Overlay,
    written: Vec<PathBuf>,
    is_own: impl Fn(&Path) -> bool,
) -> Result<(), String> {
    if !written.is_empty() {
        let kind = |p: &Path| if p.exists() { 2 } else { 3 };
        let changes = written
            .iter()
            .map(|p| json!({"uri": to_uri(p), "type": kind(p)}));
        let changes: Vec<Value> = changes.collect();
        client.notify(
            "workspace/didChangeWatchedFiles",
            json!({"changes": changes}),
        )?;
    }
    let changed: Vec<PathBuf> = overlay
        .changed()
        .filter(|(p, text)| is_own(p) && text.is_some())
        .map(|(p, _)| p.clone())
        .collect();
    for path in client.open_files().into_iter().chain(changed) {
        match overlay.doc(&path) {
            Ok(doc) => client.open(&path, &doc.text)?,
            Err(_) => client.close(&path)?,
        }
    }
    Ok(())
}

/// `clangd` gives the paths of the compile commands, which can have a symbolic link.
fn real(path: PathBuf) -> PathBuf {
    match is_cpp(&path) {
        true => path.canonicalize().unwrap_or(path),
        false => path,
    }
}

/// The edits for each file. `rust-analyzer` and `clangd` use different forms.
fn file_edits(answer: &Value) -> Vec<(PathBuf, &Value)> {
    let path = |uri: &str| Some(real(from_uri(uri)?));
    let list = answer["documentChanges"].as_array().into_iter().flatten();
    let list = list.filter_map(|c| Some((path(c["textDocument"]["uri"].as_str()?)?, &c["edits"])));
    let map = answer["changes"].as_object().into_iter().flatten();
    list.chain(map.filter_map(|(uri, edits)| Some((path(uri)?, edits))))
        .collect()
}

fn rename_paths(answer: &Value) -> Vec<PathBuf> {
    file_edits(answer).into_iter().map(|(p, _)| p).collect()
}

/// The index of `clangd` has the files on the disk. With other text, it would miss uses.
fn is_on_disk(overlay: &Overlay, path: &Path) -> Result<(), String> {
    match is_cpp(path) && overlay.changed().any(|(p, _)| is_cpp(p)) {
        true => Err("for C++, this script must not change files before `refs`, `context`, or `map`. Use a new script for them".into()),
        false => Ok(()),
    }
}

/// The name of the symbol and its first byte.
fn target(overlay: &mut Overlay, place: &Place, step: &str) -> Result<(String, usize), String> {
    let is_cpp = is_cpp(&place.path);
    if !is_rust(&place.path) && !is_cpp {
        let name = overlay.show(&place.path);
        return Err(format!(
            "{name}: `{step}` is for Rust and C++ only. For a change of text, use `sub(old, new)`"
        ));
    }
    let doc = overlay.doc(&place.path)?;
    let (name, at) = match &place.kind {
        Kind::Symbol(s) => {
            let end = s.body.as_ref().map_or(s.node.end, |b| b.start);
            let head = &doc.text[s.node.start..end];
            let at = match is_cpp {
                true => cpp_name(head, &s.name),
                false => word(head, &s.name),
            };
            let at = at.ok_or_else(|| format!("`{}` has no name for `{step}`", s.full))?;
            // `operator==` and `~Store` have uses, but no other name.
            if is_cpp && step == "refs" {
                return Ok((s.name.clone(), s.node.start + at));
            }
            (s.name.clone(), s.node.start + at)
        }
        Kind::Text => (doc.text[place.span.clone()].to_string(), place.span.start),
        _ => {
            return Err(format!(
                "`{step}` needs a symbol, or the name of one: use `sym(name)` or `find(name)`"
            ));
        }
    };
    let in_name = |c: char| c.is_alphanumeric() || c == '_' || c == '#';
    match !name.is_empty() && name.chars().all(in_name) {
        true => Ok((name, at)),
        false => Err(format!("`{name}` is not one name")),
    }
}

/// The first place of a whole word.
fn word(text: &str, name: &str) -> Option<usize> {
    words(text, name).next()
}

/// In `Store::Store(int a)`, the name of the function is the second word.
fn cpp_name(head: &str, name: &str) -> Option<usize> {
    let is_called = |i: &usize| head[i + name.len()..].trim_start().starts_with('(');
    words(head, name).find(is_called).or(word(head, name))
}

fn words<'t>(text: &'t str, name: &'t str) -> impl Iterator<Item = usize> + 't {
    let in_name = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let all = text.match_indices(name).map(|(i, _)| i);
    all.filter(move |i| {
        let after = &text[i + name.len()..];
        !in_name(text[..*i].chars().next_back()) && !in_name(after.chars().next())
    })
}

fn bytes(doc: &Doc, range: &Value) -> Result<Range<usize>, String> {
    let at = |p: &Value| {
        let line = p["line"].as_u64()? as usize;
        let column = p["character"].as_u64()? as usize;
        let start = doc.lines.get(line).map_or(doc.text.len(), |l| l.start);
        let at = start + column;
        doc.text.is_char_boundary(at).then_some(at)
    };
    match (at(&range["start"]), at(&range["end"])) {
        (Some(a), Some(b)) if a <= b => Ok(a..b),
        _ => Err("the language server gave a place that is not in the file".into()),
    }
}
