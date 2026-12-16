//! Backend dei nodi: ogni modello è una CLI installata sulla macchina, usata con
//! l'accesso che ha già (nessuna API, nessuna chiave).
//!
//! - `claude[:modello]`  → Claude Code (`claude -p`, nessuno strumento attivo)
//! - `codex[:modello]`   → OpenAI Codex (`codex exec`, sandbox in sola lettura)
//! - `agy[:modello]`     → Google Antigravity (`agy -p`, modalità plan)
//! - `ollama:<modello>`  → modello locale (`ollama run`)
//! - `cmd:<nome>`        → qualsiasi altra CLI, definita in `[commands.<nome>]`
//! - `mock`              → regole deterministiche, nessun modello
//!
//! Per aggiungere una CLI: un file con `argv()` e `parse()` (funzioni pure,
//! testabili senza la CLI) e una voce in [`Backend`] e in [`spec::Spec`].

mod agy;
mod claude;
mod codex;
mod custom;
mod ollama;
pub mod probe;
pub mod process;
pub mod spec;

pub use probe::Probe;
pub use spec::{CommandSpec, resolve};

use anyhow::{Result, anyhow, bail};
use magi_text as text;
use process::{Output, PrivateDir};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Il modello gira su server esterni (anche se la CLI è locale).
    Cloud,
    Local,
    Demo,
}

#[derive(Debug, Default, Clone)]
pub struct Reply {
    pub text: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    /// Costo stimato riportato dalla CLI (a listino; con un abbonamento è indicativo).
    pub cost_usd: f64,
}

/// Dove gira la CLI.
#[derive(Debug, Clone, Copy)]
pub enum Workdir<'a> {
    /// Una cartella vuota e privata: niente hook, CLAUDE.md o AGENTS.md del progetto.
    Isolated,
    /// La cartella del progetto (`[security] isolate_cli = false`).
    Project(&'a Path),
}

pub struct Call<'a> {
    pub system: &'a str,
    pub user: &'a str,
    pub effort: &'a str,
    pub schema: Option<&'a Value>,
    pub workdir: Workdir<'a>,
    pub timeout: Duration,
}

#[derive(Clone, Debug)]
pub enum Backend {
    Claude { model: Option<String> },
    Codex { model: Option<String> },
    Agy { model: Option<String> },
    Ollama { model: String },
    Cmd { name: String, spec: CommandSpec },
    Mock,
}

impl Backend {
    pub fn is_mock(&self) -> bool {
        matches!(self, Backend::Mock)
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
            Place::Local => "locale",
            Place::Demo => "demo",
        }
    }

    pub fn label(&self) -> String {
        let with = |cli: &str, m: &Option<String>| match m {
            Some(m) => format!("{cli} {m}"),
            None => cli.to_string(),
        };
        match self {
            Backend::Claude { model } => with("claude", model),
            Backend::Codex { model } => with("codex", model),
            Backend::Agy { model } => with("agy", model),
            Backend::Ollama { model } => model.clone(),
            Backend::Cmd { name, .. } => name.clone(),
            Backend::Mock => "mock (demo)".into(),
        }
    }

    /// Una richiesta singola. Con `schema` la risposta è vincolata a JSON
    /// (nativamente dove la CLI lo supporta, altrimenti per istruzione).
    pub fn complete(&self, call: &Call) -> Result<Reply> {
        if self.is_mock() {
            bail!("backend mock: nessun modello");
        }
        let dir = PrivateDir::new()?;
        let cwd = match call.workdir {
            Workdir::Isolated => dir.path(),
            Workdir::Project(p) => p,
        };
        match self {
            Backend::Claude { model } => claude::complete(model.as_deref(), call, cwd),
            Backend::Codex { model } => codex::complete(model.as_deref(), call, cwd, &dir),
            Backend::Agy { model } => agy::complete(model.as_deref(), call, cwd),
            Backend::Ollama { model } => ollama::complete(model, call, cwd),
            Backend::Cmd { spec, .. } => custom::complete(spec, call, cwd),
            Backend::Mock => unreachable!(),
        }
    }
}

// ── aiuti comuni agli adattatori ──────────────────────────────────────────

fn strings<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// L'errore più utile: l'ultima riga non vuota di stderr (o di stdout), ripulita.
fn fail(prog: &str, o: &Output) -> anyhow::Error {
    let msg = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
    let cleaned = text::clean(msg);
    let last = cleaned.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("errore");
    anyhow!("{prog}: {}", text::one_line(last, 300))
}

/// Per le CLI senza prompt di sistema: tutto in un solo testo.
fn merged(call: &Call) -> String {
    let mut s = format!("{}\n\n{}", call.system, call.user);
    if let Some(schema) = call.schema {
        s.push_str(&format!("\n\nRispondi SOLO con un oggetto JSON conforme a questo schema:\n{schema}"));
    }
    s
}

/// L'output strutturato, se c'è, altrimenti il campo di testo indicato.
fn structured_or(v: &Value, field: &str) -> String {
    match &v["structured_output"] {
        Value::Null => v[field].as_str().unwrap_or_default().trim().to_string(),
        so => so.to_string(),
    }
}

/// Toglie i blocchi `<think>…</think>` che alcuni modelli locali emettono.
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

/// Testo libero da una CLI locale: ripulito, senza ragionamenti, con una stima dei token.
fn plain_reply(stdout: &str) -> Reply {
    let text = strip_think(&text::clean(stdout));
    Reply { output_tokens: (text.len() / 4) as u64, text, ..Default::default() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn think_blocks_are_removed() {
        assert_eq!(strip_think("<think>hmm</think>ciao"), "ciao");
        assert_eq!(strip_think("a<think>x</think>b<think>y</think>c"), "abc");
    }

    #[test]
    fn structured_output_wins() {
        let v = json!({"result": "testo", "structured_output": {"verdict": "deny"}});
        assert_eq!(structured_or(&v, "result"), r#"{"verdict":"deny"}"#);
        let v = json!({"response": "ciao\n"});
        assert_eq!(structured_or(&v, "response"), "ciao");
    }

    #[test]
    fn errors_are_one_clean_line() {
        let o = Output { stdout: String::new(), stderr: "riga 1\n\x1b[31merrore finale\x1b[0m\n\n".into(), ok: false };
        assert_eq!(fail("x", &o).to_string(), "x: errore finale");
    }
}
