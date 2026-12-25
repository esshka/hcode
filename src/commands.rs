//! The commands that the agent added to the project. They live in one file with their text, so
//! Git, undo, and a person can work with them.

use std::collections::HashSet;
use std::path::PathBuf;

use anchor_mcp::doc::Doc;

use crate::overlay::{Located, Overlay};
use crate::script::{SOURCES, STEPS, build};
use crate::syntax::{Def, Form, Pipe, Pos, RawCall, Value, read};

pub const FILE: &str = ".hcode/commands.hc";
/// Commands can use commands. More levels than this are a circle.
const MAX_DEPTH: usize = 16;
/// The size of one statement after all commands are in it.
const MAX_CALLS: usize = 1000;

#[derive(Default)]
pub struct Commands {
    defs: Vec<Def>,
    /// The reason why the file cannot be read.
    broken: Option<String>,
}

fn is_builtin(name: &str) -> bool {
    let mut all = SOURCES.iter().chain(&STEPS);
    name == "def" || all.any(|(n, _)| *n == name)
}

/// Puts the values in place of `$name` and `${name}`. Other text with `$` stays.
fn fill(text: &str, params: &[String], values: &[Value]) -> String {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = String::new();
    let mut rest = text;
    while let Some(at) = rest.find('$') {
        out += &rest[..at];
        let after = &rest[at + 1..];
        let inner = after.strip_prefix('{').and_then(|a| a.split_once('}'));
        let plain = &after[..after.find(|c| !word(c)).unwrap_or(after.len())];
        let (name, size) = match inner {
            Some((name, _)) => (name, name.len() + 2),
            None => (plain, plain.len()),
        };
        let value = params.iter().position(|p| p == name).map(|i| &values[i]);
        match value {
            Some(Value::Text(t)) => out += t,
            Some(Value::Number(n)) => out += &n.to_string(),
            _ => out += &rest[at..at + 1 + size],
        }
        rest = &after[size..];
    }
    out + rest
}

impl Commands {
    pub fn load(overlay: &mut Overlay) -> Commands {
        let text = match overlay.locate(FILE) {
            Ok(Located::File(path)) => overlay.doc(&path).map(|d| d.text.clone()),
            Ok(_) => return Commands::default(),
            Err(e) => Err(e),
        };
        let mut all = Commands::default();
        if let Err(e) = text.and_then(|t| all.add_all(&t)) {
            all.broken = Some(format!("{FILE} has an error: {e}"));
        }
        all
    }

    fn add_all(&mut self, text: &str) -> Result<(), String> {
        for form in read(text)? {
            match form {
                Form::Def(def) => self.define(def)?,
                Form::Pipe(_) => return Err("only definitions can be in this file".into()),
            }
        }
        Ok(())
    }

    fn find(&self, name: &str) -> Option<&Def> {
        self.defs.iter().find(|d| d.name == name)
    }

    /// Adds a command, or replaces the one with this name.
    pub fn define(&mut self, def: Def) -> Result<(), String> {
        if let Some(e) = &self.broken {
            return Err(def.pos.error(e));
        }
        self.check(&def)
            .map_err(|e| match e.starts_with("statement") {
                true => e,
                false => def.pos.error(e),
            })?;
        self.defs.retain(|d| d.name != def.name);
        self.defs.push(def);
        Ok(())
    }

    fn check(&self, def: &Def) -> Result<(), String> {
        let name = &def.name;
        if name.is_empty() || is_builtin(name) {
            return Err(format!("`{name}` cannot be the name of a command"));
        }
        let is_step = def
            .body
            .first()
            .ok_or("a command needs a statement")?
            .is_open;
        if def.body.iter().any(|p| p.is_open) && !(is_step && def.body.len() == 1) {
            return Err("a command that starts with `|` has only one statement".into());
        }
        for call in def.body.iter().flat_map(|p| &p.calls) {
            if self.uses(&call.name, name, &mut HashSet::new()) {
                return Err(call.pos.error(format!("`{name}` cannot use itself")));
            }
            for v in &call.values {
                if let Value::Param(p) = v
                    && !def.params.contains(p)
                {
                    return Err(call
                        .pos
                        .error(format!("`${p}` is not a parameter of `{name}`")));
                }
            }
        }
        // A try with example values finds wrong names and wrong numbers of values.
        let example = |p: &String| match self.is_number(def, p, 0) {
            true => Value::Number(1),
            false => Value::Text("x".into()),
        };
        let values: Vec<Value> = def.params.iter().map(example).collect();
        for mut pipe in self.filled(def, &values, &def.pos)? {
            if pipe.is_open {
                pipe.calls.insert(0, source_for(&def.pos));
            }
            for pipe in self.expand_at(pipe, 1, &mut 0)? {
                build(pipe)?;
            }
        }
        Ok(())
    }

    /// True if `from` is this command, or uses it at any level.
    fn uses(&self, from: &str, name: &str, known: &mut HashSet<String>) -> bool {
        let inner = self.find(from).filter(|_| known.insert(from.to_string()));
        let mut calls = inner.iter().flat_map(|d| &d.body).flat_map(|p| &p.calls);
        from == name || calls.any(|c| self.uses(&c.name, name, known))
    }

