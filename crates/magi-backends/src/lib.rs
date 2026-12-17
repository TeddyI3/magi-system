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
//! Di norma un modello risponde e basta ([`Tools::None`]). Nelle missioni il
//! revisore legge i file della copia di lavoro ([`Tools::Read`]) e lo scrittore
//! li modifica ([`Tools::Edit`]): solo claude e codex, le CLI che restano nella
//! cartella (verificato; agy in modalità accept-edits scrive anche fuori).
//!
//! Per aggiungere una CLI: un file con `argv()` e `parse()` (funzioni pure,
//! testabili senza la CLI) e una voce in [`Backend`] e in [`spec::Spec`].

mod agy;
pub mod cage;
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
use std::sync::atomic::AtomicBool;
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
    /// Azioni che la CLI ha negato al modello (fuori dalla cartella, file di git…).
    pub denied: u32,
}

/// Dove gira la CLI.
#[derive(Debug, Clone, Copy)]
pub enum Workdir<'a> {
    /// Una cartella vuota e privata: niente hook, CLAUDE.md o AGENTS.md del progetto.
    Isolated,
    /// La cartella del progetto (`[security] isolate_cli = false`).
    Project(&'a Path),
}

/// L'inizio dell'errore quando il fornitore ferma la richiesta per il suo contenuto.
const REFUSED: &str = "request stopped by the model's safety filters";

/// L'errore viene dai filtri di sicurezza del fornitore (spesso un falso
/// positivo)? Non è un guasto: ripetere la stessa richiesta non serve. magi non
/// la gira da sé a un altro modello: lo dice all'utente, che decide.
pub fn refused(error: &str) -> bool {
    error.contains(REFUSED)
}

/// Cosa il modello può fare oltre a rispondere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tools {
    /// Nessuno strumento: risponde e basta (consiglio, SEELE, domande).
    #[default]
    None,
    /// Legge i file della cartella di lavoro, senza scrivere (il revisore di una missione).
    Read,
    /// Legge e modifica solo i file della cartella di lavoro, senza rete (lo scrittore).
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
    /// Se diventa vero, la CLI viene fermata.
    pub cancel: Option<&'a AtomicBool>,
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

    /// Sa modificare file restando nella cartella di lavoro? claude in modalità
    /// ristretta e codex nella sua sandbox sì (verificato); agy scrive anche
    /// fuori, ollama e le CLI personalizzate non hanno strumenti.
    pub fn can_edit(&self) -> bool {
        matches!(self, Backend::Claude { .. } | Backend::Codex { .. })
    }

    /// Legge da sé i file della cartella di lavoro (altrimenti vede solo il prompt)?
    pub fn reads_files(&self) -> bool {
        matches!(self, Backend::Claude { .. } | Backend::Codex { .. } | Backend::Agy { .. })
    }

    /// La famiglia del modello: due nodi della stessa famiglia sbagliano in modo simile.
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
            Backend::Claude { model: Some(m) }
            | Backend::Codex { model: Some(m) }
            | Backend::Agy { model: Some(m) } => {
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
        let dir = PrivateDir::new()?;
        let cwd = match call.workdir {
            Workdir::Isolated => dir.path(),
            Workdir::Project(p) => p,
        };
        let reply = match self {
            Backend::Claude { model } => claude::complete(model.as_deref(), call, cwd),
            Backend::Codex { model } => codex::complete(model.as_deref(), call, cwd, &dir),
            Backend::Agy { model } => agy::complete(model.as_deref(), call, cwd, &dir),
            Backend::Ollama { model } => ollama::complete(model, call, cwd),
            Backend::Cmd { spec, .. } => custom::complete(spec, call, cwd),
            Backend::Mock => unreachable!(),
        }?;
        check_not_empty(self, call.tools, reply)
    }
}

// ── aiuti comuni agli adattatori ──────────────────────────────────────────

/// Una risposta senza testo è un errore, non un silenzio. Lo scrittore di una
/// missione fa eccezione: contano i file che ha cambiato, non il riepilogo.
fn check_not_empty(backend: &Backend, tools: Tools, reply: Reply) -> Result<Reply> {
    if reply.text.trim().is_empty() && tools != Tools::Edit {
        bail!("{}: empty reply", backend.label());
    }
    Ok(reply)
}

fn strings<const N: usize>(items: [&str; N]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

/// L'errore più utile: l'ultima riga non vuota di stderr (o di stdout), ripulita.
fn fail(prog: &str, o: &Output) -> anyhow::Error {
    let msg = if o.stderr.trim().is_empty() { &o.stdout } else { &o.stderr };
    let cleaned = text::clean(msg);
    let last = cleaned.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("error");
    anyhow!("{prog}: {}", text::one_line(last, 300))
}

/// Per le CLI senza prompt di sistema: tutto in un solo testo.
fn merged(call: &Call) -> String {
    let mut s = format!("{}\n\n{}", call.system, call.user);
    if let Some(schema) = call.schema {
        s.push_str(&format!("\n\nReply ONLY with a JSON object that matches this schema:\n{schema}"));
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

    #[test]
    fn silence_is_an_error_except_for_the_writer() {
        let agy = Backend::Agy { model: None };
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
        let refused = Backend::Agy { model: None }.complete(&call).unwrap_err().to_string();
        assert!(refused.contains("cannot edit files"), "{refused}");
        assert!(Backend::Ollama { model: "qwen3:14b".into() }.complete(&call).is_err());
        let isolated = Call { workdir: Workdir::Isolated, ..call };
        let err = Backend::Claude { model: None }.complete(&isolated).unwrap_err().to_string();
        assert!(err.contains("without a working folder"), "{err}");
    }
}
