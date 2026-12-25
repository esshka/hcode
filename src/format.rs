//! Keeps formatted Rust files formatted.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, LazyLock};

use anchor_mcp::doc::Doc;
use regex::Regex;

use crate::change::is_rust;
use crate::overlay::Overlay;
use crate::par;
use crate::report::Output;

pub struct Formatted {
    pub path: PathBuf,
    before: Arc<Doc>,
    after: Arc<Doc>,
}

impl Formatted {
    /// Puts the final text in an output that shows a full symbol or a full file.
    pub fn refresh(&self, output: &mut Output) {
        let Output::Code {
            path,
            doc,
            title,
            rows,
            is_match: false,
        } = output
        else {
            return;
        };
        if *path != self.path || doc.version != self.before.version {
            return;
        }
        let mut place = |d: &Doc| match title {
            None => Some((0, d.lines.len())),
            Some(name) => {
                let mut all = d.parsed()?.symbols.iter();
                all.find(|s| s.full_name() == *name)
                    .map(|s| (s.start, s.end))
            }
        };
        if let (Some((a, b)), Some((c, d))) = (place(&self.before), place(&self.after))
            && rows.iter().copied().eq(a..b)
        {
            *rows = (c..d).collect();
            *doc = self.after.clone();
        }
    }
}
/// Formats the changed Rust files that had the format of `rustfmt` before, and new ones. A file
/// with its own style stays as it is. Returns the files that got a different text.
pub fn format(overlay: &mut Overlay) -> Result<Vec<Formatted>, String> {
    let files = overlay.transaction().files;
    let files = files.into_iter().filter(|f| is_rust(&f.path));
    let changed: Vec<_> = files
        .filter_map(|f| {
            // A file that moved is not new.
            let source = f.from.unwrap_or_else(|| f.path.clone());
            let old = overlay.before(&source).map(|d| d.raw());
            Some((edition(&f.path)?, f.path, old, f.new?.doc.raw()))
        })
        .collect();
    let texts = changed.iter().flat_map(|(edition, path, old, new)| {
        let new = Some((new, path, edition));
        [old.as_ref().map(|old| (old, path, edition)), new]
    });
    let texts: Vec<_> = texts.collect();
    let results = par::map(&texts, 1, |text| {
        text.map(|(text, path, edition)| rustfmt(text, path, edition))
    });
    let mut results = results.into_iter().map(Option::transpose);
    let mut out = Vec::new();
    for (_, path, old, new) in changed {
        let mut next = || results.next().unwrap_or(Ok(None));
        let (before, after) = (next()?.flatten(), next()?.flatten());
        if old.is_some() && before != old {
            continue;
        }
        // Without a result, the text has a syntax error, and its own check gives the reason.
        if let Some(text) = after
            && text != new
        {
            let before = overlay.doc(&path)?;
            overlay.put(&path, Doc::new(text, &path))?;
            let after = overlay.doc(&path)?;
            out.push(Formatted {
                path,
                before,
                after,
            });
        }
    }
    Ok(out)
}

/// `rustfmt` does not read `Cargo.toml`. A package can have the edition of its workspace.
fn edition(path: &Path) -> Option<String> {
    static EDITION: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?m)^\s*edition\s*=\s*"(\d+)""#).expect("a valid pattern"));
    let manifests = path.ancestors().skip(1).map(|d| d.join("Cargo.toml"));
    let texts = manifests.filter_map(|m| std::fs::read_to_string(m).ok());
    let mut found = texts.filter_map(|t| Some(EDITION.captures(&t)?[1].to_string()));
    found.next()
}

/// `None` if the text has a syntax error.
fn rustfmt(text: &str, path: &Path, edition: &str) -> Result<Option<String>, String> {
    // The nearest directory that exists has the settings.
    let dir = path
        .ancestors()
        .skip(1)
        .find(|d| d.is_dir())
        .ok_or("no directory")?;
    let mut process = Command::new("rustfmt")
        .args(["--edition", edition, "--emit", "stdout"])
        .current_dir(dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start rustfmt: {e}"))?;
    let mut input = process.stdin.take().ok_or("no stdin")?;
    // Without a line end in the text, `rustfmt` takes the one of the system: `\r\n` on Windows.
    let end = if text.contains('\n') { "" } else { "\n" };
    let output = std::thread::scope(|s| {
        s.spawn(move || input.write_all(format!("{text}{end}").as_bytes()));
        process.wait_with_output()
    });
    let output = output.map_err(|e| format!("rustfmt: {e}"))?;
    let text = String::from_utf8(output.stdout).ok();
    Ok(text.filter(|_| output.status.success()))
}