    /// True if the value goes to a step that needs a number.
    fn is_number(&self, def: &Def, param: &str, depth: usize) -> bool {
        let calls = def.body.iter().flat_map(|p| &p.calls);
        let mut uses = calls.flat_map(|c| c.values.iter().enumerate().map(move |v| (c, v)));
        uses.any(|(call, (i, v))| {
            let is_it = matches!(v, Value::Param(p) if p == param);
            let deeper = || {
                let inner = self.find(&call.name).filter(|_| depth < MAX_DEPTH);
                let name = inner.and_then(|d| Some((d, d.params.get(i)?)));
                name.is_some_and(|(d, p)| self.is_number(d, p, depth + 1))
            };
            is_it && (matches!(&*call.name, "expect" | "lines") || deeper())
        })
    }

    /// The statements of a command with these values.
    fn filled(&self, def: &Def, values: &[Value], at: &Pos) -> Result<Vec<Pipe>, String> {
        if values.len() != def.params.len() {
            return Err(at.error(format!("wrong values: use `{}`", def.usage())));
        }
        let pos = Pos {
            command: Some(def.name.as_str().into()),
            ..at.clone()
        };
        let value = |v: &Value| match v {
            Value::Text(t) => Value::Text(fill(t, &def.params, values)),
            Value::Param(p) => {
                let i = def.params.iter().position(|q| q == p);
                i.map_or_else(|| v.clone(), |i| values[i].clone())
            }
            Value::Number(_) => v.clone(),
        };
        let call = |c: &RawCall| RawCall {
            name: c.name.clone(),
            values: c.values.iter().map(value).collect(),
            pos: pos.clone(),
        };
        let pipe = |p: &Pipe| Pipe {
            is_open: p.is_open,
            calls: p.calls.iter().map(call).collect(),
        };
        Ok(def.body.iter().map(pipe).collect())
    }

    /// Puts the statements and steps of commands in place of their names.
    pub fn expand(&self, pipe: Pipe) -> Result<Vec<Pipe>, String> {
        self.expand_at(pipe, 0, &mut 0)
    }

    fn expand_at(&self, pipe: Pipe, depth: usize, count: &mut usize) -> Result<Vec<Pipe>, String> {
        let mut done: Vec<Pipe> = Vec::new();
        let mut calls: Vec<RawCall> = Vec::new();
        for (i, call) in pipe.calls.into_iter().enumerate() {
            let RawCall { name, values, pos } = &call;
            *count += 1;
            if *count > MAX_CALLS {
                return Err(pos.error(format!("more than {MAX_CALLS} steps in one statement")));
            }
            if let Some(Value::Param(p)) = values.iter().find(|v| matches!(v, Value::Param(_))) {
                return Err(pos.error(format!("`${p}` is only for a definition with `def`")));
            }
            let Some(def) = self.find(name) else {
                if let (Some(e), false) = (&self.broken, is_builtin(name)) {
                    return Err(pos.error(format!("`{name}` is not known. {e}")));
                }
                calls.push(call);
                continue;
            };
            if depth >= MAX_DEPTH {
                return Err(pos.error(format!("`{name}` uses itself")));
            }
            let is_first = i == 0 && !pipe.is_open;
            for (n, inner) in self.filled(def, values, pos)?.into_iter().enumerate() {
                if inner.is_open == is_first {
                    return Err(pos.error(match is_first {
                        true => format!("`{name}` is a step: select code before it"),
                        false => format!("`{name}` is a statement: start a new one for it"),
                    }));
                }
                if n > 0 {
                    let calls = std::mem::take(&mut calls);
                    done.push(Pipe {
                        is_open: false,
                        calls,
                    });
                }
                let mut inner = self.expand_at(inner, depth + 1, count)?;
                // The next steps continue the last statement.
                calls.extend(inner.pop().map(|p| p.calls).unwrap_or_default());
                done.extend(inner);
            }
        }
        done.push(Pipe {
            is_open: pipe.is_open,
            calls,
        });
        Ok(done)
    }

    /// One line for each command, or the text about one word.
    pub fn help(&self, word: Option<&str>, language: &str) -> Result<Vec<String>, String> {
        let rows = |t: &str| t.lines().map(str::to_string).collect();
        let Some(word) = word else {
            let mut out: Vec<String> = self.broken.iter().cloned().collect();
            for d in &self.defs {
                let doc = if d.doc.is_empty() { "" } else { ": " };
                let step = if d.body[0].is_open { "| " } else { "" };
                out.push(format!("{step}{}{doc}{}", d.usage(), d.doc));
            }
            if self.defs.is_empty() {
                out.push("this project has no commands. Make one with `def`".into());
            }
            out.push(
                "help(\"name\") shows one command or step. help(\"language\") shows all".into(),
            );
            return Ok(out);
        };
        if word == "language" {
            return Ok(rows(language));
        }
        if let Some(d) = self.find(word) {
            return Ok(rows(&d.text));
        }
        let is_about = |l: &&str| {
            let l = l.strip_prefix('|').unwrap_or_default();
            ["`", "("]
                .iter()
                .any(|end| l.contains(&format!("`{word}{end}")))
        };
        let found: Vec<String> = language
            .lines()
            .filter(is_about)
            .map(str::to_string)
            .collect();
        match found.is_empty() {
            true => Err(format!("there is no command or step `{word}`")),
            false => Ok(found),
        }
    }
}

