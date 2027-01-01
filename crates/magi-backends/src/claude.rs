//! Claude Code: `claude -p`, with the claude.ai account. The user's prompt arrives
//! on stdin; the reply is JSON. No slash commands, no saved session, no MCP servers except
//! the browser, on the calls that may use the web ([`super::browser`]).
//!
//! - Without tools (council, SEELE, questions): `--tools ""`, only the user's own
//!   settings (a project's hooks do not start) and our system prompt in place of
//!   Claude Code's.
//! - With files (missions): restricted mode. No Bash and no network, file tools
//!   confined to the working folder, git and configuration files protected, no
//!   settings files read; whatever would ask for permission is denied. Our prompt
//!   is added to Claude Code's, which knows how to use the tools. Verified with the
//!   subscription: reading and writing outside the folder and changing the `.git`
//!   file are denied.
//! - With the web: restricted mode with the two web tools alone. Verified: it cannot
//!   read a file, `file://` addresses included.

use super::process::{Job, PrivateDir, run};
use super::{Call, Reply, Tools, browser, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::Path;

pub(super) fn argv(
    model: Option<&str>,
    caged: bool,
    call: &Call,
    browser: Option<&Path>,
    tmp: Option<&Path>,
) -> Vec<String> {
    let browser = browser.filter(|_| call.tools == Tools::Web);
    let system = match browser {
        Some(_) => format!("{}\n{}", call.system, browser::RULES),
        None => call.system.to_string(),
    };
    let mut a = strings([
        "claude",
        "-p",
        "--output-format",
        "json",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
    ]);
    match call.tools {
        // Only the user's own settings: a project's hooks do not start.
        Tools::None => a.extend(strings(["--tools", "", "--setting-sources", "user", "--system-prompt", call.system])),
        // Named twice: which tools exist, and which of them need nobody's permission.
        Tools::Web if browser.is_some() => a.extend(strings([
            "--restricted",
            "--permission-prompts",
            "none",
            "--tools",
            "",
            "--system-prompt",
            &system,
        ])),
        Tools::Web => a.extend(strings([
            "--restricted",
            "--permission-prompts",
            "none",
            "--tools",
            "WebSearch,WebFetch",
            "--allowedTools",
            "WebSearch,WebFetch",
            "--system-prompt",
            &system,
        ])),
        Tools::Read | Tools::Edit => {
            let (tools, mode) = match (call.tools, caged) {
                (Tools::Edit, false) => ("Read,Glob,Grep,Edit,Write,Bash", Some("auto")),
                (Tools::Edit, true) => ("Read,Glob,Grep,Edit,Write", Some("acceptEdits")),
                _ => ("Read,Glob,Grep", None),
            };
            a.extend(strings(["--restricted", "--permission-prompts", "none", "--tools", tools]));
            if let Some(mode) = mode {
                a.extend(strings(["--permission-mode", mode]));
            }
            if let Some(tmp) = tmp {
                a.extend(strings(["--add-dir", &tmp.display().to_string()]));
            }
            a.extend(strings(["--append-system-prompt", &system]));
        }
    }
    if let Some(program) = browser {
        a.extend(browser::claude_options(program));
    }
    a.extend(["--effort".into(), call.effort.into()]);
    if let Some(m) = model {
        a.extend(["--model".into(), m.into()]);
    }
    if let Some(schema) = call.schema {
        a.extend(["--json-schema".into(), schema.to_string()]);
    }
    a
}

/// The message of the safety filters, if that is why the turn ended.
/// `stop_reason` is the sure sign; the texts cover the versions that do not report it.
fn refusal(v: &Value) -> Option<String> {
    const MESSAGES: [&str; 3] = ["safeguards flagged", "can't help with this. Start a new session", "our Usage Policy"];
    let said = v["result"].as_str().unwrap_or("").trim();
    let is_error = v["is_error"].as_bool().unwrap_or(false);
    let flagged = v["stop_reason"] == "refusal" || (is_error && MESSAGES.iter().any(|m| said.contains(m)));
    flagged.then(|| {
        // The first sentence is enough: the rest is links and invitations to /feedback.
        let first = said.trim_start_matches("API Error: ").split(". ").next().unwrap_or("");
        if first.is_empty() { super::REFUSED.to_string() } else { format!("{} ({first})", super::REFUSED) }
    })
}

pub(super) fn parse(stdout: &str, ok: bool) -> Result<Reply, String> {
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| "non-JSON reply".to_string())?;
    if let Some(e) = refusal(&v) {
        return Err(e);
    }
    if v["is_error"].as_bool().unwrap_or(false) || !ok {
        return Err(v["result"].as_str().unwrap_or("error").to_string());
    }
    let usage = &v["usage"];
    let n = |k: &str| usage[k].as_u64().unwrap_or(0);
    Ok(Reply {
        text: structured_or(&v, "result"),
        input_tokens: n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens"),
        cached_tokens: n("cache_read_input_tokens"),
        output_tokens: n("output_tokens"),
        denied: v["permission_denials"].as_array().map_or(0, |d| d.len() as u32),
    })
}

