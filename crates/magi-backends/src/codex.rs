//! OpenAI Codex: `codex exec`, with the ChatGPT account. No saved session; the
//! prompt arrives on stdin, the last message is written to a file in the call's
//! private folder.
//!
//! - Normally (and for the reviewer) the sandbox is read-only.
//! - The writer of a mission uses `workspace-write`: it writes only in the working
//!   folder and in a private temporary one (the shared /tmp, which the sandbox
//!   would leave writable, is excluded), without network. Verified. One limit of
//!   codex remains: commands in the sandbox can *read* files outside.
//! - Who only answers, or only searches the web, has no shell ([`NO_FILES`]), so there
//!   is nothing it can read. Verified: asked for a file, it finds no tool for it.
//! - What a call never uses is switched off ([`LIGHT`]): each tool codex offers its
//!   model is described to it at every call, and those descriptions are most of what a
//!   short call costs (measured: 15,060 tokens before, 9,300 after). The user's MCP
//!   servers stay out too, as claude's already do: each by its name ([`servers`]).

use super::process::{Job, Output, PrivateDir, run};
use super::{Call, Reply, Tools, fail, strings};
use anyhow::{Result, anyhow, bail};
use serde_json::Value;
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// The parts of codex that a vote, an answer or an archangel has no use for.
const LIGHT: [&str; 11] = [
    "--disable",
    "plugins",
    "--disable",
    "apps",
    "--disable",
    "browser_use",
    "--disable",
    "computer_use",
    "--disable",
    "image_generation",
    "--no-subagents",
];

/// The tools of codex that read this machine's files.
const NO_FILES: [&str; 6] = ["--disable", "shell_tool", "--disable", "unified_exec", "--disable", "view_image"];

/// This machine's codex does not know one of those switches (another version): from
/// then on it is started without them.
static PLAIN: AtomicBool = AtomicBool::new(false);

/// The MCP servers in the user's `config.toml`. They are switched off one by one, because
/// `mcp_servers={}` adds to that table and takes nothing out of it: they used to start all
/// the same, and one of them (the JavaScript engine that comes with the app) reads files
/// even where codex has no shell. It obeyed the sandbox: no writing, no network.
fn servers(config: &str) -> Vec<String> {
    let table = config.parse::<toml::Table>().unwrap_or_default();
    let named = table.get("mcp_servers").and_then(toml::Value::as_table);
    named.into_iter().flat_map(|t| t.keys()).map(|k| quoted(k)).collect()
}

/// A name as it is written in a dotted key.
fn quoted(key: &str) -> String {
    let bare = !key.is_empty() && key.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c));
    if bare { key.to_string() } else { toml::Value::from(key).to_string() }
}

/// What the user's codex is configured with. The file holds no login.
fn config() -> String {
    let home = std::env::var_os("CODEX_HOME").map(PathBuf::from);
    let home = home.or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".codex")));
    home.and_then(|h| std::fs::read_to_string(h.join("config.toml")).ok()).unwrap_or_default()
}

pub(super) fn effort(e: &str) -> &'static str {
    match e {
        "low" | "minimal" => "low",
        "high" | "xhigh" | "max" => "high",
        _ => "medium",
    }
}