/// A source for the check of a command that is only a step.
fn source_for(pos: &Pos) -> RawCall {
    RawCall {
        name: "sym".into(),
        values: vec![Value::Text("x".into())],
        pos: pos.clone(),
    }
}

impl Def {
    fn usage(&self) -> String {
        format!("{}({})", self.name, self.params.join(", "))
    }
}

/// Writes a definition to the file of the project, in place of one with the same name.
pub fn store(overlay: &mut Overlay, def: &Def) -> Result<(), String> {
    let path: PathBuf = match overlay.locate(FILE)? {
        Located::Missing(path) => {
            return overlay.create(&path, &format!("{}\n", def.text));
        }
        Located::File(path) => path,
        Located::Dir(_) => return Err(format!("{FILE} is a directory")),
    };
    let doc = overlay.doc(&path)?;
    let old = read(&doc.text)?.into_iter().find_map(|f| match f {
        Form::Def(d) if d.name == def.name => Some(d.span),
        _ => None,
    });
    let text = match old {
        Some(span) => format!(
            "{}{}{}",
            &doc.text[..span.start],
            def.text,
            &doc.text[span.end..]
        ),
        None if doc.text.trim().is_empty() => format!("{}\n", def.text),
        None => format!("{}\n\n{}\n", doc.text.trim_end(), def.text),
    };
    let new = Doc::new(text, &path);
    overlay.put(&path, new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::script::{Item, parse};

    fn steps(text: &str) -> Result<Vec<String>, String> {
        let all = parse(text, &mut Commands::default())?;
        let all = all.iter().filter_map(|i| match i {
            Item::Statement(s) => Some(format!(
                "{:?} {:?}",
                s.source.what,
                s.steps.iter().map(|c| &c.what).collect::<Vec<_>>()
            )),
            Item::Def(_) => None,
        });
        Ok(all.collect())
    }

    #[test]
    fn a_command_is_the_same_as_its_text() {
        for (with, without) in [
            (
                r#"def tries(a, b) { find("retry($a)") | all | replace("retry(${b})") }; tries("1", 3)"#,
                r#"find("retry(1)") | all | replace("retry(3)")"#,
            ),
            (
                "def log(t) {\n  | body\n  | before(\"  log($t); $x $$\")\n}\nsym(\"f\") | log(\"a\")",
                r#"sym("f") | body | before("  log(a); $x $$")"#,
            ),
            (
                "def two(n) { sym(\"a\") | delete; find($n) | expect(2) }\ntwo(\"q\") | line | delete",
                "sym(\"a\") | delete\nfind(\"q\") | expect(2) | line | delete",
            ),
            (
                "def n(k) { | expect($k) }\ndef m(t, k) { find($t) | n($k) }\nm(\"x\", 4) | delete",
                r#"find("x") | expect(4) | delete"#,
            ),
            (
                "def t() { match(\"\\btest\\b\") }; t | count",
                r#"match(r"\btest\b") | count"#,
            ),
        ] {
            assert_eq!(steps(with).unwrap(), steps(without).unwrap(), "{with}");
        }
    }

    #[test]
    fn wrong_commands_are_errors() {
        for (text, part) in [
            (r#"def sym(a) { find($a) }"#, "cannot be the name"),
            (r#"def a() { }"#, "needs a statement"),
            (r#"def a() { a() }"#, "cannot use itself"),
            (r#"def a(x) { find($y) }"#, "`$y` is not a parameter"),
            (
                r#"def a() { find("x") | nothing }"#,
                "unknown step `nothing`",
            ),
            (r#"def a() { find("x") | replace }"#, "wrong values"),
            (r#"def a(x) { find($x) }; a()"#, "use `a(x)`"),
            (r#"def a() { | up }; a()"#, "is a step"),
            (r#"def a() { find("x") }; sym("f") | a"#, "is a statement"),
            (r#"def a( { find("x") }"#, "The form is"),
            (r#"def a(x, x) { find("x") }"#, "expected a new name"),
            (r#"find($x)"#, "only for a definition"),
            (
                "def a() { find(\"x\") | delete }; a | up",
                "`delete` ends its statement",
            ),
            (
                r#"def a() { find("x") }; def b() { a() }; def a() { b() }"#,
                "cannot use itself",
            ),
        ] {
            let e = steps(text).unwrap_err();
            assert!(e.contains(part), "{text}: {e}");
        }
    }

    #[test]
    fn commands_have_a_size_limit() {
        let mut text = r#"def c0() { find("x") }"#.to_string();
        for i in 1..10 {
            text += &format!("\ndef c{i}() {{ {} }}", format!("c{}; ", i - 1).repeat(10));
        }
        assert!(steps(&text).unwrap_err().contains("more than 1000 steps"));
    }
}