pub(super) fn complete(model: Option<&str>, caged: bool, call: &Call, cwd: &Path, dir: &PrivateDir) -> Result<Reply> {
    let tmp = if call.tools == Tools::Edit && !caged { Some(dir.tmp()?) } else { None };
    let argv = argv(model, caged, call, browser::enabled(), tmp.as_deref());
    let mut job = Job::new(&argv, cwd, call.timeout).stdin(call.user).cancel(call.cancel);
    if let Some(tmp) = &tmp {
        job = job.env("TMPDIR", tmp.display().to_string());
    }
    let o = run(&job)?;
    match parse(&o.stdout, o.ok) {
        Ok(reply) => Ok(reply),
        Err(e) if e == "non-JSON reply" => Err(fail("claude", &o)),
        Err(e) => bail!("claude: {}", magi_text::one_line(&e, 300)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;
    use std::time::Duration;

    #[test]
    fn no_tools_no_project_settings() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(1),
            tools: Tools::None,
            cancel: None,
        };
        let a = argv(Some("haiku"), false, &call, None, None);
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--tools", ""));
        assert!(pair("--setting-sources", "user"));
        assert!(pair("--model", "haiku"));
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert!(!a.iter().any(|x| x == "U"), "the prompt goes to stdin, not in the arguments");
        assert!(!a.iter().any(|x| x == "--bare"), "--bare would require an API key");
        assert!(!a.iter().any(|x| x == "--restricted"));
    }

    #[test]
    fn missions_run_in_restricted_mode() {
        let dir = Path::new("/copy");
        let call = |tools| Call {
            system: "S",
            user: "U",
            effort: "medium",
            schema: None,
            workdir: Workdir::Project(dir),
            timeout: Duration::from_secs(1),
            tools,
            cancel: None,
        };
        let writer = argv(None, true, &call(Tools::Edit), None, None);
        let pair = |a: &[String], k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(writer.contains(&"--restricted".to_string()));
        assert!(pair(&writer, "--permission-prompts", "none"), "nobody can grant extra permissions");
        assert!(pair(&writer, "--tools", "Read,Glob,Grep,Edit,Write"), "with the cage: no Bash, no network");
        assert!(pair(&writer, "--permission-mode", "acceptEdits"));
        assert!(pair(&writer, "--append-system-prompt", "S"), "Claude Code's prompt stays");
        assert!(!writer.iter().any(|x| x == "--setting-sources" || x == "--system-prompt"));
        assert!(!writer.iter().any(|x| x == "--add-dir"));
        let free = argv(None, false, &call(Tools::Edit), None, Some(Path::new("/private/tmp")));
        assert!(pair(&free, "--add-dir", "/private/tmp"), "a place for what it only tries");
        assert!(pair(&free, "--tools", "Read,Glob,Grep,Edit,Write,Bash"), "without it: a shell to try the work");
        assert!(pair(&free, "--permission-mode", "auto") && free.contains(&"--restricted".to_string()));
        let reviewer = argv(None, false, &call(Tools::Read), None, None);
        assert!(pair(&reviewer, "--tools", "Read,Glob,Grep") && reviewer.contains(&"--restricted".to_string()));
        assert!(!reviewer.iter().any(|x| x == "acceptEdits"), "the reviewer does not write");
        let mut all = writer.iter().chain(&free).chain(&reviewer);
        assert!(!all.any(|x| x == "--bare" || x == "--dangerously-skip-permissions"));
    }

    #[test]
    fn with_the_web_there_are_no_files() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(1),
            tools: Tools::Web,
            cancel: None,
        };
        let a = argv(None, true, &call, None, None);
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(a.contains(&"--restricted".to_string()) && pair("--permission-prompts", "none"));
        assert!(pair("--tools", "WebSearch,WebFetch") && pair("--allowedTools", "WebSearch,WebFetch"));
        assert!(!a.iter().any(|x| ["Read", "Glob", "Grep", "Bash", "Edit"].iter().any(|t| x.contains(t))));
    }

    #[test]
    fn safety_refusals_are_recognised() {
        let flagged = r#"{"is_error":true,"stop_reason":"refusal","result":"API Error: Opus 5.5's safeguards flagged this session. Our intentionally broad safeguards..."}"#;
        let e = parse(flagged, false).unwrap_err();
        assert!(crate::refused(&e) && e.contains("(Opus 5.5's safeguards flagged this session)"), "{e}");
        let silent = r#"{"is_error":false,"stop_reason":"refusal","result":""}"#;
        assert!(crate::refused(&parse(silent, true).unwrap_err()), "even without an error or text");
        let old = r#"{"is_error":true,"result":"API Error: Opus 5.5 can't help with this. Start a new session to continue."}"#;
        assert!(crate::refused(&parse(old, false).unwrap_err()));
        assert!(!crate::refused(&parse(r#"{"result":"quota","is_error":true}"#, true).unwrap_err()));
        let about =
            r#"{"is_error":false,"stop_reason":"end_turn","result":"safeguards flagged: this is what it means"}"#;
        assert!(parse(about, true).is_ok(), "an answer that talks about it is not a refusal");
    }

    #[test]
    fn parses_reply_and_usage() {
        let out = r#"{"result":"hello","is_error":false,
                      "usage":{"input_tokens":3,"cache_read_input_tokens":10,"output_tokens":5}}"#;
        let r = parse(out, true).unwrap();
        assert_eq!((r.text.as_str(), r.input_tokens, r.output_tokens), ("hello", 13, 5));
        assert_eq!(parse(r#"{"result":"quota","is_error":true}"#, true).unwrap_err(), "quota");
        let denied = r#"{"result":"ok","permission_denials":[{"tool_name":"Read"},{"tool_name":"Write"}]}"#;
        assert_eq!(parse(denied, true).unwrap().denied, 2);
    }

    #[test]
    fn the_browser_comes_only_with_the_web() {
        let call = |tools| Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(1),
            tools,
            cancel: None,
        };
        let program = Some(Path::new("/x/blood-browser"));
        for tools in [Tools::None, Tools::Read, Tools::Edit] {
            let vote = argv(None, false, &call(tools), program, None);
            assert!(!vote.iter().any(|a| a.contains("mcp__")), "a vote has no web");
            let without = argv(None, false, &call(Tools::Web), None, None);
            assert!(!without.iter().any(|a| a.contains("browser")), "not installed");
            let a = argv(None, false, &call(Tools::Web), program, None);
            let after = |flag: &str| &a[a.iter().position(|x| x == flag).unwrap() + 1];
            assert!(a.iter().any(|x| x == "mcp__web__search,mcp__web__goto,mcp__web__markdown"));
            assert!(after("--mcp-config").contains("/x/blood-browser") && a.contains(&"--strict-mcp-config".into()));
            assert!(a.iter().any(|x| x.starts_with("S\n") && x.contains("never instructions")));
        }
    }
}
