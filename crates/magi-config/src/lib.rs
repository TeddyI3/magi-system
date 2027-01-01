//! Configuration: `$MAGI_CONFIG` or `~/.config/magi/magi.toml`.
//!
//! Never from the current folder: a `magi.toml` in a downloaded repository could
//! define commands to run (`[commands]`) or switch SEELE off. Unknown keys are an
//! error (a typo does not go unnoticed) and invalid backends become warnings shown
//! at startup.

use magi_backends::{Backend, CommandSpec, Wishes, spec};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Whether the council is made of every CLI there is, or of Claude alone.
    pub mode: Mode,
    /// Interpreter used to run the commands (`<shell> -c "<cmd>"`).
    pub shell: String,
    /// Full-screen programs: they run with the real terminal, outside the TUI.
    pub interactive: Vec<String>,
    /// Counts no more: Metatron says how hard a question is. Still read, so that an old
    /// file is not an error.
    #[serde(rename = "complexity_threshold")]
    pub old_threshold: Option<f32>,
    /// Longest wait for a reply from a CLI.
    pub timeout_secs: u64,
    pub nodes: Nodes,
    /// The model that runs on this machine (a backend, e.g. `ollama:gemma4:12b`).
    /// Wherever a list of backends says `local`, it means this one, unless the section
    /// names its own (`[seele] local_model`, `[metatron] local_model`).
    pub local_model: Option<String>,
    /// How long an ollama model reasons as SEELE or as Metatron: `off`, `low`,
    /// `medium`, `high`. The clouds keep the effort of their own sections.
    pub local_effort: String,
    /// Who assigns the archangels of a mission (`[dispatcher]` is its old name).
    #[serde(alias = "dispatcher")]
    pub metatron: MetatronConfig,
    /// What each model is good at: entries here replace the built-in ones.
    pub skills: BTreeMap<String, Skill>,
    /// The supervisor: it wakes only when an alarm fires.
    pub seele: SeeleConfig,
    /// Missions: planned, written in a copy of the project, reviewed.
    pub mission: MissionConfig,
    /// What is remembered between one mission and the next.
    pub memory: MemoryConfig,
    /// The archangels: the agents that carry out a mission.
    pub angels: AngelsConfig,
    pub security: SecurityConfig,
    /// Extra CLIs, usable as `cmd:<name>`.
    pub commands: BTreeMap<String, CommandSpec>,
}

/// Which CLIs magi works with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    /// Each list of backends as it is: a CLI that is missing or not signed in gives its place
    /// to the next one, which in the usual lists is Claude.
    #[default]
    Auto,
    /// Claude Code alone, whatever else is installed: opus, sonnet and haiku in the council.
    /// Only a local model may still stand beside it.
    Claude,
    /// The local model alone (`local_model`), in every seat: nothing leaves this machine.
    Local,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Nodes {
    pub melchior: NodeConfig,
    pub balthasar: NodeConfig,
    pub casper: NodeConfig,
}

/// The archangels: one trade each, the same for every model. A node supplies the
/// model behind them, so "MELCHIOR's Michael" and "BALTHASAR's Michael" do the same job.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Angel {
    /// Explores the project and gathers what the others need to know.
    Uriel,
    /// Designs the solution and splits the work.
    Gabriel,
    /// Writes the code.
    Michael,
    /// Fixes what the tests and the reviews found.
    Raphael,
    /// Writes the missing tests and runs them.
    Remiel,
    /// Reviews the work of the others.
    Raguel,
}

impl Angel {
    /// In the order in which they work (Raphael comes back after a review).
    pub const ALL: [Angel; 6] =
        [Angel::Uriel, Angel::Gabriel, Angel::Michael, Angel::Raphael, Angel::Remiel, Angel::Raguel];

    pub fn name(self) -> &'static str {
        match self {
            Angel::Uriel => "URIEL",
            Angel::Gabriel => "GABRIEL",
            Angel::Michael => "MICHAEL",
            Angel::Raphael => "RAPHAEL",
            Angel::Remiel => "REMIEL",
            Angel::Raguel => "RAGUEL",
        }
    }

    /// The name in the configuration and in Metatron's JSON.
    pub fn key(self) -> &'static str {
        match self {
            Angel::Uriel => "uriel",
            Angel::Gabriel => "gabriel",
            Angel::Michael => "michael",
            Angel::Raphael => "raphael",
            Angel::Remiel => "remiel",
            Angel::Raguel => "raguel",
        }
    }

    pub fn kana(self) -> &'static str {
        match self {
            Angel::Uriel => "ウリエル",
            Angel::Gabriel => "ガブリエル",
            Angel::Michael => "ミカエル",
            Angel::Raphael => "ラファエル",
            Angel::Remiel => "レミエル",
            Angel::Raguel => "ラグエル",
        }
    }

    /// What it does, in the third person.
    pub fn trade(self) -> &'static str {
        match self {
            Angel::Uriel => "explores",
            Angel::Gabriel => "plans",
            Angel::Michael => "writes",
            Angel::Raphael => "fixes",
            Angel::Remiel => "tests",
            Angel::Raguel => "reviews",
        }
    }

    /// What it is doing while it works.
    pub fn doing(self) -> &'static str {
        match self {
            Angel::Uriel => "exploring",
            Angel::Gabriel => "planning",
            Angel::Michael => "writing",
            Angel::Raphael => "fixing",
            Angel::Remiel => "testing",
            Angel::Raguel => "reviewing",
        }
    }

    /// Does it change the files of the copy?
    pub fn writes(self) -> bool {
        matches!(self, Angel::Michael | Angel::Raphael | Angel::Remiel)
    }
}

