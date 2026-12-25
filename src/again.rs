//! `again`: the last script that wrote nothing, with corrections.

use crate::syntax::{Form, RawCall, Value, read};

/// The script to run, if this one is about the kept one. `None` for all other scripts.
pub fn corrected(script: &str, kept: Option<&str>) -> Result<Option<String>, String> {
    let forms = match read(script) {
        Ok(forms) => forms,
        Err(e) if script.trim_start().starts_with("again") => return Err(e),
        Err(_) => return Ok(None),
    };
    let first = |f: &Form| match f {
        Form::Pipe(p) => p.calls.first().filter(|c| c.name == "again").cloned(),
        Form::Def(_) => None,
    };
    let calls: Vec<RawCall> = forms.iter().filter_map(first).collect();
    let Some(call) = calls.first() else {
        return Ok(None);
    };
    let has_steps = |f: &Form| matches!(f, Form::Pipe(p) if p.calls.len() > 1);
    if calls.len() < forms.len() || forms.iter().any(has_steps) {
        let what = "`again` is alone in its script, or with more `again`. It has no steps";
        return Err(call.pos.error(what));
    }
    let kept = kept.ok_or_else(|| {
        call.pos
            .error("there is no script to run again: the last one was written, or there was none")
    })?;
    let mut text = kept.to_string();
    for call in &calls {
        text = change(text, &call.values).map_err(|e| call.pos.error(e))?;
    }
    Ok(Some(text))
}

fn change(text: String, values: &[Value]) -> Result<String, String> {
    let (old, new) = match values {
        [] => return Ok(text),
        [Value::Text(old), Value::Text(new)] if !old.is_empty() => (old, new),
        _ => return Err("wrong values: use `again` with () or (old, new)".into()),
    };
    let line = |at: usize| (text[..at].matches('\n').count() + 1).to_string();
    let lines: Vec<String> = text.match_indices(old).map(|(at, _)| line(at)).collect();
    match lines.len() {
        1 => Ok(text.replacen(old, new, 1)),
        0 => Err(format!("`{old}` is not in the kept script")),
        n => Err(format!(
            "`{old}` is {n} times in the kept script, in the lines {}: use a longer text",
            lines.join(", ")
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corrections() {
        let kept = "sym(\"a\") | delete\nsym(\"b\") | delete";
        for (script, want) in [
            ("sym(\"x\")", Ok(None)),
            ("sym(\"again", Ok(None)),
            ("again", Ok(Some(kept.to_string()))),
            (
                "again(\"\\\"a\\\"\", \"\\\"c\\\"\")",
                Ok(Some(kept.replace("\"a\"", "\"c\""))),
            ),
            (
                "// Two parts\nagain(\"\\\"a\\\"\", \"\\\"c\\\"\")\nagain(\"c\", \"d\")",
                Ok(Some(kept.replace("\"a\"", "\"d\""))),
            ),
            (
                "again(\"delete\", \"show\")",
                Err("2 times in the kept script, in the lines 1, 2"),
            ),
            (
                "again(\"zzz\", \"\")",
                Err("statement 1, line 1:1: `zzz` is not in"),
            ),
            ("again(\"a\")", Err("wrong values")),
            ("again | delete", Err("has no steps")),
            ("again\nsym(\"a\")", Err("alone in its script")),
            ("again(\"a", Err("no end")),
        ] {
            match (corrected(script, Some(kept)), want) {
                (Ok(found), Ok(want)) => assert_eq!(found, want, "{script}"),
                (Err(e), Err(part)) => assert!(e.contains(part), "{script}: {e}"),
                (found, _) => panic!("{script}: {found:?}"),
            }
        }
        assert!(
            corrected("again", None)
                .unwrap_err()
                .contains("no script to run again")
        );
    }
}
