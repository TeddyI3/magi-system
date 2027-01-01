//! Ollama: `ollama run <model>`, all local. The prompt (system + user) arrives on
//! stdin. With a schema the reply is bound to it token by token (`--format` takes a
//! whole JSON schema, not only `json`); the reasoning is never part of the reply.
//! `effort` says how long it reasons, and `off` switches the reasoning off.

use super::process::{Job, run};
use super::{Call, Reply, fail, merged, plain_reply, strings};
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

/// What Ollama answers when a model has no reasoning to tune.
const NO_THINKING: &str = "does not support thinking";

fn think(effort: &str) -> &'static str {
    match effort {
        "off" | "none" | "minimal" => "--think=false",
        "low" => "--think=low",
        "high" | "xhigh" | "max" => "--think=high",
        _ => "--think=medium",
    }
}

pub(super) fn argv(model: &str, effort: Option<&str>, schema: Option<&Value>) -> Vec<String> {
    let mut a = strings(["ollama", "run", "--nowordwrap", "--hidethinking"]);
    a.extend(effort.map(|e| think(e).to_string()));
    if let Some(schema) = schema {
        a.extend(["--format".into(), schema.to_string()]);
    }
    a.push(model.into());
    a
}

/// Ollama draws its spinner (braille signs) on stderr, before the error.
fn without_spinner(s: &str) -> String {
    s.chars().filter(|c| !('\u{2800}'..='\u{28ff}').contains(c)).collect()
}

pub(super) fn complete(model: &str, call: &Call, cwd: &Path) -> Result<Reply> {
    let prompt = merged(call);
    let ask = |effort| {
        let argv = argv(model, effort, call.schema);
        run(&Job::new(&argv, cwd, call.timeout).stdin(&prompt).cancel(call.cancel))
    };
    let mut o = ask(Some(call.effort))?;
    if !o.ok && o.stderr.contains(NO_THINKING) {
        o = ask(None)?;
    }
    if !o.ok {
        o.stderr = without_spinner(&o.stderr);
        return Err(fail("ollama", &o));
    }
    Ok(plain_reply(&o.stdout))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn the_spinner_is_not_part_of_the_error() {
        assert_eq!(super::without_spinner("⠙ ⠹ ⠸ Error: no such model").trim(), "Error: no such model");
    }

    #[test]
    fn the_schema_binds_the_reply_and_the_effort_the_reasoning() {
        let plain = super::argv("gemma4:12b", None, None);
        assert_eq!(plain, ["ollama", "run", "--nowordwrap", "--hidethinking", "gemma4:12b"]);
        let bound = super::argv("gemma4:12b", Some("off"), Some(&json!({"type": "object"})));
        assert_eq!(bound[4..], ["--think=false", "--format", "{\"type\":\"object\"}", "gemma4:12b"]);
        assert_eq!((super::think("low"), super::think("max")), ("--think=low", "--think=high"));
    }
}