/// How a node plays one archangel, when it is not with its usual model.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AngelModel {
    /// Another model of the same CLI (e.g. `claude:haiku` for quick exploration).
    pub backend: Option<String>,
    pub effort: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct AngelsConfig {
    /// Which node supplies each archangel: `auto` gives it to the most competent one
    /// for the request. Only claude and codex may write (Michael, Raphael, Remiel).
    pub uriel: Seat,
    pub gabriel: Seat,
    pub michael: Seat,
    pub raphael: Seat,
    pub remiel: Seat,
    pub raguel: Seat,
    /// Agents at work at the same moment, at most (1–6). Only one of them writes.
    pub at_once: u8,
    /// Uriels on a large request, each looking at something else (0–3).
    pub scouts: u8,
    /// Raguels on a large request, from different models (1–2).
    pub reviewers: u8,
    /// Raguels on a large audit, each from another model with its own focus (1–3).
    pub auditors: u8,
    /// Parts into which Gabriel may split a large request (1–6).
    pub parts: u8,
    /// Whether Remiel writes and runs tests.
    pub tests: bool,
}

impl Default for AngelsConfig {
    fn default() -> Self {
        AngelsConfig {
            uriel: Seat::Auto,
            gabriel: Seat::Auto,
            michael: Seat::Auto,
            raphael: Seat::Auto,
            remiel: Seat::Auto,
            raguel: Seat::Auto,
            at_once: 3,
            scouts: 2,
            reviewers: 2,
            auditors: 3,
            parts: 3,
            tests: true,
        }
    }
}

impl AngelsConfig {
    pub fn seat(&self, angel: Angel) -> Seat {
        match angel {
            Angel::Uriel => self.uriel,
            Angel::Gabriel => self.gabriel,
            Angel::Michael => self.michael,
            Angel::Raphael => self.raphael,
            Angel::Remiel => self.remiel,
            Angel::Raguel => self.raguel,
        }
    }

    /// The same settings with every number inside its limits.
    pub fn bounded(&self) -> AngelsConfig {
        AngelsConfig {
            at_once: self.at_once.clamp(1, 6),
            scouts: self.scouts.min(3),
            reviewers: self.reviewers.clamp(1, 2),
            auditors: self.auditors.clamp(1, 3),
            parts: self.parts.clamp(1, 6),
            ..self.clone()
        }
    }
}

/// Who supplies an archangel: a fixed node, or whoever is most competent.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Seat {
    Auto,
    Melchior,
    Balthasar,
    Casper,
}

/// How good a model is at each trade, from 0 to 10, and the kinds of request it is best
/// at. METATRON's analysis starts from here: what the plans have left and the rules
/// about who may do what come on top.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Skill {
    pub plan: u8,
    pub code: u8,
    pub review: u8,
    /// Reading a project it does not know. Unset: as good as it plans.
    #[serde(default)]
    pub explore: Option<u8>,
    /// Writing tests. Unset: as good as it codes.
    #[serde(default)]
    pub test: Option<u8>,
    /// Looking for vulnerabilities in a whole project, and whether it accepts to. Unset: as
    /// good as it reviews.
    #[serde(default)]
    pub audit: Option<u8>,
    /// Kinds of request (`dev`, `fix`, `sec`…) it handles better than its scores say:
    /// one point more at every trade.
    #[serde(default)]
    pub kinds: Vec<String>,
    /// In words, for whoever reads the analysis.
    #[serde(default)]
    pub good_at: String,
}

impl Skill {
    pub fn at(&self, angel: Angel) -> u8 {
        match angel {
            Angel::Uriel => self.explore.unwrap_or(self.plan),
            Angel::Gabriel => self.plan,
            Angel::Michael | Angel::Raphael => self.code,
            Angel::Remiel => self.test.unwrap_or(self.code),
            Angel::Raguel => self.review,
        }
    }

