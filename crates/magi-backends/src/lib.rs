//! The nodes' backends: every model is a CLI installed on this machine, used with
//! the login it already has (no API, no key).
//!
//! - `claude[:model]`  → Claude Code (`claude -p`, no tools; the web through [`browser`])
//! - `codex[:model]`   → OpenAI Codex (`codex exec`, read-only sandbox)
//! - `agy[:model]`     → Google Antigravity (`agy -p`; in a read-only cage with `[security] cage`)
//! - `ollama:<model>`  → local model (`ollama run`)
//! - `cmd:<name>`      → any other CLI, defined in `[commands.<name>]`
//! - `mock`            → fixed rules, no model
//!
//! [`quota`] asks the same CLIs how much of the user's plans is left (no model called).
//!
//! Normally a model only answers ([`Tools::None`]). In missions the planner and the
//! reviewer read the files of the working copy ([`Tools::Read`]) and the writer
//! changes them ([`Tools::Edit`]): only claude and codex, the CLIs that stay inside
//! the folder (verified; agy writes outside too). Whoever looks something up on the
//! web ([`Tools::Web`]) has the web and nothing else: files and web never go together,
//! so no page can make a model carry the project's code out.
//!
//! To add a CLI: a file with `argv()` and `parse()` (pure functions, testable
//! without the CLI) and an entry in [`Backend`] and in [`spec::Spec`].

mod agy;
pub mod browser;
pub mod cage;
mod claude;
mod codex;
mod custom;
mod ollama;
pub mod probe;
pub mod process;
pub mod quota;
pub mod spec;

pub use probe::{Probe, Wishes};
pub use spec::{CommandSpec, resolve};

use anyhow::{Result, anyhow, bail};
use magi_text as text;
use process::{Output, PrivateDir};
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The model runs on somebody else's servers (even if the CLI is local).
    Cloud,
    Local,
    Demo,
}

#[derive(Debug, Default, Clone)]
pub struct Reply {
    pub text: String,
    /// Everything the model read, over all the turns of the call.
    pub input_tokens: u64,
    /// The part of them it had already read (a cache: far lighter on the plan).
    pub cached_tokens: u64,
    pub output_tokens: u64,
    /// Actions the CLI denied to the model (outside the folder, git files…).
    pub denied: u32,
}

/// What one or more calls cost.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Tokens {
    pub input: u64,
    /// The part of `input` read from a cache.
    pub cached: u64,
    pub output: u64,
}

impl Tokens {
    pub fn is_zero(&self) -> bool {
        *self == Tokens::default()
    }

    /// `12.3k in (9.1k cached) · 850 out`
    pub fn label(&self) -> String {
        let cached = if self.cached > 0 { format!(" ({} cached)", round(self.cached)) } else { String::new() };
        format!("{} in{cached} · {} out", round(self.input), round(self.output))
    }

    /// `12.3k→850`, where there is no room for more.
    pub fn short(&self) -> String {
        format!("{}→{}", round(self.input), round(self.output))
    }
}

/// `850`, `12.3k`, `340k`, `1.2M`.
fn round(n: u64) -> String {
    match n {
        0..1_000 => n.to_string(),
        1_000..100_000 => format!("{:.1}k", n as f64 / 1e3),
        100_000..1_000_000 => format!("{}k", n / 1_000),
        _ => format!("{:.1}M", n as f64 / 1e6),
    }
}

impl std::ops::AddAssign for Tokens {
    fn add_assign(&mut self, other: Tokens) {
        self.input += other.input;
        self.cached += other.cached;
        self.output += other.output;
    }
}

impl Reply {
    pub fn tokens(&self) -> Tokens {
        Tokens { input: self.input_tokens, cached: self.cached_tokens, output: self.output_tokens }
    }
}

/// Where the CLI runs.
#[derive(Debug, Clone, Copy)]
pub enum Workdir<'a> {
    /// An empty private folder: no hooks, CLAUDE.md or AGENTS.md from the project.
    Isolated,
    /// The project's folder (`[security] isolate_cli = false`).
    Project(&'a Path),
}

