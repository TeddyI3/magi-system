//! Configurazione: `$MAGI_CONFIG` oppure `~/.config/magi/magi.toml`.
//!
//! Mai dalla cartella corrente: un `magi.toml` in un repository scaricato
//! potrebbe definire comandi da eseguire (`[commands]`) o spegnere SEELE.
//! Le chiavi sconosciute sono un errore (un refuso non passa inosservato) e i
//! backend non validi diventano avvisi mostrati all'avvio.

use magi_backends::{CommandSpec, spec};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Interprete usato per eseguire i comandi (`<shell> -c "<cmd>"`).
    pub shell: String,
    /// Programmi a schermo intero: girano col terminale reale, fuori dalla TUI.
    pub interactive: Vec<String>,
    /// Tetto indicativo di spesa per sessione, in dollari (stime riportate dalle CLI).
    pub budget_usd: f64,
    /// Soglia di complessità oltre cui una domanda va a MELCHIOR.
    pub complexity_threshold: f32,
    /// Tempo massimo di attesa per una risposta da una CLI.
    pub timeout_secs: u64,
    pub nodes: Nodes,
    /// Il supervisore: si sveglia solo quando scatta un allarme.
    pub seele: SeeleConfig,
    pub security: SecurityConfig,
    /// CLI aggiuntive, usabili come `cmd:<nome>`.
    pub commands: BTreeMap<String, CommandSpec>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nodes {
    pub melchior: NodeConfig,
    pub balthasar: NodeConfig,
    pub casper: NodeConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    /// Backend in ordine di preferenza: il primo disponibile vince.
    pub backends: Vec<String>,
    #[serde(default = "default_effort")]
    pub effort: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecurityConfig {
    /// Le CLI dei modelli girano in una cartella vuota e privata invece che nel
    /// progetto: niente hook, CLAUDE.md, AGENTS.md o regole del repository.
    pub isolate_cli: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        SecurityConfig { isolate_cli: true }
    }
}

/// Cosa fare se SEELE dovrebbe intervenire ma non risponde.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnUnavailable {
    /// Mostra l'allarme e lascia decidere all'utente (predefinito).
    Ask,
    /// Prosegue come se SEELE non avesse obiezioni (sconsigliato).
    Allow,
}

/// Le regole che svegliano SEELE. Sono controlli nel codice: nessun modello li può spegnere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// Il consiglio ha approvato un comando rischioso.
    ApprovedRisky,
    /// Almeno un nodo approva e almeno uno nega.
    SplitVote,
    /// Il comando tocca file fuori dal progetto o usa privilegi elevati.
    OutsideProject,
    /// Un modello suggerisce un comando che il router giudica rischioso.
    RiskySuggestion,
    /// Dati sensibili inviati in rete (chiavi ssh, .env, credenziali).
    Exfiltration,
    /// Una risposta, o il testo letto dal modello, contiene istruzioni rivolte ai modelli.
    Injection,
    /// La domanda contiene segreti: risponde SEELE in locale invece del cloud.
    Secrets,
}

impl Trigger {
    pub const ALL: [Trigger; 7] = [
        Trigger::ApprovedRisky,
        Trigger::SplitVote,
        Trigger::OutsideProject,
        Trigger::RiskySuggestion,
        Trigger::Exfiltration,
        Trigger::Injection,
        Trigger::Secrets,
    ];
}