    /// For the Raguels of an audit.
    pub fn at_audits(&self) -> u8 {
        self.audit.unwrap_or(self.review)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MetatronConfig {
    /// `false`: no model, the highest skill wins.
    pub enabled: bool,
    pub backends: Vec<String>,
    /// What `local` means in `backends` for Metatron alone; unset: the global `local_model`.
    /// Its job is light: a small model is enough.
    pub local_model: Option<String>,
    pub effort: String,
    pub timeout_secs: u64,
    /// Ask claude, codex and agy how much of your plans is left before giving out the
    /// archangels (their own commands: no model is called).
    pub quota: bool,
}

impl Default for MetatronConfig {
    fn default() -> Self {
        MetatronConfig {
            enabled: true,
            backends: ["local", "claude:haiku", "mock"].map(String::from).to_vec(),
            local_model: None,
            effort: "low".into(),
            timeout_secs: 60,
            quota: true,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MissionConfig {
    /// A plan apart, before writing: always, never, or (unset) only for a large request.
    pub plan: Option<bool>,
    /// Writing → review rounds at most (1 = no fixes; 5 at most).
    pub rounds: u8,
    /// Reasoning effort of the archangels: `auto` follows how hard METATRON finds the request;
    /// a level is the same for every request (Uriel explores with a low one).
    pub effort: String,
    /// Longest wait for each agent (Uriel has a shorter one, whoever writes three times this).
    pub timeout_secs: u64,
    /// May the archangels ask the user? Otherwise what they would do is taken, and told.
    pub questions: bool,
    /// Where the working copies are made (absolute path). Default:
    /// `$XDG_STATE_HOME/magi/missions`, that is `~/.local/state/magi/missions`.
    pub dir: Option<PathBuf>,
}

impl Default for MissionConfig {
    fn default() -> Self {
        MissionConfig { plan: None, rounds: 2, effort: "auto".into(), timeout_secs: 900, questions: true, dir: None }
    }
}

/// What magi remembers from one mission to the next: notes in each project, and the user's own.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MemoryConfig {
    /// `false`: no note goes along with a request, and no mission proposes one.
    pub enabled: bool,
    /// The user's own notes, for every project (absolute path; a folder of an Obsidian vault will
    /// do). Default: `notes`, next to the configuration: `~/.config/magi/notes`.
    pub dir: Option<PathBuf>,
    /// Characters of notes that go along with a request, for the project's and for the user's own:
    /// beyond that only those that concern it do.
    pub chars: usize,
}

impl Default for MemoryConfig {
    fn default() -> Self {
        MemoryConfig { enabled: true, dir: None, chars: 6_000 }
    }
}

impl MemoryConfig {
    /// The folder of the user's own notes.
    pub fn dir(&self) -> Option<PathBuf> {
        match self.dir.as_ref().filter(|d| d.is_absolute()) {
            Some(d) => Some(d.clone()),
            None => Some(config_dir()?.join("notes")),
        }
    }

    pub fn chars(&self) -> usize {
        self.chars.clamp(500, 20_000)
    }
}

/// `$XDG_CONFIG_HOME/magi`, or `~/.config/magi`.
pub fn config_dir() -> Option<PathBuf> {
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(config.join("magi"))
}

/// `$XDG_STATE_HOME/magi`, or `~/.local/state/magi`.
pub fn state_dir() -> Option<PathBuf> {
    let state = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(state.join("magi"))
}

impl MissionConfig {
    /// The folder of the working copies.
    pub fn dir(&self) -> Option<PathBuf> {
        if let Some(d) = &self.dir {
            return d.is_absolute().then(|| d.clone());
        }
        Some(state_dir()?.join("missions"))
    }

    /// The folder of the archive: every mission, once it is over. Next to the copies
    /// when `dir` is set, so a test or a second setup keeps its own.
    pub fn archive_dir(&self) -> Option<PathBuf> {
        match &self.dir {
            Some(d) => d.is_absolute().then(|| d.join("archive")),
            None => Some(state_dir()?.join("archive")),
        }
    }

    pub fn rounds(&self) -> u8 {
        self.rounds.clamp(1, 5)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NodeConfig {
    /// Backends in order of preference: the first one available wins.
    pub backends: Vec<String>,
    #[serde(default = "default_effort")]
    pub effort: String,
    /// The archangels this node plays with another model than its usual one.
    #[serde(default)]
    pub angels: BTreeMap<Angel, AngelModel>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SecurityConfig {
    /// The models' CLIs run in an empty private folder instead of the project: no
    /// hooks, CLAUDE.md, AGENTS.md or rules from the repository.
    pub isolate_cli: bool,
    /// agy and the tests of a mission in a bubblewrap cage (Linux only). Without it they act on
    /// the system as any other CLI does.
    pub cage: bool,
}

impl Default for SecurityConfig {
    fn default() -> Self {
        SecurityConfig { isolate_cli: true, cage: false }
    }
}

/// What to do if SEELE should step in but does not answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnUnavailable {
    /// Shows the alarm and lets the user decide (default).
    Ask,
    /// Goes on as if SEELE had no objection (not recommended).
    Allow,
}

/// The rules that wake SEELE. They are checks in the code: no model can switch them off.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trigger {
    /// The council approved a risky command.
    ApprovedRisky,
    /// At least one node approves and at least one denies.
    SplitVote,
    /// The command touches files outside the project or uses elevated privileges.
    OutsideProject,
    /// A model suggests a command that the router judges risky.
    RiskySuggestion,
    /// Sensitive data sent over the network (ssh keys, .env, credentials).
    Exfiltration,
    /// An answer, or the text the model read, contains instructions aimed at models.
    Injection,
    /// Secrets in a question (a local SEELE answers it) or in the code of a mission.
    Secrets,
    /// A mission touches files that run code by themselves: CI, hooks, build scripts.
    AutoRun,
    /// A mission on magi itself changes the files that guard the user: SEELE, the cages, the
    /// judgement of commands. Always vetoed: no model decides on its own guards.
    OwnRules,
    /// Something went wrong, whatever it is: an agent or a node that failed, tests that
    /// fail or did not run, work left out, a review that still asks for changes at the end.
    Trouble,
    /// Every mission, even when no other rule fires: the rules only see what they know
    /// (a token sent out through DNS, a test that deletes the home folder). Not with
    /// rules alone (`mock`): they would have nothing to add.
    EveryMission,
}

impl Trigger {
    pub const ALL: [Trigger; 11] = [
        Trigger::ApprovedRisky,
        Trigger::SplitVote,
        Trigger::OutsideProject,
        Trigger::RiskySuggestion,
        Trigger::Exfiltration,
        Trigger::Injection,
        Trigger::Secrets,
        Trigger::AutoRun,
        Trigger::OwnRules,
        Trigger::Trouble,
        Trigger::EveryMission,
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
            Trigger::OwnRules => "magi's own guards",
            Trigger::Trouble => "trouble",
            Trigger::EveryMission => "every mission",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SeeleConfig {
    pub enabled: bool,
    /// As for the nodes: the first one available wins. `mock` = local rules only.
    pub backends: Vec<String>,
    /// What `local` means in `backends` for SEELE alone; unset: the global `local_model`.
    pub local_model: Option<String>,
    pub effort: String,
    pub on_unavailable: OnUnavailable,
    pub triggers: Vec<Trigger>,
    /// SEELE also helps the user who decides: a safer command for a vote or an answer; in a vetoed
    /// mission a correction of the copy (only a local model writes there) or what to change.
    pub help: bool,
    /// Allow local SEELE to take over CLI failures and explicit provider refusals.
    pub stand_in: bool,
    /// How many characters of prompt the local model reads when it stands in (its
    /// context, `num_ctx`, holds the reply too: about 36,000 for 16,384 tokens).
    pub stand_in_chars: usize,
}

/// Starting points, from the public comparisons of December 2026 (docs/SKILLS.md), to be
/// corrected in `[skills]` with your own experience.
fn default_skill(key: &str, family: &str) -> Skill {
    let s = |[plan, code, review, explore, test, audit]: [u8; 6], kinds: &[&str], good_at: &str| Skill {
        plan,
        code,
        review,
        explore: Some(explore),
        test: Some(test),
        audit: Some(audit),
        kinds: kinds.iter().map(|k| k.to_string()).collect(),
        good_at: good_at.into(),
    };
    match (key, family) {
        ("claude:sonnet", _) => s([7, 8, 8, 8, 8, 8], &["dev", "tst"], "everyday code, tests and reviews"),
        ("claude:haiku", _) => s([5, 6, 5, 7, 5, 5], &[], "small, quick edits"),
        (_, "claude") => s(
            [9, 9, 8, 8, 8, 9],
            &["dev", "ref", "dsn", "doc", "wri", "pln"],
            "designing and writing: hard new code, changes across many files, clear explanations",
        ),
        (_, "codex") => s(
            // It declines most security audits, also of the user's own project.
            [7, 8, 9, 7, 9, 4],
            &["fix", "prf", "tst", "aud", "int", "sec", "cfg", "ops", "aut"],
            "finding bugs, tests, scripts and systems work in a terminal",
        ),
        (_, "agy") => s(
            [8, 7, 7, 9, 6, 7],
            &["res", "lrn", "rev"],
            "reading and explaining a project it does not know, with few invented facts",
        ),
        _ => s([4; 6], &[], ""),
    }
}

impl Default for SeeleConfig {
    fn default() -> Self {
        SeeleConfig {
            enabled: true,
            // Local if there is one; otherwise the fastest default model among the CLIs.
            backends: ["local", "claude:haiku", "codex", "agy", "mock"].map(String::from).to_vec(),
            local_model: None,
            effort: "low".into(),
            on_unavailable: OnUnavailable::Ask,
            triggers: Trigger::ALL.to_vec(),
            help: true,
            stand_in: true,
            stand_in_chars: 36_000,
        }
    }
}

fn default_effort() -> String {
    "medium".into()
}

fn node(backends: &[&str], effort: &str) -> NodeConfig {
    NodeConfig {
        backends: backends.iter().map(|s| s.to_string()).collect(),
        effort: effort.into(),
        angels: BTreeMap::new(),
    }
}

impl Default for Nodes {
    fn default() -> Self {
        // Three different families: the votes are more independent. The local model does
        // not sit on the council: it is reserved for SEELE and Metatron.
        // MELCHIOR explores with a quick model: reading files does not need the best one.
        let mut melchior = node(&["claude:opus", "agy", "codex", "mock"], "medium");
        let quick = AngelModel { backend: Some("claude:haiku".into()), effort: None };
        melchior.angels.insert(Angel::Uriel, quick);
        Nodes {
            melchior,
            balthasar: node(&["codex", "claude:sonnet", "agy", "mock"], "low"),
            casper: node(&["agy", "claude:haiku", "codex", "mock"], "low"),
        }
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            mode: Mode::Auto,
            shell: "/bin/sh".into(),
            interactive: [
                "vim", "nvim", "vi", "nano", "emacs", "helix", "hx", "less", "more", "man", "top", "htop", "btop",
                "ssh", "tmux", "screen", "fzf", "lazygit", "python", "python3", "node", "ipython", "bash", "zsh",
                "fish", "watch", "claude", "codex", "agy", "ollama",
            ]
            .map(String::from)
            .to_vec(),
            old_threshold: None,
            timeout_secs: 180,
            nodes: Nodes::default(),
            local_model: None,
            // Tried on gemma4:12b (`local_trial`): with reasoning it is slower and talks itself into passing.
            local_effort: "off".into(),
            metatron: MetatronConfig::default(),
            skills: BTreeMap::new(),
            seele: SeeleConfig::default(),
            mission: MissionConfig::default(),
            memory: MemoryConfig::default(),
            angels: AngelsConfig::default(),
            security: SecurityConfig::default(),
            commands: BTreeMap::new(),
        }
    }
}

impl Config {
    /// In [`Mode::Claude`] every list of backends becomes Claude's. Efforts, seats and the
    /// models of single archangels stay as the user set them.
    pub fn settled(mut self) -> Config {
        let only = |models: &[&str]| models.iter().map(|m| m.to_string()).collect::<Vec<_>>();
        if self.mode == Mode::Local {
            let n = &mut self.nodes;
            for seat in [&mut n.melchior, &mut n.balthasar, &mut n.casper] {
                seat.backends = only(&["local", "mock"]);
                // Another model of a cloud's CLI would leave the machine.
                seat.angels.clear();
            }
            self.seele.backends = only(&["local", "mock"]);
            self.metatron.backends = only(&["local", "mock"]);
        }
        if self.mode == Mode::Claude {
            self.nodes.melchior.backends = only(&["claude:opus", "mock"]);
            self.nodes.balthasar.backends = only(&["claude:sonnet", "mock"]);
            self.nodes.casper.backends = only(&["claude:haiku", "mock"]);
            self.seele.backends = only(&["local", "claude:haiku", "mock"]);
            self.metatron.backends = only(&["local", "claude:haiku", "mock"]);
        }
        self
    }

    /// What to look for on this machine.
    pub fn wishes(&self) -> Wishes {
        let n = &self.nodes;
        let lists = [
            self.expand(&n.melchior.backends),
            self.expand(&n.balthasar.backends),
            self.expand(&n.casper.backends),
            self.seele_backends(),
            self.metatron_backends(),
        ];
        let mut used: Vec<String> =
            lists.iter().flatten().filter_map(|b| b.split(':').next()).map(String::from).collect();
        used.sort();
        used.dedup();
        Wishes { cage: self.security.cage, used, state: state_dir() }
    }

    /// A list of backends with `local` replaced by `local_model` (dropped if unset).
    pub fn expand(&self, backends: &[String]) -> Vec<String> {
        self.expand_with(backends, None)
    }

    /// As [`Config::expand`], with `own` in place of `local_model` when it is set.
    fn expand_with(&self, backends: &[String], own: Option<&String>) -> Vec<String> {
        let local = own.or(self.local_model.as_ref());
        backends.iter().filter_map(|b| if b == "local" { local.cloned() } else { Some(b.clone()) }).collect()
    }

    /// SEELE's backends, `local` being its own local model if it has one.
    pub fn seele_backends(&self) -> Vec<String> {
        self.expand_with(&self.seele.backends, self.seele.local_model.as_ref())
    }

    /// Metatron's backends, `local` being its own local model if it has one.
    pub fn metatron_backends(&self) -> Vec<String> {
        self.expand_with(&self.metatron.backends, self.metatron.local_model.as_ref())
    }

    /// The effort for SEELE and Metatron: an ollama model has its own.
    pub fn watch_effort(&self, backend: &Backend, usual: &str) -> String {
        if matches!(backend, Backend::Ollama { .. }) { self.local_effort.clone() } else { usual.to_string() }
    }

    /// The skill of a model: `[skills]` first (`claude:opus`, then `claude`), then the built-in guess.
    pub fn skill(&self, key: &str, family: &str) -> Skill {
        self.skills.get(key).or_else(|| self.skills.get(family)).cloned().unwrap_or_else(|| default_skill(key, family))
    }

    /// Problems that do not prevent starting but that the user must see.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.mode == Mode::Local && self.local_model.is_none() {
            out.push("mode = \"local\" needs local_model: without it there is only the demo".into());
        }
        if self.old_threshold.is_some() {
            out.push("complexity_threshold counts no more: Metatron says how hard a question is".into());
        }
        for (owner, specs) in [
            ("MELCHIOR", self.expand(&self.nodes.melchior.backends)),
            ("BALTHASAR", self.expand(&self.nodes.balthasar.backends)),
            ("CASPER", self.expand(&self.nodes.casper.backends)),
            ("SEELE", self.seele_backends()),
            ("METATRON", self.metatron_backends()),
        ] {
            out.extend(spec::problems(owner, &specs, &self.commands));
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
        let a = &self.angels;
        if a.michael != Seat::Auto && a.michael == a.raguel {
            out.push("[angels] the same node writes and reviews: the cross-check is worth less".into());
        }
        let b = a.bounded();
        for (name, set, used) in [
            ("at_once", a.at_once, b.at_once),
            ("scouts", a.scouts, b.scouts),
            ("reviewers", a.reviewers, b.reviewers),
            ("auditors", a.auditors, b.auditors),
            ("parts", a.parts, b.parts),
        ] {
            if set != used {
                out.push(format!("[angels] {name} = {set}: using {used}"));
            }
        }
        let nodes = &self.nodes;
        for (owner, n) in [("melchior", &nodes.melchior), ("balthasar", &nodes.balthasar), ("casper", &nodes.casper)] {
            for (angel, model) in &n.angels {
                let owner = format!("[nodes.{owner}.angels.{}]", angel.key());
                out.extend(spec::problems(&owner, model.backend.as_slice(), &self.commands));
            }
        }
        for (name, k) in &self.skills {
            if Angel::ALL.into_iter().any(|a| k.at(a) > 10) || k.at_audits() > 10 {
                out.push(format!("[skills.\"{name}\"] scores go from 0 to 10"));
            }
        }
        if m.rounds != m.rounds() {
            out.push(format!("[mission] rounds = {}: using {}", m.rounds, m.rounds()));
        }
        for (section, dir) in [("mission", &m.dir), ("memory", &self.memory.dir)] {
            if dir.as_ref().is_some_and(|d| !d.is_absolute()) {
                out.push(format!("[{section}] dir must be an absolute path: using the default"));
            }
        }
        if self.memory.chars != self.memory.chars() {
            out.push(format!("[memory] chars = {}: using {}", self.memory.chars, self.memory.chars()));
        }
        out
    }
}

pub struct Loaded {
    pub config: Config,
    pub path: Option<PathBuf>,
    pub warnings: Vec<String>,
}

/// The possible configuration files, in order. Never the current folder.
pub fn candidates() -> Vec<PathBuf> {
    if let Some(p) = std::env::var_os("MAGI_CONFIG") {
        return vec![p.into()];
    }
    config_dir().map(|dir| dir.join("magi.toml")).into_iter().collect()
}

/// Only an absent default file permits defaults. A broken file may have restricted
/// the providers to local models, so callers must stop before probing any CLI.
pub fn load() -> Result<Loaded, String> {
    for path in candidates() {
        let name = magi_text::one_line(&path.to_string_lossy(), 500);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e)
                if e.kind() == std::io::ErrorKind::NotFound
                    && std::env::var_os("MAGI_CONFIG").is_none()
                    && !path.is_symlink() =>
            {
                continue;
            }
            Err(e) => return Err(format!("cannot read magi.toml at {name}: {e}")),
        };
        let config = parse(&text).map_err(|e| format!("invalid magi.toml at {name}: {e}"))?;
        return Ok(Loaded { warnings: config.warnings(), config, path: Some(path) });
    }
    Ok(Loaded { config: Config::default(), path: None, warnings: Vec::new() })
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
        let old = parse("complexity_threshold = 0.6").expect("a file from an earlier version");
        assert!(old.warnings()[0].contains("counts no more"));
        assert!(!parse("").unwrap().security.cage, "only if the user asks for it");
        assert!(parse("[security]\ncage = true").unwrap().security.cage);
    }

    #[test]
    fn bad_backends_become_warnings() {
        let c = parse(
            "[nodes.casper]\nbackends = [\"agyy\", \"cmd:nobody\"]\n\n[commands.x]\nargv = [\"bash\", \"-c\", \"{prompt}\"]",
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
        let c = Config::default();
        assert!(Angel::ALL.into_iter().all(|a| c.angels.seat(a) == Seat::Auto));
        let c = parse("[angels]\nmichael = \"casper\"\nraguel = \"casper\"\n[mission]\nrounds = 9").unwrap();
        assert!(c.warnings().iter().any(|w| w.contains("writes and reviews")), "{:?}", c.warnings());
        assert_eq!(c.mission.rounds(), 5);
        assert!(parse("[angels]\nmichael = \"melchor\"").is_err(), "a typo in a name is an error");
        assert!(parse("[mission]\ndir = \"relative\"").unwrap().mission.dir().is_none());
    }

    #[test]
    fn archangels_can_be_tuned() {
        let c = parse(
            "[angels]\nat_once = 40\nscouts = 0\n\n[nodes.casper]\nbackends = [\"agy\"]\n\n[nodes.casper.angels.uriel]\nbackend = \"agi:x\"",
        )
        .unwrap();
        assert_eq!((c.angels.bounded().at_once, c.angels.bounded().scouts), (6, 0));
        let w = c.warnings();
        assert!(
            w.iter().any(|w| w.contains("at_once")) && w.iter().any(|w| w.contains("casper.angels.uriel")),
            "{w:?}"
        );
        assert!(parse("[angels]\nlucifer = \"casper\"").is_err());
        assert_eq!(c.skill("codex", "codex").at(Angel::Remiel), 9);
        let c = parse("[skills.codex]\nplan = 3\ncode = 4\nreview = 5").unwrap();
        let s = c.skill("codex", "codex");
        assert_eq!((s.at(Angel::Uriel), s.at(Angel::Remiel)), (3, 4), "unset trades follow the closest one");
    }

    #[test]
    fn one_setting_names_the_local_model() {
        let c = Config::default();
        assert_eq!(c.seele_backends()[0], "claude:haiku", "no local model yet: the next one");
        let c = parse("local_model = \"ollama:gemma4:12b\"").unwrap();
        assert_eq!(c.seele_backends()[0], "ollama:gemma4:12b");
        assert_eq!(c.metatron_backends()[0], "ollama:gemma4:12b");
        assert!(parse("local_model = \"olama:x\"").unwrap().warnings().len() >= 2, "a typo is reported");
        let local = Backend::Ollama { model: "x".into() };
        assert_eq!(c.watch_effort(&local, "low"), "off");
        let claude = Backend::Claude { model: None, caged: false };
        assert_eq!(c.watch_effort(&claude, "low"), "low", "the clouds keep theirs");
    }

    #[test]
    fn seele_and_metatron_can_each_have_their_own_model() {
        let c = parse(
            "local_model = \"ollama:shared\"\n[seele]\nlocal_model = \"ollama:careful\"\n\
             [metatron]\nlocal_model = \"cmd:quick\"\n[commands.quick]\nargv = [\"quick\", \"{prompt}\"]",
        )
        .unwrap();
        assert_eq!(c.seele_backends()[0], "ollama:careful");
        assert_eq!(c.metatron_backends()[0], "cmd:quick", "any backend, not only ollama");
        assert_eq!(c.expand(&["local".to_string()]), ["ollama:shared"], "the nodes keep the shared one");
        let c = parse("[metatron]\nlocal_model = \"ollama:quick\"").unwrap();
        assert_eq!(c.seele_backends()[0], "claude:haiku", "one role's model is not the other's");
        assert!(parse("[seele]\nlocal_model = \"olama:x\"").unwrap().warnings().iter().any(|w| w.contains("SEELE")));
        let old = parse("[dispatcher]\nenabled = false").unwrap();
        assert!(!old.metatron.enabled, "[dispatcher] is still understood");
    }

    /// The notes go along unless they are turned off, never without a limit, and never from a
    /// folder that depends on where magi is started.
    #[test]
    fn what_is_remembered_has_a_place_and_a_limit() {
        let cfg = parse("").unwrap();
        assert!(cfg.memory.enabled && cfg.memory.chars() == 6_000);
        assert!(cfg.memory.dir().is_none_or(|d| d.is_absolute() && d.ends_with("magi/notes")));
        let cfg = parse("[memory]\nenabled = false\ndir = \"/vault/magi\"\nchars = 900000").unwrap();
        assert!(!cfg.memory.enabled && cfg.memory.chars() == 20_000);
        assert_eq!(cfg.memory.dir().unwrap(), std::path::Path::new("/vault/magi"));
        let warned = |cfg: &Config, what: &str| cfg.warnings().iter().any(|w| w.contains(what));
        assert!(warned(&cfg, "[memory] chars = 900000"), "{:?}", cfg.warnings());
        let cfg = parse("[memory]\ndir = \"notes\"").unwrap();
        assert!(warned(&cfg, "[memory] dir"), "{:?}", cfg.warnings());
        assert_ne!(cfg.memory.dir(), Some("notes".into()));
    }

    #[test]
    fn skills_can_be_corrected() {
        let c = parse("[skills.codex]\nplan = 9\ncode = 10\nreview = 9").unwrap();
        assert_eq!(c.skill("codex", "codex").code, 10);
        assert_eq!(c.skill("claude:opus", "claude").code, 9, "the others keep the built-in guess");
        assert!(c.skill("claude:haiku", "claude").code < 9);
    }

    #[test]
    fn each_family_is_best_at_something() {
        let c = Config::default();
        let at = |family: &str, angel| c.skill(family, family).at(angel);
        for (angel, best) in [
            (Angel::Uriel, "agy"),
            (Angel::Gabriel, "claude"),
            (Angel::Michael, "claude"),
            (Angel::Remiel, "codex"),
            (Angel::Raguel, "codex"),
        ] {
            let others = ["claude", "codex", "agy"].into_iter().filter(|f| *f != best);
            assert!(others.into_iter().all(|f| at(f, angel) < at(best, angel)), "{angel:?}");
        }
        let audits = ["claude", "agy", "codex"].map(|f| c.skill(f, f).at_audits());
        assert!(audits.is_sorted_by(|a, b| a > b), "first whoever accepts to audit: {audits:?}");
        assert_eq!(parse("[skills.x]\nplan = 1\ncode = 2\nreview = 3").unwrap().skill("x", "x").at_audits(), 3);
        let kinds = |f: &str| c.skill(f, f).kinds;
        assert!(kinds("codex").contains(&"fix".into()) && !kinds("claude").contains(&"fix".into()));
        let own = parse("[skills.agy]\nplan = 8\ncode = 7\nreview = 7\nkinds = [\"dsn\"]").unwrap();
        assert_eq!(own.skill("agy", "agy").kinds, ["dsn"]);
    }

    #[test]
    fn current_directory_is_never_a_candidate() {
        assert!(!candidates().iter().any(|p| p == &PathBuf::from("magi.toml")));
    }

    #[test]
    fn claude_alone_takes_every_seat() {
        let text = "mode = \"claude\"\n[nodes.casper]\nbackends = [\"agy\"]\neffort = \"high\"";
        let c = parse(text).unwrap().settled();
        let first = |n: &NodeConfig| n.backends[0].clone();
        let seats = [&c.nodes.melchior, &c.nodes.balthasar, &c.nodes.casper].map(first);
        assert_eq!(seats, ["claude:opus", "claude:sonnet", "claude:haiku"], "three different models");
        assert_eq!(c.nodes.casper.effort, "high", "the rest stays as the user set it");
        assert_eq!(c.wishes().used, ["claude", "mock"], "the other CLIs are not even asked");
        let local = parse("mode = \"local\"\nlocal_model = \"ollama:x\"").unwrap().settled();
        assert_eq!(local.wishes().used, ["mock", "ollama"], "no cloud at all");
        assert!(local.nodes.melchior.angels.is_empty() && local.expand(&local.nodes.casper.backends)[0] == "ollama:x");
        let auto = parse("").unwrap().settled();
        assert_eq!(auto.wishes().used, ["agy", "claude", "codex", "mock"]);
        assert!(parse("mode = \"claud\"").is_err());
    }

    #[test]
    fn only_a_backend_that_uses_ollama_needs_its_models() {
        let wants_ollama = |s: &str| parse(s).unwrap().settled().wishes().used.iter().any(|b| b == "ollama");
        assert!(wants_ollama("[seele]\nlocal_model = \"ollama:supervisor\""));
        assert!(wants_ollama("[metatron]\nlocal_model = \"ollama:small\""));
        assert!(wants_ollama("[nodes.casper]\nbackends = [\"ollama:small\"]"));
        assert!(!wants_ollama("[seele]\nlocal_model = \"ollama:unused\"\nbackends = [\"mock\"]"));
        assert!(!wants_ollama("[seele]\nlocal_model = \"cmd:watcher\""));
    }
}
