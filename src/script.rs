//! The meaning of a script: sources and steps with correct values.

use regex::Regex;

use crate::commands::Commands;
use crate::syntax::{Def, Form, Pipe, Pos, RawCall, Value, read};

#[derive(Debug, Clone)]
pub enum Source {
    Sym(String),
    File(String),
    Find(String, Option<String>),
    Match(Regex, Option<String>),
    /// The commands of the project, or the text about one word.
    Help(Option<String>),
    /// The symbols in focus and their links, with signatures or not.
    Map(bool),
    Test(Tests),
}

#[derive(Debug, Clone)]
pub enum Tests {
    /// The tests that reach the changes.
    Changes,
    All,
    Named(String),
}

#[derive(Debug, Clone)]
pub enum Step {
    Body,
    Find(String),
    Match(Regex),
    Line,
    Up,
    Span(String, String),
    Refs,
    All,
    Expect(usize),
    Change(Change),
    Output(Output),
    /// Values that `peek` shows, or none for the selected expression.
    Peek(Vec<String>),
    /// Code to run in the module of the selection.
    Eval(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Change {
    Replace(String),
    Sub(String, String),
    Before(String),
    After(String),
    Delete,
    Create(String),
    Rename(String),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Output {
    Show,
    /// 1-based, inclusive.
    Lines(usize, usize),
    Outline,
    Count,
    /// Also code that the agent saw.
    Context(bool),
    /// Runs the tests that reach the selection.
    Test,
}

#[derive(Debug, Clone)]
pub struct Call<T> {
    pub what: T,
    pub name: String,
    pub pos: Pos,
}

#[derive(Debug, Clone)]
pub struct Statement {
    pub source: Call<Source>,
    pub steps: Vec<Call<Step>>,
}

impl Statement {
    /// The change step, which is always the last one.
    pub fn change(&self) -> Option<&Call<Step>> {
        self.steps
            .last()
            .filter(|s| matches!(s.what, Step::Change(_)))
    }
}

pub const SOURCES: [(&str, &str); 8] = [
    ("sym", "(name)"),
    ("file", "(path)"),
    ("find", "(text) or (text, glob)"),
    ("match", "(regex) or (regex, glob)"),
    ("help", "() or (word)"),
    ("map", "() or (\"signatures\")"),
    ("test", "() or (\"all\") or (name)"),
    ("again", "() or (old, new)"),
];

pub const STEPS: [(&str, &str); 24] = [
    ("body", ""),
    ("find", "(text)"),
    ("match", "(regex)"),
    ("line", ""),
    ("up", ""),
    ("span", "(first, last)"),
    ("refs", ""),
    ("all", ""),
    ("expect", "(number)"),
    ("replace", "(text)"),
    ("sub", "(old, new)"),
    ("before", "(text)"),
    ("after", "(text)"),
    ("delete", ""),
    ("create", "(text)"),
    ("rename", "(name)"),
    ("show", ""),
    ("lines", "(first number, last number)"),
    ("outline", ""),
    ("count", ""),
    ("context", "() or (\"all\")"),
    ("test", ""),
    ("peek", "() or (value, value, ...)"),
    ("eval", "(code) or (code, code, ...)"),
];

pub fn names(list: &[(&str, &str)]) -> String {
    let names: Vec<&str> = list.iter().map(|(n, _)| *n).collect();
    names.join(", ")
}

/// A statement, or a new command.
#[derive(Debug, Clone)]
pub enum Item {
    Statement(Statement),
    Def(Def),
}

/// Reads a script. Its definitions are added to the commands, and work after their place.
pub fn parse(text: &str, commands: &mut Commands) -> Result<Vec<Item>, String> {
    let mut out = Vec::new();
    for form in read(text)? {
        match form {
            Form::Def(def) => {
                commands.define(def.clone())?;
                out.push(Item::Def(def));
            }
            Form::Pipe(pipe) => {
                for pipe in commands.expand(pipe)? {
                    out.push(Item::Statement(build(pipe)?));
                }
            }
        }
    }
    match out.is_empty() {
        true => Err("the script is empty".into()),
        false => Ok(out),
    }
}

/// The meaning of calls without commands of the project.
pub fn build(pipe: Pipe) -> Result<Statement, String> {
    let mut calls = pipe.calls.into_iter();
    let first = calls.next().ok_or("an empty statement")?;
    let RawCall { name, values, pos } = first;
    let what = source(&name, values).map_err(|e| pos.error(e))?;
    let source = Call { what, name, pos };
    let mut steps: Vec<Call<Step>> = Vec::new();
    for RawCall { name, values, pos } in calls {
        if matches!(
            source.what,
            Source::Help(_) | Source::Map(_) | Source::Test(_)
        ) {
            let what = format!("`{}` has no steps", source.name);
            return Err(pos.error(what));
        }
        let what = step(&name, values).map_err(|e| pos.error(e))?;
        if let Some(last) = steps.last() {
            follows(last, &what, &name).map_err(|e| pos.error(e))?;
        }
        steps.push(Call { what, name, pos });
    }
    Ok(Statement { source, steps })
}

/// A change or an output ends its statement.
fn follows(last: &Call<Step>, next: &Step, name: &str) -> Result<(), String> {
    match (&last.what, next) {
        (Step::Output(Output::Lines(..)), Step::Change(_)) => Err(format!(
            "`lines` is for output only, because line numbers move. For `{name}`, select the code with `span(first, last)` or `find(text)`"
        )),
        (Step::Change(_) | Step::Output(_) | Step::Peek(_) | Step::Eval(_), _) => Err(format!(
            "`{}` ends its statement: start a new one before `{name}`",
            last.name
        )),
        _ => Ok(()),
    }
}

fn usage(name: &str, list: &[(&str, &str)]) -> Option<String> {
    let (name, args) = list.iter().find(|(n, _)| *n == name)?;
    Some(match *args {
        "" => format!("`{name}` has no values"),
        args => format!("wrong values: use `{name}` with {args}"),
    })
}

fn regex(text: &str) -> Result<Regex, String> {
    let e = match regex::RegexBuilder::new(text).multi_line(true).build() {
        Ok(r) if text.is_empty() || r.is_match("") => {
            return Err(format!("the regex `{}` matches empty text", r.as_str()));
        }
        Ok(r) => return Ok(r),
        Err(e) => e.to_string(),
    };
    Err(format!("bad regex: {}", e.lines().last().unwrap_or(&e)))
}

fn some(text: String, name: &str) -> Result<String, String> {
    match text.is_empty() {
        true => Err(format!("`{name}` needs a text that is not empty")),
        false => Ok(text),
    }
}

fn source(name: &str, args: Vec<Value>) -> Result<Source, String> {
    let mut args = args.into_iter();
    Ok(match (name, args.next(), args.next(), args.next()) {
        ("sym", Some(Value::Text(n)), None, None) => Source::Sym(some(n, name)?),
        ("file", Some(Value::Text(p)), None, None) => Source::File(some(p, name)?),
        ("find", Some(Value::Text(t)), None, None) => Source::Find(some(t, name)?, None),
        ("find", Some(Value::Text(t)), Some(Value::Text(g)), None) => {
            Source::Find(some(t, name)?, Some(some(g, name)?))
        }
        ("match", Some(Value::Text(r)), None, None) => Source::Match(regex(&r)?, None),
        ("match", Some(Value::Text(r)), Some(Value::Text(g)), None) => {
            Source::Match(regex(&r)?, Some(some(g, name)?))
        }
        ("map", None, ..) => Source::Map(false),
        ("map", Some(Value::Text(w)), None, _) if w == "signatures" => Source::Map(true),
        ("test", None, ..) => Source::Test(Tests::Changes),
        ("test", Some(Value::Text(w)), None, _) if w == "all" => Source::Test(Tests::All),
        ("test", Some(Value::Text(n)), None, _) => Source::Test(Tests::Named(some(n, name)?)),
        ("again", ..) => {
            return Err("`again` is for `run` only, and is alone in its script".into());
        }
        ("help", None, ..) => Source::Help(None),
        ("help", Some(Value::Text(w)), None, _) => Source::Help(Some(w)),
        _ => {
            return Err(usage(name, &SOURCES).unwrap_or_else(|| {
                let valid = names(&SOURCES);
                format!(
                    "a statement starts with a source, and `{name}` is not one. Sources: {valid}"
                )
            }));
        }
    })
}

fn step(name: &str, args: Vec<Value>) -> Result<Step, String> {
    if name == "peek" || (name == "eval" && !args.is_empty()) {
        let text = |v| match v {
            Value::Text(t) => some(t, name),
            _ => Err(format!(
                "wrong values: use `{name}` with text, for example {name}(\"x.len()\")"
            )),
        };
        let values = args.into_iter().map(text).collect::<Result<_, _>>()?;
        return Ok(match name {
            "peek" => Step::Peek(values),
            _ => Step::Eval(values),
        });
    }
    let mut args = args.into_iter();
    Ok(match (name, args.next(), args.next(), args.next()) {
        ("body", None, ..) => Step::Body,
        ("line", None, ..) => Step::Line,
        ("up", None, ..) => Step::Up,
        ("refs", None, ..) => Step::Refs,
        ("all", None, ..) => Step::All,
        ("delete", None, ..) => Step::Change(Change::Delete),
        ("show", None, ..) => Step::Output(Output::Show),
        ("outline", None, ..) => Step::Output(Output::Outline),
        ("count", None, ..) => Step::Output(Output::Count),
        ("context", None, ..) => Step::Output(Output::Context(false)),
        ("context", Some(Value::Text(w)), None, _) if w == "all" => {
            Step::Output(Output::Context(true))
        }
        ("test", None, ..) => Step::Output(Output::Test),
        ("expect", Some(Value::Number(n)), None, _) => Step::Expect(n),
        ("find", Some(Value::Text(t)), None, _) => Step::Find(some(t, name)?),
        ("find" | "match", Some(Value::Text(_)), Some(Value::Text(_)), None) => {
            return Err(format!(
                "a glob is valid only if `{name}` starts the statement"
            ));
        }
        ("match", Some(Value::Text(r)), None, _) => Step::Match(regex(&r)?),
        ("replace", Some(Value::Text(t)), None, _) => Step::Change(Change::Replace(t)),
        ("before", Some(Value::Text(t)), None, _) => Step::Change(Change::Before(some(t, name)?)),
        ("after", Some(Value::Text(t)), None, _) => Step::Change(Change::After(some(t, name)?)),
        ("create", Some(Value::Text(t)), None, _) => Step::Change(Change::Create(t)),
        ("rename", Some(Value::Text(t)), None, _) => Step::Change(Change::Rename(some(t, name)?)),
        ("sub", Some(Value::Text(a)), Some(Value::Text(b)), None) => {
            Step::Change(Change::Sub(some(a, name)?, b))
        }
        ("span", Some(Value::Text(a)), Some(Value::Text(b)), None) => {
            if a.contains('\n') || b.contains('\n') {
                return Err("`span` needs a part of one line for each text".into());
            }
            Step::Span(some(a, name)?, some(b, name)?)
        }
        ("lines", Some(Value::Number(a)), Some(Value::Number(b)), None) => {
            if a == 0 || a > b {
                return Err("`lines(a, b)` needs 1 <= a <= b".into());
            }
            Step::Output(Output::Lines(a, b))
        }
        _ => {
            return Err(usage(name, &STEPS).unwrap_or_else(|| {
                let valid = names(&STEPS);
                match usage(name, &SOURCES) {
                    Some(_) => format!("`{name}` is a source: start a new statement for it"),
                    None => format!("unknown step `{name}`. Steps: {valid}"),
                }
            }));
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(text: &str) -> Result<Vec<Item>, String> {
        super::parse(text, &mut Commands::default())
    }

    fn statements(all: Vec<Item>) -> Vec<Statement> {
        let only = |i| match i {
            Item::Statement(s) => Some(s),
            Item::Def(_) => None,
        };
        all.into_iter().filter_map(only).collect()
    }

    /// One line for each statement, as `source > step > step`.
    fn shape(text: &str) -> String {
        match parse(text) {
            Err(e) => format!("ERR {e}"),
            Ok(all) => statements(all)
                .iter()
                .map(|s| {
                    let steps = s.steps.iter().map(|c| c.name.clone());
                    let all: Vec<_> = std::iter::once(s.source.name.clone())
                        .chain(steps)
                        .collect();
                    all.join(" > ")
                })
                .collect::<Vec<_>>()
                .join("; "),
        }
    }

    fn replaced(text: &str) -> String {
        match &statements(parse(text).unwrap())[0].steps[0].what {
            Step::Change(Change::Replace(t)) => t.clone(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn statements_and_pipes() {
        for (text, want) in [
            ("sym(\"load\")\n  | rename(\"load_doc\")", "sym > rename"),
            ("sym(\"a\") | body |\n show", "sym > body > show"),
            ("sym(\"a\"); sym(\"b\") | show;", "sym; sym > show"),
            (
                "// first\nsym(\"a\") // why\n// between\n| up\n\nfile(\"x\")",
                "sym > up; file",
            ),
            ("find(\"// no comment\", \"*.rs\") | all()", "find > all"),
            ("sym(\n  \"a\",\n)", "sym"),
        ] {
            assert_eq!(shape(text), want, "{text}");
        }
    }

    #[test]
    fn text_literals() {
        for (text, want) in [
            (r#""a\n\t\\\"b""#, "a\n\t\\\"b"),
            (r##"r#"println!("a\n");"#"##, r#"println!("a\n");"#),
            (r#"r"\d""#, r"\d"),
            (r###"r##"x"#y"##"###, "x\"#y"),
            ("\"é\n2\"", "é\n2"),
        ] {
            assert_eq!(replaced(&format!("sym(\"f\") | replace({text})")), want);
        }
    }

    #[test]
    fn errors_name_the_place() {
        for (text, parts) in [
            (
                "sym(\"f\")\n| remove",
                &["statement 1, line 2:3", "`remove`", "delete, create"][..],
            ),
            (
                "sym(\"a\")\nload(\"b\")",
                &["statement 2, line 2:1", "sym, file"],
            ),
            (
                "file(\"a.rs\") | lines(3, 5) | delete",
                &["line 1:30", "span(", "find("],
            ),
            (
                "sym(\"f\") | delete | show",
                &["`delete` ends its statement"],
            ),
            ("sym(\"f\") | file(\"x\")", &["is a source"]),
            ("sym(\"f\") | replace", &["wrong values", "(text)"]),
            ("sym(\"f\") | expect(\"2\")", &["(number)"]),
            ("sym(\"f\") | body(1)", &["has no values"]),
            ("sym(\"f\") | match(\"(\")", &["bad regex"]),
            ("sym(\"f\") | match(\"x*\")", &["empty text"]),
            ("sym(\"f\") show", &["line 1:10", "expected `|`"]),
            ("sym(\"f", &["line 1:5", "no end"]),
            ("sym(r#\"f\")", &["no end `\"#`"]),
            ("sym(\"f\") | after(r#\"\"#[test]\"#)", &["use r##"]),
            ("sym(\"\\d\")", &["unknown escape", "raw text"]),
            ("sym(\"f\") | lines(5, 3)", &["1 <= a <= b"]),
            ("| show", &["expected a source"]),
            (
                "sym(\"f\") | expect(99999999999999999999999)",
                &["too large"],
            ),
            (" // only a comment", &["empty"]),
        ] {
            let error = parse(text).unwrap_err();
            for part in parts {
                assert!(error.contains(part), "{text}: {error}");
            }
        }
    }

    #[test]
    fn random_scripts_do_not_panic() {
        let parts = [
            "sym", "file", "find", "match", "show", "lines", "(", ")", "\"", "\"a\"", "r#\"",
            "\"#", "r\"", "|", ";", "\n", "//", "\\", "é", " ", ",", "12", "def ", "{", "}", "$x",
            "help", "#", "x", "\r\n", "\u{2028}",
        ];
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        let mut random = |n: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed % n as u64) as usize
        };
        let mut good = 0;
        for _ in 0..100_000 {
            let count = random(12);
            let text: String = (0..count).map(|_| parts[random(parts.len())]).collect();
            good += usize::from(parse(&text).is_ok());
        }
        assert!(good > 0);
    }
}
