//! One call from start to end. The session is the only state that changes between calls.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anchor_mcp::store::Workspace;
use clap::ValueEnum;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::again::corrected;
use crate::change::check_syntax;
use crate::commands::Commands;
use crate::commit::{Failure, FileChange, Transaction};
use crate::cpp;
use crate::cpp_peek;
use crate::exec::{Done, Env, Fault, exec};
use crate::format::format;
use crate::guard::lost;
use crate::memory::Memory;
use crate::overlay::Overlay;
use crate::peek::{Probes, insert};
use crate::report::{changes, difference, render};
use crate::script::{Item, Output, Source, Step, parse};
use crate::servers::Servers;
use crate::syntax::Pos;
use crate::testing::{Plan, name_of};
use crate::verify::{PEEK_IS_OFF, Verify};

const DEFAULT_TIMEOUT: u64 = 300;
const MAX_PEEK_TESTS: usize = 5;
const PEEK_HINT: &str = "`find(\"expression\") | peek` needs a full expression, and peek(\"value\") a line where a statement can start";
const EVAL_HINT: &str = "`eval` needs an expression, or statements with an expression at the end: eval(\"let x = f(1); x + 2\")";

#[derive(Debug, Clone, Copy, Default, PartialEq, Deserialize, JsonSchema, ValueEnum)]
#[serde(rename_all = "snake_case")]
#[schemars(inline)]
pub enum Mode {
    #[default]
    Strict,
    Report,
    Off,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct LookParams {
    pub script: String,
    /// Maximum tokens of the answer (default 8000)
    pub budget: Option<usize>,
}

#[derive(Debug, Default, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct RunParams {
    pub script: String,
    /// strict: undo the script if it adds a compiler error or breaks a test. report: keep it and list the errors. off: no compiler
    #[serde(default)]
    pub check: Mode,
    /// Time limit of the compiler and of the tests in seconds (default 300)
    pub timeout: Option<u64>,
    /// Show the difference and write nothing
    #[serde(default)]
    pub dry_run: bool,
    /// Maximum tokens of the answer (default 8000)
    pub budget: Option<usize>,
}

pub struct Session {
    ws: Workspace,
    roots: Vec<PathBuf>,
    no_exec: bool,
    servers: Servers,
    memory: Memory,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Failure::Rejected(e) => write!(f, "REJECTED: nothing written\n{e}"),
            Failure::Failed(e) => write!(f, "FAILED: {e}"),
        }
    }
}

impl Session {
    /// Without `roots`, a script can open all files, and a search looks in `cwd`.
    pub fn new(cwd: &Path, roots: &[PathBuf], no_exec: bool) -> Result<Session, String> {
        let ws = Workspace::new(cwd, roots)?;
        let real = |p: &PathBuf| {
            let path = p.canonicalize();
            path.map_err(|e| format!("{}: {e}", p.display()))
        };
        let mut all: Vec<PathBuf> = roots.iter().map(real).collect::<Result<_, _>>()?;
        if all.is_empty() {
            all.push(ws.cwd.clone());
        }
        Ok(Session {
            ws,
            roots: all,
            no_exec,
            servers: Servers::new(no_exec),
            memory: Memory::default(),
        })
    }

    /// For a session with more than one call: the next one can need the language server.
    pub fn warm(&mut self) {
        self.servers.warm(&self.ws.cwd);
    }
    pub fn look(&mut self, p: &LookParams) -> Result<String, String> {
        self.memory.call += 1;
        let mut overlay = Overlay::new(&self.ws, &self.roots)?;
        let mut commands = Commands::load(&mut overlay);
        let script = parse(&p.script, &mut commands)?;
        if let Some((name, pos)) = script.iter().find_map(changes_code) {
            return Err(pos.error(format!("`{name}` changes code: use `run` for it")));
        }
        if let Some((name, pos)) = script.iter().find_map(runs_code) {
            return Err(pos.error(format!("`{name}` runs code: use `run` for it")));
        }
        let mut env = Env {
            overlay: &mut overlay,
            servers: &mut self.servers,
            commands: &commands,
            memory: &self.memory,
        };
        let done = exec(&script, &mut env).map_err(|f| f.text)?;
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let (text, shown) = render(&show, &done.notes, &done.outputs, p.budget);
        let call = self.memory.call;
        shown
            .iter()
            .for_each(|s| self.memory.seen.show(s, &s.doc, call));
        done.focused.into_iter().for_each(|f| self.memory.focus(f));
        Ok(text)
    }

    /// True if `again` has a script.
    pub fn has_kept(&self) -> bool {
        self.memory.kept.is_some()
    }
    pub fn run(&mut self, p: &RunParams) -> Result<String, Failure> {
        self.memory.call += 1;
        let kept = self.memory.kept.as_deref();
        let again = corrected(&p.script, kept).map_err(Failure::Rejected)?;
        let is_again = again.is_some();
        let text = again.unwrap_or_else(|| p.script.clone());
        let result = self.run_text(p, &text);
        match &result {
            Err(Failure::Rejected(_)) => self.memory.kept = Some(text),
            Ok(_) if p.dry_run => self.memory.kept = Some(text),
            Ok(_) if !is_again && !self.memory.has_written() => {}
            _ => self.memory.kept = None,
        }
        result
    }