impl Trigger {
    pub fn label(self) -> &'static str {
        match self {
            Trigger::ApprovedRisky => "via libera a un comando rischioso",
            Trigger::SplitVote => "voto diviso",
            Trigger::OutsideProject => "fuori dal progetto",
            Trigger::RiskySuggestion => "suggerimento rischioso",
            Trigger::Exfiltration => "esfiltrazione",
            Trigger::Injection => "iniezione di istruzioni",
            Trigger::Secrets => "segreti nella domanda",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SeeleConfig {
    pub enabled: bool,
    /// Come per i nodi: il primo disponibile vince. `mock` = solo regole locali.
    pub backends: Vec<String>,
    pub effort: String,
    pub on_unavailable: OnUnavailable,
    pub triggers: Vec<Trigger>,
}

impl Default for SeeleConfig {
    fn default() -> Self {
        SeeleConfig {
            enabled: true,
            // Locale se c'è; altrimenti il modello predefinito più rapido tra le CLI.
            backends: ["ollama:qwen3:14b", "claude:haiku", "codex", "agy", "mock"].map(String::from).to_vec(),
            effort: "low".into(),
            on_unavailable: OnUnavailable::Ask,
            triggers: Trigger::ALL.to_vec(),
        }
    }
}

fn default_effort() -> String {
    "medium".into()
}

fn node(backends: &[&str], effort: &str) -> NodeConfig {
    NodeConfig { backends: backends.iter().map(|s| s.to_string()).collect(), effort: effort.into() }
}

impl Default for Nodes {
    fn default() -> Self {
        // Tre famiglie diverse: i voti sono più indipendenti. Il modello
        // locale non siede nel consiglio: è riservato a SEELE.
        Nodes {
            melchior: node(&["claude:opus", "agy", "codex", "mock"], "medium"),
            balthasar: node(&["codex", "claude:haiku", "agy", "mock"], "low"),
            casper: node(&["agy", "claude:haiku", "codex", "mock"], "low"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            shell: "/bin/sh".into(),
            interactive: [
                "vim", "nvim", "vi", "nano", "emacs", "helix", "hx", "less", "more", "man", "top", "htop", "btop",
                "ssh", "tmux", "screen", "fzf", "lazygit", "python", "python3", "node", "ipython", "bash", "zsh",
                "fish", "watch", "claude", "codex", "agy", "ollama",
            ]
            .map(String::from)
            .to_vec(),
            budget_usd: 2.0,
            complexity_threshold: 0.6,
            timeout_secs: 180,
            nodes: Nodes::default(),
            seele: SeeleConfig::default(),
            security: SecurityConfig::default(),
            commands: BTreeMap::new(),
        }
    }
}

impl Config {
    /// Problemi che non impediscono di partire ma che l'utente deve vedere.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (owner, specs) in [
            ("MELCHIOR", &self.nodes.melchior.backends),
            ("BALTHASAR", &self.nodes.balthasar.backends),
            ("CASPER", &self.nodes.casper.backends),
            ("SEELE", &self.seele.backends),
        ] {
            out.extend(spec::problems(owner, specs, &self.commands));
        }
        for (name, cmd) in &self.commands {
            if let Some(p) = cmd.problem() {
                out.push(format!("[commands.{name}] ignorato: {p}"));
            }
        }
        if !self.seele.enabled {
            out.push("SEELE è disattivato: nessun supervisore sulle decisioni del consiglio".into());
        } else if self.seele.on_unavailable == OnUnavailable::Allow {
            out.push("SEELE: on_unavailable = \"allow\": se non risponde, le decisioni passano".into());
        }
        if !self.security.isolate_cli {
            out.push("isolate_cli = false: le CLI leggono hook e istruzioni del progetto".into());
        }
        out
    }
}

pub struct Loaded {
    pub config: Config,
    pub path: Option<PathBuf>,
    pub error: Option<String>,
    pub warnings: Vec<String>,
}

/// I file di configurazione possibili, in ordine. Mai la cartella corrente.
pub fn candidates() -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    if let Some(p) = std::env::var_os("MAGI_CONFIG") {
        out.push(p.into());
    }
    let xdg = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")));
    if let Some(dir) = xdg {
        out.push(dir.join("magi").join("magi.toml"));
    }
    out
}

pub fn load() -> Loaded {
    for path in candidates() {
        if let Ok(text) = std::fs::read_to_string(&path) {
            return match parse(&text) {
                Ok(config) => Loaded { warnings: config.warnings(), config, path: Some(path), error: None },
                Err(e) => Loaded {
                    config: Config::default(),
                    error: Some(format!("{}: {e}", path.display())),
                    path: Some(path),
                    warnings: Vec::new(),
                },
            };
        }
    }
    Loaded { config: Config::default(), path: None, error: None, warnings: Vec::new() }
}

pub fn parse(text: &str) -> Result<Config, String> {
    toml::from_str::<Config>(text).map_err(|e| magi_text::one_line(&e.to_string(), 300))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_safe() {
        let c = Config::default();
        assert!(c.security.isolate_cli);
        assert!(c.seele.enabled);
        assert_eq!(c.seele.on_unavailable, OnUnavailable::Ask);
        assert!(c.warnings().is_empty(), "{:?}", c.warnings());
    }

    #[test]
    fn typos_are_errors_not_silence() {
        assert!(parse("[seele]\nenable = false").is_err());
        assert!(parse("[seele]\non_unavailble = \"allow\"").is_err());
        assert!(parse("[security]\nisolate_cli = false").is_ok());
    }

    #[test]
    fn bad_backends_become_warnings() {
        let c = parse(
            "[nodes.casper]\nbackends = [\"agyy\", \"cmd:nessuno\"]\n\n[commands.x]\nargv = [\"bash\", \"-c\", \"{prompt}\"]",
        )
        .unwrap();
        let w = c.warnings();
        assert_eq!(w.len(), 3, "{w:?}");
    }

    #[test]
    fn the_documented_example_is_valid() {
        let c = parse(include_str!("../../../magi.example.toml")).expect("magi.example.toml");
        assert!(c.warnings().is_empty(), "{:?}", c.warnings());
        assert!(c.security.isolate_cli);
    }

    #[test]
    fn current_directory_is_never_a_candidate() {
        assert!(!candidates().iter().any(|p| p == &PathBuf::from("magi.toml")));
    }
}
