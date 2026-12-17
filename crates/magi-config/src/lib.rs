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
    /// Soglia di complessità oltre cui una domanda va a MELCHIOR.
    pub complexity_threshold: f32,
    /// Tempo massimo di attesa per una risposta da una CLI.
    pub timeout_secs: u64,
    pub nodes: Nodes,
    /// The model that runs on this machine (a backend, e.g. `ollama:gemma4:12b`).
    /// Wherever a list of backends says `local`, it means this one.
    pub local_model: Option<String>,
    /// Who assigns the roles of a mission.
    pub dispatcher: DispatcherConfig,
    /// What each model is good at: entries here replace the built-in ones.
    pub skills: BTreeMap<String, Skill>,
    /// Il supervisore: si sveglia solo quando scatta un allarme.
    pub seele: SeeleConfig,
    /// Le missioni: un nodo scrive in una copia del progetto, un altro rivede.
    pub mission: MissionConfig,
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

/// Who holds a role in a mission: a fixed node, or whoever is most competent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seat {
    Auto,
    Melchior,
    Balthasar,
    Casper,
}

/// How good a model is at each role, from 0 to 10, and what it is best at. A
/// guide for the dispatcher and the tie-break without one: opinions, not measures.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub plan: u8,
    pub code: u8,
    pub review: u8,
    #[serde(default)]
    pub good_at: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct DispatcherConfig {
    /// `false`: no model, the highest skill wins.
    pub enabled: bool,
    pub backends: Vec<String>,
    pub effort: String,
    pub timeout_secs: u64,
}