/// How the error starts when the provider stops a request because of its content.
const REFUSED: &str = "request stopped by the model's safety filters";

/// Explicit provider refusal. Only a local stand-in may retry it.
pub fn refused(error: &str) -> bool {
    error.contains(REFUSED)
}

/// What the model may do besides answering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tools {
    /// No tools: it just answers (council, SEELE, questions).
    #[default]
    None,
    /// Searches the web, and sees no file of this machine.
    Web,
    /// Reads the files of the working folder, without writing (planner and reviewer of a mission).
    Read,
    /// Reads and changes only the files of the working folder, without network (the writer).
    Edit,
}

pub struct Call<'a> {
    pub system: &'a str,
    pub user: &'a str,
    pub effort: &'a str,
    pub schema: Option<&'a Value>,
    pub workdir: Workdir<'a>,
    pub timeout: Duration,
    pub tools: Tools,
    /// If it becomes true, the CLI is stopped.
    pub cancel: Option<&'a AtomicBool>,
}

#[derive(Clone, Debug)]
pub enum Backend {
    /// `caged`: with `[security] cage` it writes in missions without a shell.
    Claude {
        model: Option<String>,
        caged: bool,
    },
    Codex {
        model: Option<String>,
    },
    /// `caged`: inside bubblewrap (`[security] cage`).
    Agy {
        model: Option<String>,
        caged: bool,
    },
    Ollama {
        model: String,
    },
    Cmd {
        name: String,
        spec: CommandSpec,
    },
    Mock,
}

impl Backend {
    pub fn is_mock(&self) -> bool {
        matches!(self, Backend::Mock)
    }

    /// Can it change files, with file tools that stay inside the working folder? claude
    /// in restricted mode and codex in its sandbox can (verified); agy writes outside too,
    /// ollama and custom CLIs have no tools.
    pub fn can_edit(&self) -> bool {
        matches!(self, Backend::Claude { .. } | Backend::Codex { .. })
    }

    /// Can it write in a mission through magi, which puts in the copy the files it answers with?
    /// A local model: it has no tools of its own.
    pub fn writes_through_magi(&self) -> bool {
        self.place() == Place::Local
    }

    /// Can it run commands (builds, tests) while it writes? codex in its sandbox, claude
    /// with the user's permissions unless the user wants the cage.
    pub fn runs_commands(&self) -> bool {
        matches!(self, Backend::Codex { .. } | Backend::Claude { caged: false, .. })
    }

    /// Can it search the web while seeing nothing of this machine ([`Tools::Web`])? The
    /// three CLIs can (verified, each with a file it had to miss).
    pub fn searches_web(&self) -> bool {
        matches!(self, Backend::Claude { .. } | Backend::Codex { .. } | Backend::Agy { .. })
    }

    /// Does it read the files of the working folder by itself (otherwise it only sees the prompt)?
    pub fn reads_files(&self) -> bool {
        matches!(self, Backend::Claude { .. } | Backend::Codex { .. } | Backend::Agy { .. })
    }

    /// The model's family: two nodes of the same family make similar mistakes.
    pub fn family(&self) -> &str {
        match self {
            Backend::Claude { .. } => "claude",
            Backend::Codex { .. } => "codex",
            Backend::Agy { .. } => "agy",
            Backend::Ollama { model } => model.split(':').next().unwrap_or(model),
            Backend::Cmd { name, .. } => name,
            Backend::Mock => "mock",
        }
    }

    /// `family:model`, or the family alone: the key of a `[skills]` entry.
    pub fn key(&self) -> String {
        match self {
            Backend::Claude { model: Some(m), .. }
            | Backend::Codex { model: Some(m) }
            | Backend::Agy { model: Some(m), .. } => {
                format!("{}:{m}", self.family())
            }
            Backend::Ollama { model } => model.clone(),
            _ => self.family().to_string(),
        }
    }

