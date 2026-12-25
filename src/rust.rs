//! `rename` and `refs` with `rust-analyzer`.

use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::time::Duration;

use anchor_mcp::doc::Doc;
use regex::Regex;
use serde_json::{Value, json};

use crate::change::is_rust;
use crate::check::workspace_of;
use crate::lsp::{Client, from_uri, to_uri};
use crate::overlay::Overlay;
use crate::select::{Kind, Place, around};

const LIMIT: Duration = Duration::from_secs(120);
/// Each round opens the files of the last answer. More rounds than this are an error.
const MAX_ROUNDS: usize = 5;

pub struct Rust {
    is_off: bool,
    server: Option<(PathBuf, Client)>,
    /// Files that `hcode` wrote after the last request.
    written: Vec<PathBuf>,
}

#[derive(Default)]
pub struct Rename {
    pub old_name: String,
    pub edits: BTreeMap<PathBuf, Vec<(Range<usize>, String)>>,
    pub moves: Vec<(PathBuf, PathBuf)>,
}

impl Rust {
    pub fn new(is_off: bool) -> Rust {
        Rust {
            is_off,
            server: None,
            written: Vec::new(),
        }
    }

    pub fn wrote(&mut self, paths: impl Iterator<Item = PathBuf>) {
        if self.server.is_some() {
            self.written.extend(paths);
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
            } else if let Some(path) = change["textDocument"]["uri"].as_str().and_then(from_uri) {
                let doc = overlay.doc(&path)?;
                let edits = change["edits"].as_array().into_iter().flatten();
                let edits = edits.map(|e| {
                    let text = e["newText"].as_str().unwrap_or_default().to_string();
                    Ok((bytes(&doc, &e["range"])?, text))
                });
                let edits: Vec<_> = edits.collect::<Result<_, String>>()?;
                out.edits.entry(path).or_default().extend(edits);
            }
        }
        if out.edits.is_empty() && out.moves.is_empty() {
            return Err("rust-analyzer found nothing to rename there".into());
        }
        Ok(out)
    }

    /// All uses, without the declaration. Files that the script cannot open are not in it.
    pub fn refs(&mut self, overlay: &mut Overlay, place: &Place) -> Result<Vec<Place>, String> {
        let (_, at) = target(overlay, place, "refs")?;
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
        self.prepare(overlay, &place.path)?;
        let doc = overlay.doc(&place.path)?;
        let mut out: Vec<Place> = Vec::new();
        let names = NAME.find_iter(&doc.text[place.span.clone()]);
        for name in names.filter(|n| n.as_str() != "self") {
            let at = place.span.start + name.start();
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
        let root = self.server.as_ref().map(|(r, _)| r.clone());
        let all = |a: &Value| -> Vec<(PathBuf, Value)> {
            let list = a.as_array().into_iter().flatten();
            let place = |r: &Value| Some((from_uri(r["uri"].as_str()?)?, r["range"].clone()));
            let inside = |p: &PathBuf| root.as_ref().is_some_and(|r| p.starts_with(r));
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
        let root = workspace_of(path)
            .ok_or_else(|| format!("{}: not in a Cargo project", overlay.show(path)))?;
        if self.server.as_ref().is_none_or(|(r, _)| *r != root) {
            self.server = None;
            let client = Client::start("rust-analyzer", &root, LIMIT).map_err(|e| {
                format!("{e}. To install the server: rustup component add rust-analyzer")
            })?;
            self.server = Some((root, client));
            self.written.clear();
        }
        let written = std::mem::take(&mut self.written);
        let (_, client) = self.server.as_mut().ok_or("no language server")?;
        let sent = send_texts(client, overlay, written);
        self.keep(sent)
    }

    /// A server that stopped or hangs must not get the next request.
    fn keep<T>(&mut self, result: Result<T, String>) -> Result<T, String> {
        let is_lost = |e: &String| e.contains("the language server");
        if result.as_ref().is_err_and(is_lost) {
            self.server = None;
        }
        result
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
        self.keep(result)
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
        let (_, client) = self.server.as_mut().ok_or("no language server")?;
        let doc = overlay.doc(path)?;
        client.open(path, &doc.text)?;
        let line = doc.line_at(at);
        let mut params = extra;
        params["textDocument"] = json!({"uri": to_uri(path)});
        params["position"] = json!({"line": line, "character": at - doc.lines[line].start});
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

/// The server must know each text that is different from its own.
fn send_texts(
    client: &mut Client,
    overlay: &mut Overlay,
    written: Vec<PathBuf>,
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
        .filter(|(p, text)| is_rust(p) && text.is_some())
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

fn rename_paths(answer: &Value) -> Vec<PathBuf> {
    let all = answer["documentChanges"].as_array().into_iter().flatten();
    all.filter_map(|c| from_uri(c["textDocument"]["uri"].as_str()?))
        .collect()
}

/// The name of the symbol and its first byte.
fn target(overlay: &mut Overlay, place: &Place, step: &str) -> Result<(String, usize), String> {
    if !is_rust(&place.path) {
        let name = overlay.show(&place.path);
        return Err(format!(
            "{name}: `{step}` is for Rust only. For a change of text, use `sub(old, new)`"
        ));
    }
    let doc = overlay.doc(&place.path)?;
    let (name, at) = match &place.kind {
        Kind::Symbol(s) => {
            let end = s.body.as_ref().map_or(s.node.end, |b| b.start);
            let head = &doc.text[s.node.start..end];
            let at = word(head, &s.name)
                .ok_or_else(|| format!("`{}` has no name for `{step}`", s.full))?;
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
    let in_name = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut all = text.match_indices(name).map(|(i, _)| i);
    all.find(|i| {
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
        _ => Err("rust-analyzer gave a place that is not in the file".into()),
    }
}