impl Default for DispatcherConfig {
    fn default() -> Self {
        DispatcherConfig {
            enabled: true,
            backends: ["local", "claude:haiku", "mock"].map(String::from).to_vec(),
            effort: "low".into(),
            timeout_secs: 60,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MissionConfig {
    /// Who designs, writes and supervises: `auto` gives each role to the most
    /// competent node for the request. Only claude and codex may write.
    pub planner: Seat,
    pub writer: Seat,
    pub reviewer: Seat,
    /// Plan before writing: always, never, or (unset) when the dispatcher thinks it helps.
    pub plan: Option<bool>,
    /// Giri scrittura → revisione al massimo (1 = nessuna correzione; massimo 5).
    pub rounds: u8,
    /// Sforzo di ragionamento per scrivere e rivedere.
    pub effort: String,
    /// Tempo massimo di ogni scrittura e di ogni revisione.
    pub timeout_secs: u64,
    /// Dove nascono le copie di lavoro (percorso assoluto). Predefinito:
    /// `$XDG_STATE_HOME/magi/missioni`, cioè `~/.local/state/magi/missioni`.
    pub dir: Option<PathBuf>,
}

impl Default for MissionConfig {
    fn default() -> Self {
        MissionConfig {
            planner: Seat::Auto,
            writer: Seat::Auto,
            reviewer: Seat::Auto,
            plan: None,
            rounds: 2,
            effort: "medium".into(),
            timeout_secs: 900,
            dir: None,
        }
    }
}

impl MissionConfig {
    /// La cartella delle copie di lavoro.
    pub fn dir(&self) -> Option<PathBuf> {
        if let Some(d) = &self.dir {
            return d.is_absolute().then(|| d.clone());
        }
        let state = std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
        Some(state.join("magi").join("missions"))
    }

    pub fn rounds(&self) -> u8 {
        self.rounds.clamp(1, 5)
    }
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
    /// Segreti in una domanda (se SEELE è locale risponde lui) o nel codice di una missione.
    Secrets,
    /// Una missione tocca file che eseguono codice da soli: CI, hook, script di build.
    AutoRun,
}

impl Trigger {
    pub const ALL: [Trigger; 8] = [
        Trigger::ApprovedRisky,
        Trigger::SplitVote,
        Trigger::OutsideProject,
        Trigger::RiskySuggestion,
        Trigger::Exfiltration,
        Trigger::Injection,
        Trigger::Secrets,
        Trigger::AutoRun,
    ];
}

impl Trigger {
    pub fn label(self) -> &'static str {
        match self {
            Trigger::ApprovedRisky => "risky command approved",
            Trigger::SplitVote => "split vote",
            Trigger::OutsideProject => "outside the project",
            Trigger::RiskySuggestion => "risky suggestion",
            Trigger::Exfiltration => "exfiltration",
            Trigger::Injection => "prompt injection",
            Trigger::Secrets => "secrets",
            Trigger::AutoRun => "files that run by themselves",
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

/// Starting points, to be corrected in `[skills]` with your own experience.
fn default_skill(key: &str, family: &str) -> Skill {
    let s = |plan, code, review, good_at: &str| Skill { plan, code, review, good_at: good_at.into() };
    match (key, family) {
        ("claude:haiku", _) => s(5, 6, 5, "small, quick edits"),
        (_, "claude") => s(9, 9, 8, "architecture, changes across many files, refactoring, clear explanations"),
        (_, "codex") => s(8, 8, 9, "finding bugs, algorithms, tests, scripts and systems code"),
        (_, "agy") => s(8, 7, 7, "web interfaces and visual design, reading very large codebases"),
        _ => s(4, 4, 4, ""),
    }
}

impl Default for SeeleConfig {
    fn default() -> Self {
        SeeleConfig {
            enabled: true,
            // Locale se c'è; altrimenti il modello predefinito più rapido tra le CLI.
            backends: ["local", "claude:haiku", "codex", "agy", "mock"].map(String::from).to_vec(),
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
            complexity_threshold: 0.6,
            timeout_secs: 180,
            nodes: Nodes::default(),
            local_model: None,
            dispatcher: DispatcherConfig::default(),
            skills: BTreeMap::new(),
            seele: SeeleConfig::default(),
            mission: MissionConfig::default(),
            security: SecurityConfig::default(),
            commands: BTreeMap::new(),
        }
    }
}

impl Config {
    /// A list of backends with `local` replaced by `local_model` (dropped if unset).
    pub fn expand(&self, backends: &[String]) -> Vec<String> {
        backends.iter().filter_map(|b| if b == "local" { self.local_model.clone() } else { Some(b.clone()) }).collect()
    }

    /// The skill of a model: `[skills]` first (`claude:opus`, then `claude`), then the built-in guess.
    pub fn skill(&self, key: &str, family: &str) -> Skill {
        self.skills.get(key).or_else(|| self.skills.get(family)).cloned().unwrap_or_else(|| default_skill(key, family))
    }

    /// Problemi che non impediscono di partire ma che l'utente deve vedere.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (owner, specs) in [
            ("MELCHIOR", &self.nodes.melchior.backends),
            ("BALTHASAR", &self.nodes.balthasar.backends),
            ("CASPER", &self.nodes.casper.backends),
            ("SEELE", &self.seele.backends),
            ("DISPATCHER", &self.dispatcher.backends),
        ] {
            out.extend(spec::problems(owner, &self.expand(specs), &self.commands));
        }
        for (name, cmd) in &self.commands {
            if let Some(p) = cmd.problem() {
                out.push(format!("[commands.{name}] ignored: {p}"));
            }
        }
        if !self.seele.enabled {
            out.push("SEELE is disabled: nobody supervises the council's decisions".into());
        } else if self.seele.on_unavailable == OnUnavailable::Allow {
            out.push("SEELE: on_unavailable = \"allow\": if it does not answer, decisions pass".into());
        }
        if !self.security.isolate_cli {
            out.push("isolate_cli = false: the CLIs read the project's hooks and instructions".into());
        }
        out.extend(self.mission_warnings());
        out
    }

    fn mission_warnings(&self) -> Vec<String> {
        let m = &self.mission;
        let mut out = Vec::new();
        if m.writer != Seat::Auto && m.writer == m.reviewer {
            out.push("[mission] the same node writes and reviews: the cross-check is worth less".into());
        }
        for (name, k) in &self.skills {
            if k.plan.max(k.code).max(k.review) > 10 {
                out.push(format!("[skills.\"{name}\"] scores go from 0 to 10"));
            }
        }
        if m.rounds != m.rounds() {
            out.push(format!("[mission] rounds = {}: using {}", m.rounds, m.rounds()));
        }
        if m.dir.as_ref().is_some_and(|d| !d.is_absolute()) {
            out.push("[mission] dir must be an absolute path: using the default".into());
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
    fn missions_assign_roles_by_default() {
        let m = MissionConfig::default();
        assert_eq!((m.planner, m.writer, m.reviewer, m.rounds()), (Seat::Auto, Seat::Auto, Seat::Auto, 2));
        let c = parse("[mission]\nwriter = \"casper\"\nreviewer = \"casper\"\nrounds = 9").unwrap();
        assert!(c.warnings().iter().any(|w| w.contains("writes and reviews")), "{:?}", c.warnings());
        assert_eq!(c.mission.rounds(), 5);
        assert!(parse("[mission]\nwriter = \"melchor\"").is_err(), "a typo in a name is an error");
        assert!(parse("[mission]\ndir = \"relative\"").unwrap().mission.dir().is_none());
    }

    #[test]
    fn one_setting_names_the_local_model() {
        let c = Config::default();
        assert_eq!(c.expand(&c.seele.backends)[0], "claude:haiku", "no local model yet: the next one");
        let c = parse("local_model = \"ollama:gemma4:12b\"").unwrap();
        assert_eq!(c.expand(&c.seele.backends)[0], "ollama:gemma4:12b");
        assert_eq!(c.expand(&c.dispatcher.backends)[0], "ollama:gemma4:12b");
        assert!(parse("local_model = \"olama:x\"").unwrap().warnings().len() >= 2, "a typo is reported");
    }

    #[test]
    fn skills_can_be_corrected() {
        let c = parse("[skills.codex]\nplan = 9\ncode = 10\nreview = 9").unwrap();
        assert_eq!(c.skill("codex", "codex").code, 10);
        assert_eq!(c.skill("claude:opus", "claude").code, 9, "the others keep the built-in guess");
        assert!(c.skill("claude:haiku", "claude").code < 9);
    }

    #[test]
    fn current_directory_is_never_a_candidate() {
        assert!(!candidates().iter().any(|p| p == &PathBuf::from("magi.toml")));
    }
}