    fn run_text(&mut self, p: &RunParams, text: &str) -> Result<String, Failure> {
        let rejected = Failure::Rejected;
        let call = self.memory.call;
        let mut overlay = Overlay::new(&self.ws, &self.roots).map_err(rejected)?;
        let mut commands = Commands::load(&mut overlay);
        let script = parse(text, &mut commands).map_err(rejected)?;
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let mut env = Env {
            overlay: &mut overlay,
            servers: &mut self.servers,
            commands: &commands,
            memory: &self.memory,
        };
        let mut done = match exec(&script, &mut env) {
            Ok(done) => done,
            Err(Fault { text, current }) => {
                let (text, shown) = render(&show, &[text], &current, p.budget);
                shown
                    .iter()
                    .for_each(|s| self.memory.seen.show(s, &s.doc, call));
                return Err(rejected(text));
            }
        };
        if !done.peeks.is_empty() {
            if overlay.changed().next().is_some() {
                let what =
                    "`peek` and `eval` need a script without changes. Write the change first";
                return Err(rejected(what.into()));
            }
            let cpp = done.peeks.iter().filter(|k| cpp::is_cpp(&k.place.path));
            match cpp.count() {
                0 => {}
                n if n == done.peeks.len() => {
                    drop(overlay);
                    return self.peek_cpp(p, done);
                }
                _ => return Err(rejected("a script can `peek` in one language only".into())),
            }
            let probes = insert(&mut overlay, &done.peeks).map_err(rejected)?;
            let t = overlay.transaction();
            drop(overlay);
            let hint = match probes.evals.is_empty() {
                true => PEEK_HINT,
                false => EVAL_HINT,
            };
            check_syntax(&t, show, |_| false)
                .map_err(|e| rejected(format!("the value does not fit there: {e}\n{hint}")))?;
            return self.peek(p, done, &t, &probes);
        }
        let mut notes = std::mem::take(&mut done.notes);
        if !self.no_exec {
            match format(&mut overlay) {
                Ok(files) if files.is_empty() => {}
                Ok(files) => {
                    for f in &files {
                        done.outputs.iter_mut().for_each(|o| f.refresh(o));
                    }
                    let names: Vec<String> = files.iter().map(|f| show(&f.path)).collect();
                    notes.push(format!("format: {}", names.join(", ")));
                }
                Err(e) => notes.push(format!("format: none, {e}")),
            }
        }
        let t = overlay.transaction();
        drop(overlay);
        // The grammar of C++ has false errors for correct code, so the compiler decides.
        let has_compiler = !self.no_exec && !p.dry_run && p.check != Mode::Off;
        let skip = |p: &Path| has_compiler && cpp::is_cpp(p) && cpp::database(p).is_some();
        check_syntax(&t, show, skip).map_err(rejected)?;
        let mut head = lost(&t, text);
        if t.files.is_empty() && script.iter().any(|i| changes_code(i).is_some()) {
            head.push("no change: the files already have this text".into());
        }
        if p.dry_run {
            head.push("dry run: nothing written, no compiler check, no tests".into());
            head.extend(notes);
            head.extend(difference(&show, &t));
            head.extend(done.plan.iter().map(planned));
            return Ok(render(&show, &head, &done.outputs, p.budget).0);
        }
        head.extend(changes(&show, &t));
        head.extend(notes);
        let (rows, outcome) = self.verify(p).run(&t, done.plan.as_ref())?;
        head.extend(rows);
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let (text, shown) = render(&show, &head, &done.outputs, p.budget);
        if !t.files.is_empty() {
            self.memory.wrote(&t);
        }
        for s in &shown {
            match t.files.iter().find(|f| f.path == s.path) {
                None => self.memory.seen.show(s, &s.doc, call),
                Some(FileChange { new: Some(new), .. }) => {
                    self.memory.seen.show(s, &new.doc, call);
                }
                Some(_) => {}
            }
        }
        done.focused.into_iter().for_each(|f| self.memory.focus(f));
        for name in outcome.passed {
            self.memory.tested(name, true);
        }
        for name in outcome.failed.into_keys() {
            self.memory.tested(name, false);
        }
        if !t.files.is_empty() {
            self.memory.history.push(t, call);
        }
        Ok(text)
    }

