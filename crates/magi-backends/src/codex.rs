//! OpenAI Codex: `codex exec`, con l'account ChatGPT. Nessuna sessione
//! salvata; il prompt arriva su stdin, l'ultimo messaggio viene scritto in un
//! file della cartella privata della chiamata.
//!
//! - Di norma (e per il revisore) la sandbox è in sola lettura.
//! - Lo scrittore di una missione usa `workspace-write`: scrive solo nella
//!   cartella di lavoro e in una temporanea privata (il /tmp condiviso, che la
//!   sandbox lascerebbe scrivibile, è escluso), senza rete. Verificato. Resta un
//!   limite di codex: i comandi nella sandbox possono *leggere* file fuori.

use super::process::{Job, PrivateDir, run};
use super::{Call, Reply, Tools, fail, strings};
use anyhow::Result;
use std::os::unix::fs::DirBuilderExt;
use std::path::Path;

pub(super) fn effort(e: &str) -> &'static str {
    match e {
        "low" | "minimal" => "low",
        "high" | "xhigh" | "max" => "high",
        _ => "medium",
    }
}

pub(super) fn argv(
    model: Option<&str>,
    call: &Call,
    out_file: &Path,
    schema_file: Option<&Path>,
    tmp: &Path,
) -> Vec<String> {
    let sandbox = if call.tools == Tools::Edit { "workspace-write" } else { "read-only" };
    let mut a =
        strings(["codex", "exec", "--skip-git-repo-check", "--sandbox", sandbox, "--ephemeral", "--color", "never"]);
    if call.tools == Tools::Edit {
        a.extend(strings([
            "-c",
            "sandbox_workspace_write.exclude_slash_tmp=true",
            "-c",
            "sandbox_workspace_write.exclude_tmpdir_env_var=true",
            "--add-dir",
        ]));
        a.push(tmp.display().to_string());
    }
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
    // La temporanea privata dello scrittore: dentro la cartella della chiamata, sparisce con lei.
    let tmp = dir.file("tmp");
    let argv = argv(model, call, &out_file, schema_file.as_deref(), &tmp);
    let mut job = Job::new(&argv, cwd, call.timeout).stdin(&prompt).cancel(call.cancel);
    if call.tools == Tools::Edit {
        std::fs::DirBuilder::new().mode(0o700).create(&tmp)?;
        job = job.env("TMPDIR", tmp.display().to_string());
    }
    let o = run(&job)?;
    let text = std::fs::read_to_string(&out_file).unwrap_or_default();
    if !o.ok || text.trim().is_empty() {
        return Err(fail("codex", &o));
    }
    Ok(Reply { text: text.trim().to_string(), input_tokens: tokens(&o.stdout), ..Default::default() })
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
            tools: Tools::None,
            cancel: None,
        };
        let a = argv(None, &call, Path::new("/x/out"), None, Path::new("/x/tmp"));
        assert!(a.windows(2).any(|w| w[0] == "--sandbox" && w[1] == "read-only"));
        assert!(a.contains(&"model_reasoning_effort=\"high\"".to_string()));
        assert_eq!(a.last().map(String::as_str), Some("-"));
        assert!(!a.iter().any(|x| x == "U"));
        assert!(!a.iter().any(|x| x == "--add-dir"));
    }

    #[test]
    fn the_writer_stays_in_its_folders() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "medium",
            schema: None,
            workdir: Workdir::Project(Path::new("/copia")),
            timeout: Duration::from_secs(1),
            tools: Tools::Edit,
            cancel: None,
        };
        let a = argv(None, &call, Path::new("/x/out"), None, Path::new("/x/tmp"));
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--sandbox", "workspace-write"));
        assert!(pair("-c", "sandbox_workspace_write.exclude_slash_tmp=true"), "niente /tmp condiviso");
        assert!(pair("-c", "sandbox_workspace_write.exclude_tmpdir_env_var=true"));
        assert!(pair("--add-dir", "/x/tmp"));
        assert!(!a.iter().any(|x| x.contains("dangerously") || x == "danger-full-access"));
    }

    #[test]
    fn token_count() {
        assert_eq!(tokens("...\ntokens used\n19,086\n"), 19086);
        assert_eq!(tokens("niente"), 0);
    }
}
