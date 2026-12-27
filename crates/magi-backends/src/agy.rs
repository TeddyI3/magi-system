//! Google Antigravity: `agy -p`, with the Google account. It has no separate
//! system prompt and does not read stdin: the prompt is the value of `-p`, last.
//!
//! agy does not contain itself: neither `--mode plan` nor `--sandbox` stops it
//! from writing files, inside and outside its folder (verified). So it always
//! runs in a cage (see [`super::cage`]) where the disk is read-only. Without
//! bubblewrap magi uses it only if the user says so (`[security] agy_without_cage`),
//! and then only to vote and answer. It never writes for a mission.

use super::process::{Job, PrivateDir, run};
use super::{Call, Reply, cage, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::Value;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Without this agy tries tools that it may not use here, and then says nothing.
const HOUSE_RULES: &str = "You are in a read-only environment: you can list, search and view files, but not run \
    commands or write files. Do not create plan files and do not ask for approval: answer directly in your reply.";

/// Linux takes at most 128 KiB in one argument: a longer prompt goes in a file.
const MAX_ARG: usize = 96 * 1024;

/// The whole prompt agy reads.
fn prompt(call: &Call) -> String {
    format!("{}\n{HOUSE_RULES}\n\n{}", call.system, call.user)
}

/// What goes after `-p` when the prompt is in `file`.
fn pointer(file: &Path) -> String {
    format!(
        "Your instructions are too long for the command line: they are in the file {}. Read the whole file first, \
         then do exactly what it says and answer as it asks. {HOUSE_RULES}",
        file.display()
    )
}

pub(super) fn argv(model: Option<&str>, call: &Call, prompt: String) -> Vec<String> {
    let effort = if call.effort == "minimal" { "low" } else { call.effort };
    let mut a = strings(["agy", "--output-format", "json", "--disable-slash-commands"]);
    a.extend(["--effort".into(), effort.into(), "--print-timeout".into(), format!("{}s", call.timeout.as_secs())]);
    if let Some(m) = model {
        a.extend(["--model".into(), m.into()]);
    }
    if let Some(schema) = call.schema {
        a.extend(["--json-schema".into(), schema.to_string()]);
    }
    a.extend(["-p".into(), prompt]);
    a
}

/// agy keeps its login, logs and conversations in `~/.gemini`: that stays
/// writable, except the files that decide what it is allowed to do.
pub(super) fn caged(argv: Vec<String>, home: Option<&Path>, tmp: &Path) -> Vec<String> {
    let own = home.map(|h| h.join(".gemini")).filter(|p| p.is_dir());
    let frozen: Vec<PathBuf> = own
        .iter()
        .flat_map(|d| {
            ["settings.json", "trustedFolders.json", "GEMINI.md", "config", "antigravity-cli/settings.json"]
                .map(|f| d.join(f))
        })
        .collect();
    let writable: Vec<PathBuf> = own.into_iter().chain([tmp.to_path_buf()]).collect();
    cage::wrap(argv, home, &writable, &frozen)
}

pub(super) fn parse(stdout: &str) -> Result<Reply, String> {
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| "non-JSON reply".to_string())?;
    if let Some(status) = v["status"].as_str().filter(|s| *s != "SUCCESS") {
        return Err(format!("status {status}"));
    }
    let text = structured_or(&v, "response");
    let denied: Vec<&str> =
        v["denied_actions"].as_array().into_iter().flatten().filter_map(|d| d["display_name"].as_str()).collect();
    if text.is_empty() && !denied.is_empty() {
        return Err(format!("no answer: it tried to use {}, which is not allowed here", denied.join(", ")));
    }
    Ok(Reply {
        text,
        input_tokens: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
        cached_tokens: v["usage"]["cache_read_tokens"].as_u64().unwrap_or(0),
        output_tokens: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
        denied: denied.len() as u32,
    })
}

pub(super) fn complete(model: Option<&str>, in_cage: bool, call: &Call, cwd: &Path, dir: &PrivateDir) -> Result<Reply> {
    let tmp = dir.file("tmp");
    std::fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut text = prompt(call);
    if text.len() > MAX_ARG {
        let file = tmp.join("instructions.md");
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&file)
            .and_then(|mut f| std::io::Write::write_all(&mut f, text.as_bytes()))?;
        text = pointer(&file);
    }
    let argv = argv(model, call, text);
    let argv = if in_cage { caged(argv, home.as_deref(), &tmp) } else { argv };
    // A little margin beyond the --print-timeout that agy applies by itself.
    let job = Job::new(&argv, cwd, call.timeout + Duration::from_secs(10)).cancel(call.cancel);
    let o = run(&job.env("TMPDIR", tmp.display().to_string()))?;
    match parse(&o.stdout) {
        Ok(reply) => Ok(reply),
        Err(e) if e == "non-JSON reply" => Err(fail("agy", &o)),
        Err(e) => bail!("agy: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;

    #[test]
    fn prompt_is_the_last_value_of_p() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(60),
            tools: crate::Tools::Read,
            web: false,
            cancel: None,
        };
        let a = argv(None, &call, prompt(&call));
        assert_eq!(a[a.len() - 2], "-p");
        let prompt = a.last().unwrap();
        assert!(prompt.starts_with("S\n") && prompt.ends_with("\n\nU") && prompt.contains("read-only"));
        let caged = caged(a, None, Path::new("/x/tmp"));
        assert_eq!(caged[0], "bwrap", "the cage comes first");
        assert!(caged.windows(3).any(|w| w == ["--ro-bind", "/", "/"]));
        let long = pointer(Path::new("/x/tmp/instructions.md"));
        assert!(long.contains("/x/tmp/instructions.md") && long.len() < 1024);
    }

    #[test]
    fn parses_status() {
        assert_eq!(parse(r#"{"status":"SUCCESS","response":"ok"}"#).unwrap().text, "ok");
        assert!(parse(r#"{"status":"QUOTA_EXCEEDED"}"#).is_err());
        let denied =
            r#"{"status":"SUCCESS","response":"","denied_actions":[{"action":"command","display_name":"Bash"}]}"#;
        assert!(parse(denied).unwrap_err().contains("Bash"), "the reason, not just an empty reply");
    }
}