    pub fn place(&self) -> Place {
        match self {
            Backend::Claude { .. } | Backend::Codex { .. } | Backend::Agy { .. } => Place::Cloud,
            Backend::Ollama { .. } => Place::Local,
            Backend::Cmd { spec, .. } if spec.local => Place::Local,
            Backend::Cmd { .. } => Place::Cloud,
            Backend::Mock => Place::Demo,
        }
    }

    pub fn place_label(&self) -> &'static str {
        match self.place() {
            Place::Cloud => "cloud",
            Place::Local => "local",
            Place::Demo => "demo",
        }
    }

    pub fn label(&self) -> String {
        let with = |cli: &str, m: &Option<String>| match m {
            Some(m) => format!("{cli} {m}"),
            None => cli.to_string(),
        };
        match self {
            Backend::Claude { model, .. } => with("claude", model),
            Backend::Codex { model } => with("codex", model),
            Backend::Agy { model, .. } => with("agy", model),
            Backend::Ollama { model } => model.clone(),
            Backend::Cmd { name, .. } => name.clone(),
            Backend::Mock => "mock (demo)".into(),
        }
    }

    /// A single request. With `schema` the reply is bound to JSON (natively where the
    /// CLI supports it, otherwise by instruction).
    pub fn complete(&self, call: &Call) -> Result<Reply> {
        if self.is_mock() {
            bail!("mock backend: no model");
        }
        if call.tools == Tools::Edit {
            if !self.can_edit() {
                bail!("{}: cannot edit files while staying inside the working folder", self.label());
            }
            if matches!(call.workdir, Workdir::Isolated) {
                bail!("edits requested without a working folder");
            }
        }
        if call.tools == Tools::Web {
            if !self.searches_web() {
                bail!("{}: cannot search the web", self.label());
            }
            if matches!(call.workdir, Workdir::Project(_)) {
                bail!("the web and the project's files never go together");
            }
        }
        let dir = PrivateDir::new()?;
        let cwd = match call.workdir {
            Workdir::Isolated => dir.path(),
            Workdir::Project(p) => p,
        };
        let reply = match self {
            Backend::Claude { model, caged } => claude::complete(model.as_deref(), *caged, call, cwd, &dir),
            Backend::Codex { model } => codex::complete(model.as_deref(), call, cwd, &dir),
            Backend::Agy { model, caged } => agy::complete(model.as_deref(), *caged, call, cwd, &dir),
            Backend::Ollama { model } => ollama::complete(model, call, cwd),
            Backend::Cmd { spec, .. } => custom::complete(spec, call, cwd),
            Backend::Mock => unreachable!(),
        }?;
        check_not_empty(self, call.tools, reply)
    }
}

// ── shared by the adapters ──────────────────────────────────────────

/// A reply without text is an error, not a silence. The writer of a mission is the
/// exception: what counts is the files it changed, not the summary.
fn check_not_empty(backend: &Backend, tools: Tools, reply: Reply) -> Result<Reply> {
    if reply.text.trim().is_empty() && tools != Tools::Edit {
        bail!("{}: empty reply", backend.label());
    }
    Ok(reply)
}

fn strings<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// The most useful error: the last non-empty line of stderr (or stdout), cleaned.
fn fail(prog: &str, o: &Output) -> anyhow::Error {
    let msg = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
    let cleaned = text::clean(msg);
    let last = cleaned.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("error");
    anyhow!("{prog}: {}", text::one_line(last, 300))
}

/// For the CLIs without a system prompt: everything in a single text.
fn merged(call: &Call) -> String {
    let mut s = format!("{}\n\n{}", call.system, call.user);
    if let Some(schema) = call.schema {
        s.push_str(&format!("\n\nReply ONLY with a JSON object that matches this schema:\n{schema}"));
    }
    s
}

/// The structured output, if there is one, otherwise the given text field.
fn structured_or(v: &Value, field: &str) -> String {
    match &v["structured_output"] {
        Value::Null => v[field].as_str().unwrap_or_default().trim().to_string(),
        so => so.to_string(),
    }
}

