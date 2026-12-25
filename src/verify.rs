//! From a transaction to files that passed the compiler and the tests, or to the old files.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anchor_mcp::store::Workspace;

use crate::check::{self, CompileError, Verdict, compare, workspace_of};
use crate::commit::{Failure, Transaction, commit};
use crate::cpp::{self, Units};
use crate::cpp_peek::Run;
use crate::links::Test;
use crate::peek::{Probes, clean, rows};
use crate::servers::Servers;
use crate::session::Mode;
use crate::testing::{Group, Outcome, Plan, alone, by_workspace, is_same, name_of, test};

const MAX_ERRORS: usize = 10;
const MAX_FAILED: usize = 5;
pub const PEEK_IS_OFF: &str = "`peek` and `eval` are off, because hcode runs with --no-exec";
const OTHER_MODES: &str =
    "To keep a change that does not pass, use the check mode `report` or `off`";

pub struct Verify<'a> {
    pub ws: &'a Workspace,
    pub servers: &'a mut Servers,
    pub no_exec: bool,
    pub mode: Mode,
    /// For each run of a program.
    pub limit: Duration,
}

impl Verify<'_> {
    /// Writes the transaction, checks it, and runs the tests.
    pub fn run(
        &mut self,
        t: &Transaction,
        plan: Option<&Plan>,
    ) -> Result<(Vec<String>, Outcome), Failure> {
        if plan.is_some() && self.no_exec {
            let what = "`test` is off, because hcode runs with --no-exec";
            return Err(Failure::Rejected(what.into()));
        }
        let mut rows = match t.files.is_empty() {
            true => Vec::new(),
            false => self.checked(t)?,
        };
        let mut outcome = Outcome::default();
        if let Some(plan) = plan {
            let (more, result) = self.tested(t, plan)?;
            rows.extend(more);
            outcome = result;
        }
        Ok((rows, outcome))
    }

    /// Runs each test alone with the probes in the code, and takes them out again.
    pub fn peek(
        &mut self,
        t: &Transaction,
        probes: &Probes,
        tests: &[Test],
    ) -> Result<Vec<String>, Failure> {
        if self.no_exec {
            return Err(Failure::Rejected(PEEK_IS_OFF.into()));
        }
        if tests.is_empty() {
            let what = "`peek` needs a test that reaches this code, and there is none. To run it without a test, add a call: sym(\"f\") | eval(\"f(1)\")";
            return Err(Failure::Rejected(what.into()));
        }
        self.write(t)?;
        let rows: Result<Vec<_>, String> = tests.iter().map(|t| self.peek_one(t, probes)).collect();
        self.take_back(t)?;
        rows.map(|r| r.concat()).map_err(Failure::Rejected)
    }

    fn peek_one(&self, test: &Test, probes: &Probes) -> Result<Vec<String>, String> {
        let is_eval = probes.evals.contains(test);
        let root = workspace_of(&test.path).ok_or("the code is not in a Cargo project")?;
        let (outcome, text) = alone(&root, test, self.limit).map_err(|e| {
            // The messages of the check have the place and the code.
            match check::check(&root, self.limit) {
                Ok(mut errors) if !errors.is_empty() => {
                    errors.iter_mut().for_each(|e| e.source = clean(&e.source));
                    let title = match () {
                        _ if is_eval => {
                            "the code does not compile with `eval`. It sees the names of the module, and a value needs `Debug`"
                        }
                        _ if errors.iter().any(|e| e.message.contains("Debug")) => {
                            "the code does not compile with `peek`: a value needs `Debug`. Look at a part of it"
                        }
                        _ if errors.iter().any(|e| e.code == "E0425") => {
                            "the code does not compile with `peek`: a value does not exist there. For a value in a closure, select the full call that uses it: find(\"f(x)\") | peek(\"x\")"
                        }
                        _ => {
                            "the code does not compile with `peek`. Without a value, it moves the result: peek(\"value\") only looks at it"
                        }
                    };
                    self.list(title.into(), &errors).join("\n")
                }
                _ => e,
            }
        })?;
        let state = match (outcome.failed.values().next(), outcome.passed.is_empty()) {
            (Some(text), _) => format!("FAILED\n    {}", text.replace('\n', "\n    ")),
            (None, true) if is_eval => {
                "did not run. The file is possibly not a module of the crate".into()
            }
            (None, true) => "did not run".into(),
            (None, false) => "passed".into(),
        };
        let name = match is_eval {
            true => "eval".into(),
            false => name_of(test),
        };
        let mut out = vec![format!("{name}: {state}")];
        let rows = rows(&probes.names, &text);
        if rows.is_empty() && !is_eval {
            out.push("  this code did not run".into());
        }
        out.extend(rows.iter().map(|r| format!("  {r}")));
        Ok(out)
    }

    /// Builds with the probes, runs the code of `eval` and these tests, and takes the probes out.
    pub fn peek_cpp(
        &mut self,
        t: &Transaction,
        probes: &Probes,
        run: &Run,
        tests: &[String],
    ) -> Result<Vec<String>, Failure> {
        self.write(t)?;
        let target = run.program.as_ref().map(|p| &*p.name);
        let rows = cpp::with_build(&run.build, target, self.limit, |made| {
            made.map_err(|e| self.cpp_errors(t, target.is_some()).unwrap_or(e))?;
            self.peek_cpp_rows(probes, run, tests)
        });
        self.take_back(t)?;
        rows.map_err(Failure::Rejected)
    }

    fn peek_cpp_rows(
        &self,
        probes: &Probes,
        run: &Run,
        tests: &[String],
    ) -> Result<Vec<String>, String> {
        let build = &run.build;
        let program = run.program.as_ref();
        let mut out = Vec::new();
        let values =
            || tempfile::NamedTempFile::new().map_err(|e| format!("no file for `peek`: {e}"));
        let mut add = |name: &str, state: &str, file: &Path, note: &str| {
            let text = std::fs::read(file).unwrap_or_default();
            let rows = rows(&probes.names, &String::from_utf8_lossy(&text));
            out.push(format!("{name}: {state}"));
            if rows.is_empty() {
                out.push(format!("  {note}"));
            }
            out.extend(rows.iter().map(|r| format!("  {r}")));
        };
        let failed = |text: &str| format!("FAILED\n    {}", text.replace('\n', "\n    "));
        if let Some(program) = program {
            let file = values()?;
            let state = match cpp::start(&program.path, build, file.path(), self.limit)? {
                Ok(()) => "passed".into(),
                Err(e) => failed(&e),
            };
            add(
                "eval",
                &state,
                file.path(),
                "no value before the program stopped",
            );
            return Ok(out);
        }
        for test in tests {
            let file = values()?;
            let result = cpp::ctest(
                build,
                std::slice::from_ref(test),
                Some(file.path()),
                self.limit,
            )?;
            let state = match (result.failed.values().next(), result.passed.is_empty()) {
                (Some(text), _) => failed(text),
                (None, true) => "did not run. `ctest` has no test with this name".into(),
                (None, false) => "passed".into(),
            };
            add(test, &state, file.path(), "this code did not run");
        }
        Ok(out)
    }

    /// The errors of the compiler, with the code as the agent knows it.
    fn cpp_errors(&self, t: &Transaction, is_eval: bool) -> Option<String> {
        let units = cpp::units(t, |p| crate::overlay::show(self.ws, p)).ok()?;
        let (mut errors, _) = cpp::check(&units, self.limit).ok()?;
        for e in &mut errors {
            let file = t.files.iter().find(|f| f.path == e.path);
            let old = file.and_then(|f| f.old.as_ref());
            if let Some(old) = old.filter(|o| e.line <= o.doc.lines.len()) {
                e.source = old.doc.line(e.line - 1).to_string();
            }
        }
        let title = match is_eval {
            true => {
                "the code does not compile with `eval`. It sees the names of the file, but no private members of a class"
            }
            false => {
                "the code does not compile with `peek`. Without a value, it copies or moves the result: peek(\"value\") only looks at it"
            }
        };
        (!errors.is_empty()).then(|| self.list(title.into(), &errors).join("\n"))
    }
    fn tested(&mut self, t: &Transaction, plan: &Plan) -> Result<(Vec<String>, Outcome), Failure> {
        let cut = match plan.is_cut {
            true => ". There can be more: the search for tests stopped at its limit",
            false => "",
        };
        if !plan.is_all && plan.tests.is_empty() && plan.names.is_empty() {
            let what = format!("test: NOTHING RAN, because no test reaches this code{cut}");
            return Ok((vec![what], Outcome::default()));
        }
        let mut roots = check::workspaces(t);
        let mut builds = cpp::builds(t);
        if roots.is_empty() && builds.is_empty() {
            let here = self.ws.cwd.join("any");
            roots.extend(workspace_of(&here));
            builds.extend(cpp::build_of(&here));
        }
        let mut groups = by_workspace(plan, &roots, &builds);
        if groups.is_empty() {
            let what = "test: NOTHING RAN, because there is no Cargo project and no CMake build with compile_commands.json";
            return Ok((vec![what.into()], Outcome::default()));
        }
        let is_strict = self.mode == Mode::Strict && !t.files.is_empty();
        // One broken test is sufficient to take the script back, so the other programs can wait.
        let mut is_quick = is_strict && (groups.len() > 1 || groups.values().any(Group::has_more));
        let mut rows = Vec::new();
        let result = loop {
            let mut result = Outcome::default();
            for (root, group) in &mut groups {
                group.is_quick = is_quick;
                match test(root, group, self.limit) {
                    Ok(o) => result.add(o),
                    Err(e) if is_strict => {
                        self.take_back(t)?;
                        return Err(Failure::Rejected(format!("{e}\n{OTHER_MODES}")));
                    }
                    Err(e) => return Ok((vec![format!("test: not complete: {e}")], result)),
                }
                if is_quick && !result.failed.is_empty() {
                    break;
                }
            }
            if result.failed.is_empty() || !is_strict {
                break result;
            }
            self.take_back(t)?;
            let old = self.old_failures(&groups, &result)?;
            let failed = result.failed.iter();
            let new: Vec<_> = failed.filter(|(n, _)| !old.contains(*n)).collect();
            if !new.is_empty() {
                let title = format!("the script breaks {} tests", new.len());
                let mut rows = failures(title, new.into_iter());
                if is_quick {
                    rows.push("There can be more: the next test programs did not run".into());
                }
                let text = rows.join("\n");
                return Err(Failure::Rejected(format!("{text}\n{OTHER_MODES}")));
            }
            self.write(t)?;
            if !std::mem::take(&mut is_quick) {
                let names: Vec<_> = result.failed.keys().cloned().collect();
                let (n, names) = (names.len(), names.join(", "));
                rows.push(format!(
                    "test: {n} tests failed before this script too: {names}"
                ));
                break result;
            }
        };
        if !result.failed.is_empty() && !is_strict {
            let title = format!("test: {} FAILED", result.failed.len());
            rows.extend(failures(title, result.failed.iter()));
        }
        let what = match (plan.is_all, plan.names.is_empty()) {
            (true, _) => "of all tests",
            (_, true) => "of the tests that reach this code",
            _ => "of the tests in the script",
        };
        let ignored = match result.ignored {
            0 => String::new(),
            n => format!(", {n} ignored"),
        };
        let passed = result.passed.len();
        rows.push(format!("test: {passed} passed {what}{ignored}{cut}"));
        let ran = |name: &String| {
            let mut all = result.passed.iter().chain(result.failed.keys());
            all.any(|n| is_same(n, name))
        };
        let names = plan.tests.iter().map(name_of).chain(plan.names.clone());
        let missing: Vec<String> = names.filter(|n| !ran(n)).collect();
        if !missing.is_empty() {
            rows.push(format!("test: did not run: {}", missing.join(", ")));
        }
        Ok((rows, result))
    }

    /// The tests of this result that fail with the old files too.
    fn old_failures(
        &mut self,
        groups: &BTreeMap<PathBuf, Group>,
        result: &Outcome,
    ) -> Result<BTreeSet<String>, Failure> {
        let mut old = BTreeSet::new();
        for (root, group) in groups {
            let group = Group {
                names: result.failed.keys().cloned().collect(),
                is_quick: false,
                ..group.clone()
            };
            let before = test(root, &group, self.limit)
                .map_err(|e| Failure::Rejected(format!("the tests of the old code: {e}")))?;
            old.extend(before.failed.into_keys());
        }
        Ok(old)
    }

    fn write(&mut self, t: &Transaction) -> Result<(), Failure> {
        // Also after an error: a file can have the new text for a short time.
        self.servers.wrote(t.files.iter().map(|f| f.path.clone()));
        commit(self.ws, t)
    }

    /// Writes the transaction and checks it. In the mode `strict`, a bad one does not stay.
    fn checked(&mut self, t: &Transaction) -> Result<Vec<String>, Failure> {
        self.write(t)?;
        if self.no_exec {
            return Ok(vec![
                "check: none, because hcode runs with --no-exec".into(),
            ]);
        }
        if self.mode == Mode::Off {
            return Ok(vec!["check: off".into()]);
        }
        let all = check::workspaces(t);
        let units = match cpp::units(t, |p| crate::overlay::show(self.ws, p)) {
            Ok(units) => units,
            Err(e) => {
                self.take_back(t)?;
                return Err(Failure::Rejected(format!("{e}\n{OTHER_MODES}")));
            }
        };
        let mut rows = match all.is_empty() && units.is_empty() {
            true if units.notes.is_empty() => {
                vec!["check: none, no Rust code of a Cargo project changed".into()]
            }
            true => Vec::new(),
            false => self.compiled(t, &all, &units)?,
        };
        rows.extend(units.notes);
        Ok(rows)
    }

    fn compiled(
        &mut self,
        t: &Transaction,
        all: &BTreeSet<PathBuf>,
        units: &Units,
    ) -> Result<Vec<String>, Failure> {
        match (check_all(all, units, self.limit), self.mode) {
            (Ok((errors, _)), _) if errors.is_empty() => {
                let cpp = format!("{} C++ files compile", units.len());
                let what = match (all.is_empty(), units.is_empty()) {
                    (true, _) => cpp,
                    (_, true) => "the code and its tests compile".into(),
                    _ => format!("the code and its tests compile, and {cpp}"),
                };
                Ok(vec![format!("check: passed, {what}")])
            }
            (Ok((errors, _)), Mode::Report) => {
                let title = format!("check: {} compiler errors", errors.len());
                Ok(self.list(title, &errors))
            }
            (Err(e), Mode::Report) => Ok(vec![format!("check: not complete: {e}")]),
            (Err(e), _) => {
                self.take_back(t)?;
                Err(Failure::Rejected(format!("{e}\n{OTHER_MODES}")))
            }
            (Ok((errors, failed)), _) => self.compared(t, errors, all, &failed),
        }
    }

    fn compared(
        &mut self,
        t: &Transaction,
        errors: Vec<CompileError>,
        all: &BTreeSet<PathBuf>,
        units: &Units,
    ) -> Result<Vec<String>, Failure> {
        self.take_back(t)?;
        let (before, _) = check_all(all, units, self.limit)
            .map_err(|e| Failure::Rejected(format!("the check of the old code: {e}")))?;
        match compare(&before, errors) {
            Verdict::Reject(new) => {
                let title = format!(
                    "the script adds {} compiler errors. The line numbers are from its result",
                    new.len()
                );
                Err(Failure::Rejected(self.list(title, &new).join("\n")))
            }
            Verdict::Keep(old, visible) => {
                self.write(t)?;
                let title = format!("check: no new errors, {old} old errors stay");
                if visible.is_empty() {
                    return Ok(vec![title]);
                }
                let n = visible.len();
                let title = format!("{title}. {n} other errors are visible now");
                Ok(self.list(title, &visible))
            }
        }
    }

    fn take_back(&mut self, t: &Transaction) -> Result<(), Failure> {
        self.write(&t.reversed()).map_err(|e| {
            let (Failure::Rejected(e) | Failure::Failed(e)) = e;
            let files = t
                .files
                .iter()
                .map(|f| crate::overlay::show(self.ws, &f.path));
            let files: Vec<String> = files.collect();
            Failure::Failed(format!(
                "the old files cannot come back: {e}\nLook at these files: {}",
                files.join(", ")
            ))
        })
    }

    fn list(&self, title: String, errors: &[CompileError]) -> Vec<String> {
        let mut rows = vec![title];
        for e in errors.iter().take(MAX_ERRORS) {
            let place = match e.line {
                0 => String::new(),
                _ => format!(
                    "{}:{}:{} ",
                    crate::overlay::show(self.ws, &e.path),
                    e.line,
                    e.column
                ),
            };
            let code = match e.code.is_empty() {
                true => String::new(),
                false => format!("{} ", e.code),
            };
            rows.push(format!("{place}{code}{}", e.message));
            if !e.source.is_empty() {
                rows.push(format!("  {}|{}", e.line, e.source));
            }
        }
        if errors.len() > MAX_ERRORS {
            rows.push(format!("and {} more errors", errors.len() - MAX_ERRORS));
        }
        rows
    }
}

fn failures<'f>(
    title: String,
    all: impl ExactSizeIterator<Item = (&'f String, &'f String)>,
) -> Vec<String> {
    let more = all.len().saturating_sub(MAX_FAILED);
    let mut rows = vec![title];
    for (name, text) in all.take(MAX_FAILED) {
        rows.push(format!("FAILED {name}"));
        rows.extend(text.lines().map(|l| format!("  {l}")));
    }
    if more > 0 {
        rows.push(format!("and {more} more failed tests"));
    }
    rows
}

/// The errors, and the C++ files that have them.
fn check_all(
    roots: &BTreeSet<PathBuf>,
    units: &Units,
    limit: Duration,
) -> Result<(Vec<CompileError>, Units), String> {
    let (mut all, failed) = cpp::check(units, limit)?;
    for root in roots {
        all.extend(check::check(root, limit)?);
    }
    Ok((all, failed))
}
