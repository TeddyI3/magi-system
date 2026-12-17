//! Ollama: `ollama run <modello>`, tutto in locale. Il prompt (sistema + utente)
//! arriva su stdin; con uno schema chiede JSON con `--format json`.

use super::process::{Job, run};
use super::{Call, Reply, fail, merged, plain_reply, strings};
use anyhow::Result;
use std::path::Path;

pub(super) fn argv(model: &str, json: bool) -> Vec<String> {
    let mut a = strings(["ollama", "run"]);
    a.push(model.into());
    if json {
        a.extend(["--format".into(), "json".into()]);
    }
    a
}

pub(super) fn complete(model: &str, call: &Call, cwd: &Path) -> Result<Reply> {
    let (argv, prompt) = (argv(model, call.schema.is_some()), merged(call));
    let o = run(&Job::new(&argv, cwd, call.timeout).stdin(&prompt).cancel(call.cancel))?;
    if !o.ok {
        return Err(fail("ollama", &o));
    }
    Ok(plain_reply(&o.stdout))
}

#[cfg(test)]
mod tests {
    #[test]
    fn json_only_with_a_schema() {
        assert_eq!(super::argv("qwen3:14b", false), ["ollama", "run", "qwen3:14b"]);
        assert_eq!(super::argv("qwen3:14b", true).last().map(String::as_str), Some("json"));
    }
}
