//! Lo stato della shell e la logica degli eventi. L'app decide, l'interfaccia
//! disegna: qui non c'è nessuna libreria grafica né di terminale. I tasti
//! arrivano come [`Key`], ciò che va mostrato esce come righe di [`view`].
//! Le decisioni condivise con i comandi senza TUI stanno in
//! [`magi_council::engine`].
//!
//! - [`editor`]: la riga di comando (cursore, storia)
//! - [`view`]: righe e inchiostri semantici
//! - `input`: tasti e invio
//! - `builtins`: cd, export, unset, :nodi, :aiuto
//! - `deliberation`: le votazioni del consiglio
//! - `questions`: le domande `??` e le risposte
//! - `supervision`: SEELE (allarmi e giudizi)
//! - [`mission`]: le missioni (`:missione`, F3)

mod builtins;
mod deliberation;
pub mod editor;
mod input;
pub mod mission;
mod questions;
mod supervision;
pub mod view;

pub use editor::LineEditor;
pub use input::Key;
pub use mission::{Mission, MissionMsg, Stage, Tab};

use magi_backends::{Place, Reply};
use magi_config::Config;
use magi_council::casting::Dispatcher;
use magi_council::engine::Responder;
use magi_council::seele::{Alarm, Ruling, Seele};
use magi_council::{Node, NodeId, Outcome, Verdict, Vote};
use magi_router::{Intent, Risk};
use magi_shell::{Emit, Running, ShellEvent};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use view::{Ink, LogEntry, Row, Seg};

const MAX_LINES: usize = 5000;
const MAX_LOG: usize = 200;

/// Gli eventi che arrivano dai thread (comandi, CLI dei modelli).
pub enum Msg {
    Shell(ShellEvent),
    Vote { case_id: u32, node: NodeId, result: Result<(Vote, Reply), String>, place: Place },
    Answer { by: Responder, question: String, context: String, result: Result<Reply, String>, place: Place },
    Ruling { target: Target, result: Result<(Ruling, Reply), String>, place: Place },
    Mission { id: u32, msg: MissionMsg },
}

/// Su cosa SEELE sta dando il suo giudizio.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Case(u32),
    Answer(u32),
}

/// Lo stato di SEELE mostrato nel pannello.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lamp {
    Asleep,
    Reviewing,
    Answering,
    Passed,
    Vetoed,
}

/// SEELE dentro una deliberazione.
#[derive(Clone, Debug)]
pub enum Watch {
    Quiet,
    Reviewing(Vec<Alarm>),
    Ruled(Vec<Alarm>, Ruling),
}

#[derive(Debug)]
pub struct Suggestion {
    pub by: Responder,
    pub cmd: String,
    /// Trattenuto finché SEELE non ha giudicato la risposta che lo contiene.
    pub held: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeState {
    Idle,
    Thinking,
    Voting,
    Voted(Verdict),
    Error,
    /// Designs a mission.
    Planning,
    /// Scrive il codice di una missione.
    Writing,
    /// Rivede il codice di una missione.
    Reviewing,
}

#[derive(Debug)]
pub struct Deliberation {
    pub id: u32,
    pub cmd: String,
    pub risk: Risk,
    pub votes: [Option<Vote>; 3],
    pub outcome: Option<Outcome>,
    pub safer: Option<String>,
    pub seele: Watch,
}

/// SEELE e il suo stato visibile.
pub struct Supervisor {
    pub seele: Seele,
    pub lamp: Lamp,
    pub vetoes: u32,
    next_review: u32,
}

/// Uso dei modelli nella sessione.
#[derive(Default)]
pub struct Usage {
    pub calls_local: u32,
    pub calls_cloud: u32,
}

impl Usage {
    pub fn local_share(&self) -> Option<u32> {
        let total = self.calls_local + self.calls_cloud;
        (total > 0).then(|| self.calls_local * 100 / total)
    }

    pub(crate) fn count(&mut self, place: Place) {
        match place {
            Place::Demo => {}
            Place::Local => self.calls_local += 1,
            Place::Cloud => self.calls_cloud += 1,
        }
    }
}

/// Dove si trova la shell: cartella, variabili, git, ultimo codice d'uscita.
pub struct Session {
    pub cwd: PathBuf,
    pub home: String,
    pub env: Vec<(String, String)>,
    pub branch: Option<String>,
    pub last_exit: i32,
}

impl Session {
    pub fn short_cwd(&self) -> String {
        let p = self.cwd.display().to_string();
        match p.strip_prefix(&self.home) {
            Some(rest) if !self.home.is_empty() => format!("~{rest}"),
            _ => p,
        }
    }

