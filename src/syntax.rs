//! The form of a script: text to calls with values, without their meaning.

use std::fmt::Display;
use std::ops::Range;
use std::sync::Arc;

use crate::script::{SOURCES, STEPS, names};

#[derive(Debug, Clone, PartialEq)]
pub struct Pos {
    pub statement: usize,
    pub line: usize,
    pub column: usize,
    /// The command of the project that this step comes from.
    pub command: Option<Arc<str>>,
}

impl Pos {
    pub fn error(&self, what: impl Display) -> String {
        let command = self.command.as_ref();
        let command = command.map_or(String::new(), |c| format!(", in `{c}`"));
        format!(
            "statement {}, line {}:{}{command}: {what}",
            self.statement, self.line, self.column
        )
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Text(String),
    Number(usize),
    /// `$name`, in a definition only.
    Param(String),
}

#[derive(Debug, Clone)]
pub struct RawCall {
    pub name: String,
    pub values: Vec<Value>,
    pub pos: Pos,
}

/// Calls with `|` between them.
#[derive(Debug, Clone)]
pub struct Pipe {
    /// It starts with `|`, in a definition only.
    pub is_open: bool,
    pub calls: Vec<RawCall>,
}

#[derive(Debug, Clone)]
pub struct Def {
    pub name: String,
    pub params: Vec<String>,
    pub doc: String,
    pub body: Vec<Pipe>,
    /// The definition with the comment above it.
    pub text: String,
    pub span: Range<usize>,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub enum Form {
    Pipe(Pipe),
    Def(Def),
}

pub fn read(text: &str) -> Result<Vec<Form>, String> {
    let mut p = Parser {
        text,
        at: 0,
        statement: 0,
    };
    let mut out = Vec::new();
    loop {
        p.blank(true);
        while p.eat(';') {
            p.blank(true);
        }
        if p.peek().is_none() {
            break;
        }
        p.statement += 1;
        out.push(p.form()?);
    }
    Ok(out)
}

struct Parser<'t> {
    text: &'t str,
    at: usize,
    statement: usize,
}

impl Parser<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn eat(&mut self, c: char) -> bool {
        let found = self.peek() == Some(c);
        if found {
            self.at += c.len_utf8();
        }
        found
    }

    /// Skips spaces and comments, and line ends if `lines` is set.
    fn blank(&mut self, lines: bool) {
        loop {
            let rest = self.rest();
            let code = rest.trim_start_matches(|c: char| c.is_whitespace() && (lines || c != '\n'));
            let skipped = rest.len() - code.len();
            let comment = match code.starts_with("//") {
                true => code.find('\n').unwrap_or(code.len()),
                false => 0,
            };
            self.at += skipped + comment;
            if comment == 0 {
                return;
            }
        }
    }

    fn pos(&self) -> Pos {
        let before = &self.text[..self.at];
        let start = before.rfind('\n').map_or(0, |i| i + 1);
        Pos {
            command: None,
            statement: self.statement,
            line: before.matches('\n').count() + 1,
            column: before[start..].chars().count() + 1,
        }
    }

    fn found(&self) -> String {
        match self.peek() {
            None => "the end of the script".into(),
            Some('\n') => "the end of the line".into(),
            Some(c) => format!("`{c}`"),
        }
    }

    fn form(&mut self) -> Result<Form, String> {
        let is_def = self
            .rest()
            .strip_prefix("def")
            .is_some_and(|r| r.starts_with([' ', '\t']));
        match is_def {
            true => self.def().map(Form::Def),
            false => {
                let pipe = self.pipe(false)?;
                self.end(None)?;
                Ok(Form::Pipe(pipe))
            }
        }
    }

    /// The end of a statement. In a definition, `}` is one too.
    fn end(&mut self, close: Option<char>) -> Result<(), String> {
        self.blank(false);
        let next = self.peek();
        if matches!(next, None | Some('\n' | ';')) || next == close {
            return Ok(());
        }
        let what = format!("expected `|`, a new line, or `;`, found {}", self.found());
        Err(self.pos().error(what))
    }

    fn pipe(&mut self, is_open: bool) -> Result<Pipe, String> {
        let mut calls = Vec::new();
        if !is_open {
            calls.push(self.call("a source", &SOURCES)?);
        }
        loop {
            let end = self.at;
            self.blank(true);
            if !self.eat('|') {
                self.at = end;
                break;
            }
            self.blank(true);
            calls.push(self.call("a step", &STEPS)?);
        }
        Ok(Pipe { is_open, calls })
    }

    fn word(&self) -> String {
        let word = |c: char| c.is_alphanumeric() || c == '_';
        let rest = self.rest();
        rest[..rest.find(|c| !word(c)).unwrap_or(rest.len())].to_string()
    }

    fn need(&mut self, c: char, form: &str) -> Result<(), String> {
        self.blank(true);
        match self.eat(c) {
            true => Ok(()),
            false => {
                let what = format!("expected `{c}`, found {}. The form is {form}", self.found());
                Err(self.pos().error(what))
            }
        }
    }