    /// Runs tests with the probes. The files are the same after it.
    fn peek(
        &mut self,
        p: &RunParams,
        done: Done,
        t: &Transaction,
        probes: &Probes,
    ) -> Result<String, Failure> {
        // `sym("name") | test` in the script selects the tests.
        let mut tests = match done.plan {
            Some(plan) => plan.tests,
            None if probes.evals.is_empty() => done.near,
            None => Vec::new(),
        };
        let mut known = HashSet::new();
        tests.retain(|t| known.insert(t.clone()));
        let more = tests.len().saturating_sub(MAX_PEEK_TESTS);
        tests.truncate(MAX_PEEK_TESTS);
        tests.splice(..0, probes.evals.iter().cloned());
        let mut head = match p.dry_run {
            true => {
                let names: Vec<String> = tests.iter().map(name_of).collect();
                vec![format!("dry run: would run {}", names.join(", "))]
            }
            false => self.verify(p).peek(t, probes, &tests)?,
        };
        if more > 0 {
            head.push(format!(
                "{more} more tests reach this code. To select one: sym(\"its name\") | test"
            ));
        }
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let (text, shown) = render(&show, &head, &done.outputs, p.budget);
        let call = self.memory.call;
        shown
            .iter()
            .for_each(|s| self.memory.seen.show(s, &s.doc, call));
        done.focused.into_iter().for_each(|f| self.memory.focus(f));
        Ok(text)
    }

    /// As `peek`. The script names the tests, and changed nothing before.
    fn peek_cpp(&mut self, p: &RunParams, done: Done) -> Result<String, Failure> {
        let rejected = |e: &str| Failure::Rejected(e.into());
        if self.no_exec {
            return Err(rejected(PEEK_IS_OFF));
        }
        let mut tests = done.plan.map_or(Vec::new(), |plan| plan.names);
        tests.truncate(MAX_PEEK_TESTS);
        match (tests.is_empty(), done.peeks.iter().any(|k| k.is_eval)) {
            (true, false) => {
                return Err(rejected(
                    "for C++, name the test that runs this code: test(\"name\"). Or add a call: sym(\"f\") | eval(\"f(1)\")",
                ));
            }
            // The code of `eval` is in `main`, so a test of the same program would not run.
            (false, true) => {
                return Err(rejected(
                    "for C++, use `eval` or `test` in a script, not both",
                ));
            }
            _ => {}
        }
        let head = match p.dry_run {
            true => vec!["dry run: would build the project and run this".into()],
            false => {
                let limit = Duration::from_secs(p.timeout.unwrap_or(DEFAULT_TIMEOUT));
                let overlay = Overlay::new(&self.ws, &self.roots);
                let mut overlay = overlay.map_err(Failure::Rejected)?;
                let made = cpp_peek::insert(&mut overlay, &done.peeks, limit);
                let (probes, run) = made.map_err(Failure::Rejected)?;
                let t = overlay.transaction();
                drop(overlay);
                self.verify(p).peek_cpp(&t, &probes, &run, &tests)?
            }
        };
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let (text, shown) = render(&show, &head, &done.outputs, p.budget);
        let call = self.memory.call;
        shown
            .iter()
            .for_each(|s| self.memory.seen.show(s, &s.doc, call));
        done.focused.into_iter().for_each(|f| self.memory.focus(f));
        Ok(text)
    }

    fn verify(&mut self, p: &RunParams) -> Verify<'_> {
        Verify {
            ws: &self.ws,
            servers: &mut self.servers,
            no_exec: self.no_exec,
            mode: p.check,
            limit: Duration::from_secs(p.timeout.unwrap_or(DEFAULT_TIMEOUT)),
        }
    }
    pub fn undo(&mut self, n: usize) -> Result<String, Failure> {
        self.memory.call += 1;
        let back = self.memory.history.undo(&self.ws, n)?;
        self.servers
            .wrote(back.files.iter().map(|f| f.path.clone()));
        self.memory.wrote(&back);
        let show = |p: &Path| crate::overlay::show(&self.ws, p);
        let mut rows = vec!["undone".to_string()];
        rows.extend(changes(&show, &back));
        Ok(rows.join("\n"))
    }
}

fn planned(plan: &Plan) -> String {
    let names: Vec<String> = plan.tests.iter().map(name_of).collect();
    let names = [names, plan.names.clone()].concat();
    match (plan.is_all, names.is_empty()) {
        (true, _) => "test: would run all tests".into(),
        (_, true) => "test: no test reaches this code".into(),
        _ => format!("test: would run {}", names.join(", ")),
    }
}

/// The name and the place of a step that starts tests.
fn runs_code(item: &Item) -> Option<(&str, &Pos)> {
    let Item::Statement(s) = item else {
        return None;
    };
    let step = s.steps.last();
    let step = step.filter(|c| {
        matches!(
            c.what,
            Step::Output(Output::Test) | Step::Peek(_) | Step::Eval(_)
        )
    });
    match s.source.what {
        Source::Test(_) => Some(("test", &s.source.pos)),
        _ => step.map(|c| (&*c.name, &c.pos)),
    }
}

/// The name and the place of the step that changes code.
fn changes_code(item: &Item) -> Option<(&str, &Pos)> {
    match item {
        Item::Def(def) => Some(("def", &def.pos)),
        Item::Statement(s) => s.change().map(|c| (&*c.name, &c.pos)),
    }
}