/// `light`: the user's MCP servers to leave out, or `None` for a codex that does not know
/// the switches.
pub(super) fn argv(
    model: Option<&str>,
    call: &Call,
    out_file: &Path,
    schema_file: Option<&Path>,
    tmp: &Path,
    light: Option<&[String]>,
) -> Vec<String> {
    let sandbox = if call.tools == Tools::Edit { "workspace-write" } else { "read-only" };
    let mut a = strings(["codex", "exec", "--skip-git-repo-check", "--sandbox", sandbox, "--ephemeral", "--json"]);
    if let Some(servers) = light {
        a.extend(strings(LIGHT));
        for s in servers {
            a.extend(["-c".into(), format!("mcp_servers.{s}.enabled=false")]);
        }
        if matches!(call.tools, Tools::None | Tools::Web) {
            a.extend(strings(NO_FILES));
        }
        let web = if call.tools == Tools::Web { "live" } else { "disabled" };
        a.extend(["-c".into(), format!("web_search=\"{web}\"")]);
    }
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

/// The tokens of the whole turn and, if it failed, why: codex writes one JSON event per
/// line. (The answer itself is in the file of `-o`.)
fn events(stdout: &str) -> (Reply, Option<String>) {
    let mut reply = Reply::default();
    let mut error = None;
    for v in stdout.lines().filter_map(|l| serde_json::from_str::<Value>(l).ok()) {
        match v["type"].as_str() {
            Some("turn.completed") => {
                let n = |k: &str| v["usage"][k].as_u64().unwrap_or(0);
                reply.input_tokens += n("input_tokens");
                reply.cached_tokens += n("cached_input_tokens");
                reply.output_tokens += n("output_tokens");
            }
            Some("turn.failed") => error = v["error"]["message"].as_str().map(String::from).or(error),
            Some("error") => error = v["message"].as_str().map(String::from).or(error),
            _ => {}
        }
    }
    (reply, error)
}

/// Did codex refuse to start because of one of the switches of [`LIGHT`]?
fn unknown_switch(o: &Output) -> bool {
    !o.ok && ["Unknown feature flag", "unexpected argument"].iter().any(|m| o.stderr.contains(m))
}

pub(super) fn complete(model: Option<&str>, call: &Call, cwd: &Path, dir: &PrivateDir) -> Result<Reply> {
    let out_file = dir.file("last-message.txt");
    let schema_file = match call.schema {
        Some(schema) => {
            let f = dir.file("schema.json");
            std::fs::write(&f, schema.to_string())?;
            Some(f)
        }
        None => None,
    };
    let prompt = format!("{}\n\n{}", call.system, call.user);
    // The writer's private temporary folder: inside the call's folder, it goes away with it.
    let tmp = dir.file("tmp");
    if call.tools == Tools::Edit {
        std::fs::DirBuilder::new().mode(0o700).create(&tmp)?;
    }
    let servers = servers(&config());
    let ask = |light: bool| {
        if !light && call.tools == Tools::Web {
            // Without its switches it would have the web and the shell together.
            bail!("codex: this version cannot search the web without reading files too: update it");
        }
        let argv = argv(model, call, &out_file, schema_file.as_deref(), &tmp, light.then_some(&servers[..]));
        let job = Job::new(&argv, cwd, call.timeout).stdin(&prompt).cancel(call.cancel);
        run(&if call.tools == Tools::Edit { job.env("TMPDIR", tmp.display().to_string()) } else { job })
    };
    let light = !PLAIN.load(Ordering::Relaxed);
    let mut o = ask(light)?;
    if light && unknown_switch(&o) {
        // It stopped before calling any model: nothing was spent.
        PLAIN.store(true, Ordering::Relaxed);
        o = ask(false)?;
    }
    let text = std::fs::read_to_string(&out_file).unwrap_or_default();
    let (usage, error) = events(&o.stdout);
    if !o.ok || text.trim().is_empty() {
        return Err(match error {
            Some(e) => anyhow!("codex: {}", magi_text::one_line(&magi_text::clean(&e), 300)),
            None => fail("codex", &o),
        });
    }
    Ok(Reply { text: text.trim().to_string(), ..usage })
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
        let a = argv(None, &call, Path::new("/x/out"), None, Path::new("/x/tmp"), Some(&[]));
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
            workdir: Workdir::Project(Path::new("/copy")),
            timeout: Duration::from_secs(1),
            tools: Tools::Edit,
            cancel: None,
        };
        let a = argv(None, &call, Path::new("/x/out"), None, Path::new("/x/tmp"), Some(&[]));
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--sandbox", "workspace-write"));
        assert!(pair("-c", "sandbox_workspace_write.exclude_slash_tmp=true"), "no shared /tmp");
        assert!(pair("-c", "sandbox_workspace_write.exclude_tmpdir_env_var=true"));
        assert!(pair("--add-dir", "/x/tmp"));
        assert!(!a.iter().any(|x| x.contains("dangerously") || x == "danger-full-access"));
    }

    #[test]
    fn unused_parts_are_switched_off_and_the_web_goes_without_files() {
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
        let servers = ["node_repl".to_string()];
        let has = |tools, light: bool, x: &str| {
            let (out, tmp) = (Path::new("/x/out"), Path::new("/x/tmp"));
            argv(None, &call(tools), out, None, tmp, light.then_some(&servers[..])).iter().any(|a| a == x)
        };
        assert!(has(Tools::Read, true, "mcp_servers.node_repl.enabled=false"));
        assert!(has(Tools::Read, true, "--no-subagents") && has(Tools::Read, true, "web_search=\"disabled\""));
        assert!(!has(Tools::Read, true, "shell_tool"), "who reads the project needs the shell");
        assert!(has(Tools::Web, true, "web_search=\"live\"") && has(Tools::Web, true, "shell_tool"));
        assert!(has(Tools::None, true, "web_search=\"disabled\"") && has(Tools::None, true, "shell_tool"));
        assert!(!has(Tools::Read, false, "--no-subagents"), "a codex that does not know them starts all the same");
        let o = |stderr: &str| Output { stdout: String::new(), stderr: stderr.into(), ok: false, code: Some(1) };
        assert!(unknown_switch(&o("Error: Unknown feature flag: apps")));
        assert!(unknown_switch(&o("error: unexpected argument '--no-subagents' found")));
        assert!(!unknown_switch(&o("You've hit your usage limit")));
    }

    #[test]
    fn the_users_mcp_servers_are_named_one_by_one() {
        let config = "model = \"x\"\n[mcp_servers.node_repl]\ncommand = \"a\"\n[mcp_servers.node_repl.env]\nA = \"1\"\n\
                      [mcp_servers.\"my server\"]\ncommand = \"b\"\n[tui]\nx = 1\n";
        assert_eq!(servers(config), ["\"my server\"", "node_repl"]);
        assert!(servers("").is_empty() && servers("not = = toml").is_empty() && servers("mcp_servers = 3").is_empty());
    }

    #[test]
    fn events_carry_the_tokens_and_the_reason_of_a_failure() {
        let done = r#"{"type":"turn.started"}
{"type":"item.completed","item":{"type":"error","message":"only a warning"}}
{"type":"turn.completed","usage":{"input_tokens":9301,"cached_input_tokens":6784,"output_tokens":14}}"#;
        let (reply, error) = events(done);
        assert_eq!((reply.input_tokens, reply.cached_tokens, reply.output_tokens), (9301, 6784, 14));
        assert!(error.is_none());
        let failed = r#"{"type":"error","message":"stream lost"}
{"type":"turn.failed","error":{"message":"usage limit reached"}}"#;
        assert_eq!(events(failed).1.as_deref(), Some("usage limit reached"));
        assert!(events("not json").1.is_none());
    }
}