    fn def(&mut self) -> Result<Def, String> {
        const FORM: &str = "`def name(a, b) { statements }`";
        let (pos, start) = (self.pos(), self.at);
        self.at += "def".len();
        self.blank(false);
        let name = self.word();
        self.at += name.len();
        self.need('(', FORM)?;
        let mut params = Vec::new();
        loop {
            self.blank(true);
            if self.eat(')') {
                break;
            }
            let param = self.word();
            if param.is_empty() || params.contains(&param) {
                let what = format!(
                    "expected a new name, found {}. The form is {FORM}",
                    self.found()
                );
                return Err(self.pos().error(what));
            }
            self.at += param.len();
            params.push(param);
            self.blank(true);
            if self.peek() != Some(')') {
                self.need(',', FORM)?;
            }
        }
        self.need('{', FORM)?;
        let mut body = Vec::new();
        loop {
            self.blank(true);
            while self.eat(';') {
                self.blank(true);
            }
            if self.eat('}') {
                break;
            }
            let is_open = self.peek() == Some('|');
            body.push(self.pipe(is_open)?);
            self.end(Some('}'))?;
        }
        let (doc, above) = comment_above(self.text, start);
        let span = above..self.at;
        self.end(None)?;
        Ok(Def {
            name,
            params,
            doc,
            body,
            text: self.text[span.clone()].to_string(),
            span,
            pos,
        })
    }

    fn call(&mut self, kind: &str, valid: &[(&str, &str)]) -> Result<RawCall, String> {
        let pos = self.pos();
        let name = self.word();
        if name.is_empty() {
            let found = self.found();
            let what = format!("expected {kind} ({}), found {found}", names(valid));
            return Err(pos.error(what));
        }
        self.at += name.len();
        let mut values = Vec::new();
        if self.eat('(') {
            loop {
                self.blank(true);
                if self.eat(')') {
                    break;
                }
                values.push(self.value(name == "match")?);
                self.blank(true);
                if !self.eat(',') && self.peek() != Some(')') {
                    let is_raw = self.text[..self.at].trim_end().ends_with("\"#");
                    let hint = match is_raw {
                        true => {
                            ". The raw text ended before this place: if it has `\"#` in it, use r##\"...\"##"
                        }
                        false => "",
                    };
                    let what = format!("expected `,` or `)`, found {}{hint}", self.found());
                    return Err(self.pos().error(what));
                }
            }
        }
        Ok(RawCall { name, values, pos })
    }

    fn value(&mut self, is_regex: bool) -> Result<Value, String> {
        let pos = self.pos();
        let rest = self.rest();
        if rest.starts_with('"') {
            self.at += 1;
            return self.escaped(pos, is_regex).map(Value::Text);
        }
        if let Some(raw) = rest.strip_prefix('r') {
            let marks = raw.len() - raw.trim_start_matches('#').len();
            if let Some(body) = raw[marks..].strip_prefix('"') {
                let end = format!("\"{}", "#".repeat(marks));
                let size = body
                    .find(&end)
                    .ok_or_else(|| pos.error(format!("this raw text has no end `{end}`")))?;
                let text = body[..size].to_string();
                self.at += 1 + marks + 1 + size + end.len();
                return Ok(Value::Text(text));
            }
        }
        if self.eat('$') {
            let name = self.word();
            self.at += name.len();
            return Ok(Value::Param(name));
        }
        let rest = self.rest();
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        if digits > 0 {
            let number = rest[..digits].parse();
            self.at += digits;
            return number
                .map(Value::Number)
                .map_err(|_| pos.error("this number is too large"));
        }
        let what = format!(
            "expected \"text\", r#\"raw text\"#, or a number, found {}",
            self.found()
        );
        Err(pos.error(what))
    }

    /// In a regular expression, `\d` and similar escapes stay as they are.
    fn escaped(&mut self, start: Pos, is_regex: bool) -> Result<String, String> {
        let mut out = String::new();
        loop {
            let pos = self.pos();
            let c = self
                .peek()
                .ok_or_else(|| start.error("this text has no end `\"`"))?;
            self.at += c.len_utf8();
            match c {
                '"' => return Ok(out),
                '\\' => {
                    let next = self.peek();
                    out.push(match next {
                        Some('n') => '\n',
                        Some('t') => '\t',
                        Some(c @ ('\\' | '"')) => c,
                        Some(c) if is_regex => {
                            out.push('\\');
                            self.at += c.len_utf8();
                            out.push(c);
                            continue;
                        }
                        _ => {
                            let hint = "use \\n, \\t, \\\\, \\\", or raw text r#\"...\"#";
                            return Err(pos.error(format!("unknown escape: {hint}")));
                        }
                    });
                    self.at += 1;
                }
                c => out.push(c),
            }
        }
    }
}

/// The text of the comment lines directly above a place, and their start.
fn comment_above(text: &str, at: usize) -> (String, usize) {
    let mut start = text[..at].rfind('\n').map_or(0, |i| i + 1);
    if !text[start..at].trim().is_empty() {
        return (String::new(), at);
    }
    let mut lines = Vec::new();
    while start > 0 {
        let above = text[..start - 1].rfind('\n').map_or(0, |i| i + 1);
        let Some(line) = text[above..start].trim().strip_prefix("//") else {
            break;
        };
        lines.insert(0, line.trim().to_string());
        start = above;
    }
    (lines.join(" "), start)
}
