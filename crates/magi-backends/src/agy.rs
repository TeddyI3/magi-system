//! Google Antigravity: `agy -p`, with the Google account. It has no separate
//! system prompt and does not read stdin: the prompt is the value of `-p`, last.
//!
//! agy does not contain itself: neither `--mode plan` nor `--sandbox` stops it
//! from writing files, inside and outside its folder (verified). So it always
//! runs in a cage (see [`super::cage`]) where the disk is read-only, and without
//! bubblewrap magi does not use it. It never writes for a mission.
//!
//! The cage leaves it the network, which it needs to answer. So its shell and its
//! readers of web pages are denied by rule ([`rules`]): in the cage alone `curl` worked,
//! and could have sent out what it had read (verified, before and after). No rule stops
//! its web search (verified): a query reaches the search engine, never a page.

use super::process::{Job, Output, PrivateDir, run};
use super::{Call, Reply, Tools, cage, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::{Value, json};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// This machine's agy does not know `--settings` (another version): from then on it is
/// started without the rules, and is not sent on the web.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// Without this agy tries tools that it may not use here, and then says nothing.
fn house_rules(tools: Tools) -> String {
    let may = match tools {
        Tools::Web => "You can search the web here, and nothing else: no files, no commands.",
        _ => {
            "You are in a read-only environment: you can list, search and view files, but not run commands or write \
             files."
        }
    };
    format!("{may} Do not create plan files and do not ask for approval: answer directly in your reply.")
}

/// What agy may use in this call, as permission rules that are never saved. A denial wins
/// over whatever the user's own settings allow.
fn rules(tools: Tools) -> String {
    let mut deny = vec!["command(*)", "write_file(*)", "execute_url(*)", "mcp(*)"];
    let mut allow = Vec::new();
    if tools == Tools::Web {
        deny.push("read_file(*)");
        allow.push("read_url(*)");
    } else {
        deny.push("read_url(*)");
    }
    json!({"permissions": {"allow": allow, "deny": deny}}).to_string()
}

/// Linux takes at most 128 KiB in one argument: a longer prompt goes in a file.
const MAX_ARG: usize = 96 * 1024;

/// The whole prompt agy reads.
fn prompt(call: &Call) -> String {
    format!("{}\n{}\n\n{}", call.system, house_rules(call.tools), call.user)
}

/// What goes after `-p` when the prompt is in `file`.
fn pointer(file: &Path) -> String {
    format!(
        "Your instructions are too long for the command line: they are in the file {}. Read the whole file first, \
         then do exactly what it says and answer as it asks. {}",
        file.display(),
        house_rules(Tools::Read)
    )
}

pub(super) fn argv(model: Option<&str>, call: &Call, prompt: String, ruled: bool) -> Vec<String> {
    let effort = if call.effort == "minimal" { "low" } else { call.effort };
    let mut a = strings(["agy", "--output-format", "json", "--disable-slash-commands"]);
    if ruled {
        a.extend(["--settings".into(), rules(call.tools)]);
    }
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

/// Did agy refuse to start because it does not know `--settings`?
fn unknown_settings(o: &Output) -> bool {
    !o.ok && [&o.stderr, &o.stdout].iter().any(|t| t.contains("not defined: -settings"))
}

pub(super) fn complete(model: Option<&str>, in_cage: bool, call: &Call, cwd: &Path, dir: &PrivateDir) -> Result<Reply> {
    let tmp = dir.file("tmp");
    std::fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let mut text = prompt(call);
    if text.len() > MAX_ARG && call.tools == Tools::Web {
        bail!("agy: the request is too long to look it up on the web");
    }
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
    let ask = |ruled: bool| {
        if !ruled && call.tools == Tools::Web {
            bail!("agy: this version cannot search the web without reading files too: update it");
        }
        let argv = argv(model, call, text.clone(), ruled);
        let argv = if in_cage { caged(argv, home.as_deref(), &tmp) } else { argv };
        // A little margin beyond the --print-timeout that agy applies by itself.
        let job = Job::new(&argv, cwd, call.timeout + Duration::from_secs(10)).cancel(call.cancel);
        run(&job.env("TMPDIR", tmp.display().to_string()))
    };
    let ruled = !PLAIN.load(Ordering::Relaxed);
    let mut o = ask(ruled)?;
    if ruled && unknown_settings(&o) {
        // It stopped before calling any model: nothing was spent.
        PLAIN.store(true, Ordering::Relaxed);
        o = ask(false)?;
    }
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
            cancel: None,
        };
        let a = argv(None, &call, prompt(&call), true);
        assert_eq!(a[a.len() - 2], "-p");
        let prompt = a.last().unwrap();
        assert!(prompt.starts_with("S\n") && prompt.ends_with("\n\nU") && prompt.contains("read-only"));
        let caged = caged(a, None, Path::new("/x/tmp"));
        assert_eq!(caged[0], "bwrap", "in the cage if the user wants one");
        assert!(caged.windows(3).any(|w| w == ["--ro-bind", "/", "/"]));
        let long = pointer(Path::new("/x/tmp/instructions.md"));
        assert!(long.contains("/x/tmp/instructions.md") && long.len() < 1024);
    }

    #[test]
    fn the_shell_is_denied_and_the_web_goes_without_files() {
        let denied = |tools, what: &str| {
            let v: Value = serde_json::from_str(&rules(tools)).unwrap();
            v["permissions"]["deny"].as_array().unwrap().iter().any(|r| r == what)
        };
        for tools in [Tools::None, Tools::Read, Tools::Web] {
            assert!(denied(tools, "command(*)") && denied(tools, "write_file(*)"), "the cage leaves it the network");
        }
        assert!(denied(Tools::Read, "read_url(*)") && !denied(Tools::Read, "read_file(*)"));
        assert!(denied(Tools::Web, "read_file(*)") && !denied(Tools::Web, "read_url(*)"));
        assert!(house_rules(Tools::Web).contains("search the web") && !house_rules(Tools::Read).contains("the web"));
        let o = |stderr: &str| Output { stdout: String::new(), stderr: stderr.into(), ok: false, code: Some(2) };
        assert!(unknown_settings(&o("flags provided but not defined: -settings\nUsage of agy:")));
        assert!(!unknown_settings(&o("quota exceeded")));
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
