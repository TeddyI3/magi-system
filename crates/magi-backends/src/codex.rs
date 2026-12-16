//! OpenAI Codex: `codex exec`, con l'account ChatGPT. Sandbox in sola lettura,
//! nessuna sessione salvata; il prompt arriva su stdin, l'ultimo messaggio
//! viene scritto in un file della cartella privata della chiamata.

use super::process::{PrivateDir, run};
use super::{Call, Reply, fail, strings};
use anyhow::Result;
use std::path::Path;

pub(super) fn effort(e: &str) -> &'static str {
    match e {
        "low" | "minimal" => "low",
        "high" | "xhigh" | "max" => "high",
        _ => "medium",
    }
}

pub(super) fn argv(model: Option<&str>, call: &Call, out_file: &Path, schema_file: Option<&Path>) -> Vec<String> {
    let mut a = strings([
        "codex",
        "exec",
        "--skip-git-repo-check",
        "--sandbox",
        "read-only",
        "--ephemeral",
        "--color",
        "never",
    ]);
    a.extend([
        "-c".into(),
        format!("model_reasoning_effort=\"{}\"", effort(call.effort)),
        "-o".into(),
        out_file.display().to_string(),
    ]);
    if let Some(m) = model {
        a.extend(["-m".into(), m.into()]);
    }
    if let Some(f) = schema_file {
        a.extend(["--output-schema".into(), f.display().to_string()]);
    }
    a.push("-".into());
    a
}

/// Codex stampa «tokens used» seguito dal totale (es. 19,086).
pub(super) fn tokens(stdout: &str) -> u64 {
    stdout
        .lines()
        .skip_while(|l| l.trim() != "tokens used")
        .nth(1)
        .and_then(|l| l.trim().replace([',', '.'], "").parse::<u64>().ok())
        .unwrap_or(0)
}

pub(super) fn complete(model: Option<&str>, call: &Call, cwd: &Path, dir: &PrivateDir) -> Result<Reply> {
    let out_file = dir.file("ultimo-messaggio.txt");
    let schema_file = match call.schema {
        Some(schema) => {
            let f = dir.file("schema.json");
            std::fs::write(&f, schema.to_string())?;
            Some(f)
        }
        None => None,
    };
    let prompt = format!("{}\n\n{}", call.system, call.user);
    let o = run(&argv(model, call, &out_file, schema_file.as_deref()), Some(&prompt), cwd, call.timeout)?;
    let text = std::fs::read_to_string(&out_file).unwrap_or_default();
    if !o.ok || text.trim().is_empty() {
        return Err(fail("codex", &o));
    }
    Ok(Reply { text: text.trim().to_string(), input_tokens: tokens(&o.stdout), output_tokens: 0, cost_usd: 0.0 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;
    use std::time::Duration;

    #[test]
    fn read_only_and_prompt_on_stdin() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "xhigh",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(1),
        };
        let a = argv(None, &call, Path::new("/x/out"), None);
        assert!(a.windows(2).any(|w| w[0] == "--sandbox" && w[1] == "read-only"));
        assert!(a.contains(&"model_reasoning_effort=\"high\"".to_string()));
        assert_eq!(a.last().map(String::as_str), Some("-"));
        assert!(!a.iter().any(|x| x == "U"));
    }

    #[test]
    fn token_count() {
        assert_eq!(tokens("...\ntokens used\n19,086\n"), 19086);
        assert_eq!(tokens("niente"), 0);
    }
}