/// Removes the `<think>…</think>` blocks that some local models emit.
fn strip_think(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("<think>") {
        out.push_str(&rest[..start]);
        match rest[start..].find("</think>") {
            Some(end) => rest = &rest[start + end + "</think>".len()..],
            None => {
                rest = "";
                break;
            }
        }
    }
    out.push_str(rest);
    out.trim().to_string()
}

/// Free text from a local CLI: cleaned, without reasoning, with an estimate of the tokens.
fn plain_reply(stdout: &str) -> Reply {
    let text = strip_think(&text::clean(stdout));
    Reply { output_tokens: (text.len() / 4) as u64, text, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tokens_add_up_and_read_well() {
        let mut t =
            Reply { input_tokens: 9_301, cached_tokens: 6_784, output_tokens: 14, ..Default::default() }.tokens();
        assert_eq!(t.label(), "9.3k in (6.8k cached) · 14 out");
        t += Tokens { input: 400_000, cached: 0, output: 1_500 };
        assert_eq!(t.label(), "409k in (6.8k cached) · 1.5k out");
        assert!(!t.is_zero() && Tokens::default().is_zero());
    }

    #[test]
    fn think_blocks_are_removed() {
        assert_eq!(strip_think("<think>hmm</think>hello"), "hello");
        assert_eq!(strip_think("a<think>x</think>b<think>y</think>c"), "abc");
    }

    #[test]
    fn structured_output_wins() {
        let v = json!({"result": "text", "structured_output": {"verdict": "deny"}});
        assert_eq!(structured_or(&v, "result"), r#"{"verdict":"deny"}"#);
        let v = json!({"response": "hello\n"});
        assert_eq!(structured_or(&v, "response"), "hello");
    }

    #[test]
    fn errors_are_one_clean_line() {
        let stderr = "line 1\n\x1b[31mfinal error\x1b[0m\n\n".into();
        let o = Output { stdout: String::new(), stderr, ok: false, code: Some(1) };
        assert_eq!(fail("x", &o).to_string(), "x: final error");
    }

    #[test]
    fn silence_is_an_error_except_for_the_writer() {
        let agy = Backend::Agy { model: None, caged: true };
        let err = check_not_empty(&agy, Tools::None, Reply { text: " \n".into(), ..Default::default() }).unwrap_err();
        assert_eq!(err.to_string(), "agy: empty reply");
        assert!(check_not_empty(&agy, Tools::Edit, Reply::default()).is_ok());
    }

    #[test]
    fn only_contained_clis_may_edit() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Project(Path::new("/tmp")),
            timeout: Duration::from_secs(1),
            tools: Tools::Edit,
            cancel: None,
        };
        let refused = Backend::Agy { model: None, caged: true }.complete(&call).unwrap_err().to_string();
        assert!(refused.contains("cannot edit files"), "{refused}");
        assert!(Backend::Ollama { model: "qwen3:14b".into() }.complete(&call).is_err());
        let isolated = Call { workdir: Workdir::Isolated, ..call };
        let err = Backend::Claude { model: None, caged: false }.complete(&isolated).unwrap_err().to_string();
        assert!(err.contains("without a working folder"), "{err}");
    }

    #[test]
    fn the_web_never_goes_with_the_projects_files() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Project(Path::new("/tmp")),
            timeout: Duration::from_secs(1),
            tools: Tools::Web,
            cancel: None,
        };
        for b in [
            Backend::Claude { model: None, caged: true },
            Backend::Codex { model: None },
            Backend::Agy { model: None, caged: true },
        ] {
            let err = b.complete(&call).unwrap_err().to_string();
            assert!(b.searches_web() && err.contains("never go together"), "{err}");
        }
        let local = Backend::Ollama { model: "qwen3:14b".into() };
        let alone = Call { workdir: Workdir::Isolated, ..call };
        assert!(local.complete(&alone).unwrap_err().to_string().contains("cannot search the web"));
    }
}