    fn var(&self, key: &str) -> Option<&str> {
        self.env.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    fn set_var(&mut self, key: &str, value: String) {
        self.env.retain(|(k, _)| k != key);
        self.env.push((key.to_string(), value));
    }
}

/// Ciò che si vede: la scrollback, il registro del router, il pannello.
#[derive(Default)]
pub struct Screen {
    pub rows: Vec<Row>,
    pub scroll: usize,
    pub log: VecDeque<LogEntry>,
    pub show_council: bool,
}

impl Screen {
    pub fn push(&mut self, row: Row) {
        self.rows.push(row);
        if self.rows.len() > MAX_LINES {
            self.rows.drain(..self.rows.len() - MAX_LINES);
        }
    }

    pub fn say(&mut self, text: impl Into<String>, ink: Ink) {
        for l in text.into().lines() {
            self.push(Row::one(l, ink));
        }
    }

    pub fn log(&mut self, segs: Vec<Seg>) {
        self.log.push_back(LogEntry { at: SystemTime::now(), row: Row::new(segs) });
        if self.log.len() > MAX_LOG {
            self.log.pop_front();
        }
    }

    fn clear(&mut self) {
        self.rows.clear();
        self.scroll = 0;
    }
}

/// What the line being typed will do, recognised as it is typed.
#[derive(Clone, Debug)]
pub enum Mode {
    Command,
    Question,
    Mission,
    Bypass,
    /// The council will vote before it runs.
    Risky(Risk),
}

pub struct App {
    pub cfg: Config,
    pub nodes: [Node; 3],
    pub node_state: [NodeState; 3],
    pub supervisor: Supervisor,
    pub dispatcher: Dispatcher,
    pub session: Session,
    pub screen: Screen,
    pub editor: LineEditor,
    pub usage: Usage,
    pub running: Option<Running>,
    pub running_since: Instant,
    /// The help page is open.
    pub help: bool,
    pub deliberation: Option<Deliberation>,
    next_case: u32,
    pub mission: Option<Mission>,
    next_mission: u32,
    /// Il primo Ctrl+D con una missione aperta avvisa; il secondo esce.
    quit_armed: bool,
    pub suggestion: Option<Suggestion>,
    /// Un programma interattivo che vuole il terminale reale: lo esegue l'interfaccia.
    pub pending_direct: Option<String>,
    pub quit: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(cfg: Config, nodes: [Node; 3], seele: Seele, dispatcher: Dispatcher) -> App {
        let (tx, rx) = std::sync::mpsc::channel();
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        let branch = magi_git::branch(&cwd);
        App {
            cfg,
            nodes,
            node_state: [NodeState::Idle; 3],
            supervisor: Supervisor { seele, lamp: Lamp::Asleep, vetoes: 0, next_review: 1 },
            dispatcher,
            session: Session {
                cwd,
                home: std::env::var("HOME").unwrap_or_default(),
                env: Vec::new(),
                branch,
                last_exit: 0,
            },
            screen: Screen { show_council: true, ..Screen::default() },
            editor: LineEditor::default(),
            usage: Usage::default(),
            running: None,
            running_since: Instant::now(),
            help: false,
            deliberation: None,
            next_case: 1,
            mission: None,
            next_mission: 1,
            quit_armed: false,
            suggestion: None,
            pending_direct: None,
            quit: false,
            tx,
            rx,
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    /// Lo stato da mostrare per un nodo: una domanda o un voto in corso vincono
    /// sul lavoro di una missione, che continua sotto.
    pub fn node_status(&self, id: NodeId) -> NodeState {
        let base = self.node_state[id.index()];
        let Some(m) = self.mission.as_ref().filter(|_| base == NodeState::Idle) else { return base };
        let Some(crew) = m.casting.as_ref().map(|c| &c.crew) else { return base };
        match m.stage {
            Stage::Planning if crew.planner.as_ref().is_some_and(|n| n.id == id) => NodeState::Planning,
            Stage::Writing if crew.writer.id == id => NodeState::Writing,
            Stage::Reviewing if crew.reviewer.id == id => NodeState::Reviewing,
            _ => base,
        }
    }

    /// What Enter would do with the line as it is now.
    pub fn mode(&self) -> Mode {
        match magi_router::classify(self.editor.text()) {
            Intent::Ask(_) => Mode::Question,
            Intent::Mission(_) => Mode::Mission,
            Intent::Bypass(_) => Mode::Bypass,
            Intent::Shell { risk: Some(risk), .. } => Mode::Risky(risk),
            Intent::Shell { .. } | Intent::Empty => Mode::Command,
        }
    }

    /// Ctrl+D o `exit`: con una missione aperta serve una conferma.
    pub(crate) fn request_quit(&mut self) {
        if let Some(m) = &self.mission
            && !self.quit_armed
        {
            self.quit_armed = true;
            let what = if m.running() {
                "is running: leaving cancels it and removes its copy"
            } else {
                "is waiting for your decision: leaving keeps its copy"
            };
            self.screen.say(format!("◆ mission #{:04} {what} · repeat to quit", m.id), Ink::Accent);
            return;
        }
        self.quit = true;
    }

    /// Il prompt: cartella, ramo git, freccia che segnala l'ultimo codice d'uscita.
    pub fn prompt(&self) -> Vec<Seg> {
        let mut s = vec![Seg::new(self.session.short_cwd(), Ink::Good)];
        if let Some(b) = &self.session.branch {
            s.push(Seg::new(format!(" {b}"), Ink::Muted));
        }
        let arrow = if self.session.last_exit == 0 { Ink::Accent } else { Ink::Alert };
        s.push(Seg::new(" ❯ ", arrow).bold());
        s
    }

    fn echo(&mut self, text: &str) {
        let mut segs = self.prompt();
        segs.push(Seg::new(text.replace('\n', " ↵ "), Ink::Text).bold());
        if self.screen.rows.last().is_some_and(|r| !r.segs.is_empty()) {
            self.screen.push(Row::blank());
        }
        self.screen.push(Row::new(segs).hang(2));
    }

    // ── esecuzione ────────────────────────────────────────────────────────

    fn emitter(&self) -> Emit {
        let tx = Mutex::new(self.tx.clone());
        Arc::new(move |e| tx.lock().map(|t| t.send(Msg::Shell(e)).is_ok()).unwrap_or(false))
    }

    fn execute(&mut self, cmd: String) {
        let prog = magi_shell::program(&cmd);
        if magi_shell::needs_terminal(&cmd, &self.cfg.interactive) {
            self.screen.log(vec![Seg::new(format!("{prog} → real terminal"), Ink::Soft)]);
            self.pending_direct = Some(cmd);
            return;
        }
        let s = &self.session;
        match magi_shell::spawn_captured(&self.cfg.shell, &cmd, &s.cwd, &s.env, self.emitter()) {
            Ok(r) => {
                self.running = Some(r);
                self.running_since = Instant::now();
            }
            Err(e) => {
                self.screen.say(format!("magi: cannot start {}: {e}", self.cfg.shell), Ink::Alert);
                self.session.last_exit = 127;
            }
        }
    }

    /// Da chiamare quando un programma interattivo restituisce il terminale.
    pub fn after_direct(&mut self, cmd: &str, code: i32) {
        self.session.last_exit = code;
        self.session.branch = magi_git::branch(&self.session.cwd);
        if code != 0 {
            self.screen.push(Row::one(format!("✕ exit {code} · {}", magi_text::one_line(cmd, 80)), Ink::Alert));
        }
    }

    fn on_shell(&mut self, event: ShellEvent) {
        match event {
            ShellEvent::Out { text, is_err } => {
                self.screen.push(Row::one(text, if is_err { Ink::Alert } else { Ink::Soft }));
            }
            ShellEvent::Done(code) => {
                self.session.last_exit = code;
                if let Some(r) = self.running.take() {
                    let took = self.running_since.elapsed();
                    let slow = took >= Duration::from_secs(2);
                    if code != 0 {
                        let prog = magi_shell::program(&r.cmd);
                        self.screen.log(vec![Seg::new(format!("{prog} → exit {code}"), Ink::Alert)]);
                        self.screen.push(Row::one(format!("✕ exit {code} · {}", view::duration(took)), Ink::Alert));
                    } else if slow {
                        self.screen.push(Row::one(format!("✓ {}", view::duration(took)), Ink::Muted));
                    }
                }
                self.session.branch = magi_git::branch(&self.session.cwd);
            }
        }
    }

    /// Smista i messaggi arrivati dai thread. Da chiamare a ogni giro del ciclo eventi.
    pub fn drain(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Shell(e) => self.on_shell(e),
                Msg::Vote { case_id, node, result, place } => self.on_vote(case_id, node, result, place),
                Msg::Answer { by, question, context, result, place } => {
                    self.on_answer(by, question, context, result, place)
                }
                Msg::Ruling { target, result, place } => self.on_ruling(target, result, place),
                Msg::Mission { id, msg } => self.on_mission(id, msg),
            }
        }
    }
}
