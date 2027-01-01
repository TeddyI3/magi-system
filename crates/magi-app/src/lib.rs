//! The state of the shell and the logic of its events. The app decides, the
//! interface draws: there is no graphics or terminal library here. Keys arrive as
//! [`Key`], what must be shown leaves as rows of [`view`]. The decisions shared
//! with the commands without a TUI live in [`magi_council::engine`].
//!
//! - [`editor`]: the command line (cursor, history)
//! - [`view`]: rows and semantic inks
//! - `input`: keys and submission
//! - `builtins`: cd, export, unset, :nodes, :angels, :missions, :copy, :help
//! - [`commands`]: what can be typed after a colon, for the helper, the help and the manual
//! - `deliberation`: the council's votes
//! - [`entrance`]: the one way in, for `??` and `:mission`: an answer, a run, work taken up
//!   again, a mission; and F5, one step further
//! - `questions`: the answers, and the commands found for a run
//! - `supervision`: SEELE (alarms and rulings)
//! - [`dispatch`]: Metatron's analysis of who should do what (`:dispatch`)
//! - [`mission`]: the missions (`:mission`, `:test`, `:audit`, F3, `:missions`) and their archive
//! - [`memory`]: what magi remembers of the project (`:project`, `:goal`, `:missed`)
//! - `guide`: the project's `MAGI.md`
//! - `notes`: what is remembered (`:note`, `:notes`, `:prefer`)
//! - [`copy`]: the text on screen without the rest (`:copy`, F4)

mod builtins;
pub mod commands;
pub mod copy;
mod deliberation;
pub mod dispatch;
pub mod editor;
pub mod entrance;
mod guide;
mod input;
pub mod memory;
pub mod mission;
mod notes;
mod questions;
mod supervision;
pub mod view;

pub use copy::Plain;
pub use editor::LineEditor;
pub use entrance::{Entrance, Next};
pub use input::Key;
pub use mission::{AgentRun, Mission, MissionMsg, Stage, Tab};

use dispatch::Weighed;
use entrance::{Lead, RequestMsg};
use magi_angels::{Angel, Choir, Course, Want};
use magi_backends::{Place, Reply};
use magi_config::Config;
use magi_council::engine::Responder;
use magi_council::seele::{Alarm, Help, Ruling, Seele};
use magi_council::{Node, NodeId, Outcome, Verdict, Vote};
use magi_router::{Intent, Risk};
use magi_shell::{Emit, Running, ShellEvent};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};
use view::{Ink, LogEntry, Role, Row, Seg};

const MAX_LINES: usize = 5000;
const MAX_LOG: usize = 200;

/// The events that arrive from the threads (commands, the models' CLIs).
pub enum Msg {
    Shell(ShellEvent),
    Vote { case_id: u32, node: NodeId, result: Result<(Vote, Reply), String>, place: Place },
    Request { id: u32, msg: RequestMsg },
    Ruling { target: Target, alarms: Vec<Alarm>, result: Result<(Ruling, Reply), String>, place: Place, helps: bool },
    Help { target: Target, result: Result<(Help, Reply), String>, place: Place },
    Dispatch { epoch: u64, request: String, result: Result<Weighed, String> },
    Mission { id: u32, msg: MissionMsg },
}

/// What SEELE is ruling on.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Target {
    Case(u32),
    Answer { id: u32, epoch: u64 },
}

/// The state of SEELE shown in the panel.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lamp {
    Asleep,
    Reviewing,
    Answering,
    Passed,
    Vetoed,
}

/// SEELE inside a vote.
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
    /// Held until SEELE has ruled on the answer that contains it.
    pub held: Option<u32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NodeState {
    Idle,
    Thinking,
    Voting,
    Voted(Verdict),
    Error,
    /// Plays an archangel in a mission.
    Playing(Angel),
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

/// SEELE and its visible state.
pub struct Supervisor {
    pub seele: Seele,
    pub lamp: Lamp,
    pub vetoes: u32,
    next_review: u32,
    /// The last answer that SEELE looked at, until the user goes on, and whether it came with a
    /// command: one that SEELE proposes takes its place.
    helping: Option<(u32, bool)>,
    /// A vote that ran before its advice arrived (case id and screen epoch).
    ran: Option<(u32, u64)>,
}

/// How the models were used during the session.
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

/// Where the shell is: folder, variables, git, last exit code.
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

/// What is on screen: the transcript, the router's log, the panel.
#[derive(Default)]
pub struct Screen {
    pub rows: Vec<Row>,
    /// Earlier lines stay visible after `cd`, but do not go to another folder's models.
    context_start: usize,
    /// Changes on both `cd` and clear, even if the user later returns to the same folder.
    epoch: u64,
    pub scroll: usize,
    pub log: VecDeque<LogEntry>,
    pub show_council: bool,
}

impl Screen {
    pub fn push(&mut self, row: Row) {
        self.rows.push(row);
        if self.rows.len() > MAX_LINES {
            let dropped = self.rows.len() - MAX_LINES;
            self.rows.drain(..dropped);
            self.context_start = self.context_start.saturating_sub(dropped);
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

    fn context_rows(&self) -> &[Row] {
        &self.rows[self.context_start.min(self.rows.len())..]
    }
}

/// What the line being typed will do, recognised as it is typed.
#[derive(Clone, Debug)]
pub enum Mode {
    Command,
    /// It goes in by the one entrance, with what its words leave no doubt about.
    Ask(Option<Want>),
    /// With the course, when the user names it (`:test`, `:audit`).
    Mission(Option<Course>),
    /// A mission on magi itself.
    Base,
    /// Metatron's analysis alone.
    Dispatch,
    /// To an archangel that has asked something.
    Answer,
    /// Something to get to in several missions.
    Goal,
    /// The user says that magi took a request for something else.
    Missed,
    /// Something to remember: of this project, or the user's own for all of them.
    Note {
        own: bool,
    },
    Bypass,
    /// The council will vote before it runs.
    Risky(Risk),
}

pub struct App {
    pub cfg: Config,
    pub nodes: [Node; 3],
    pub node_state: [NodeState; 3],
    pub supervisor: Supervisor,
    pub choir: Choir,
    pub session: Session,
    pub screen: Screen,
    pub editor: LineEditor,
    pub entrance: Entrance,
    pub usage: Usage,
    pub running: Option<Running>,
    pub running_since: Instant,
    /// The help page is open.
    pub help: bool,
    pub deliberation: Option<Deliberation>,
    next_case: u32,
    /// The mission at work, or waiting for a decision.
    pub mission: Option<Mission>,
    next_mission: u32,
    /// The missions that are over, oldest first: this session's, and those read back
    /// from the archive.
    pub shelf: Vec<Mission>,
    /// The mission of the shelf open for reading.
    pub reading: Option<usize>,
    /// The first Ctrl+D with a mission open warns; the second one quits.
    quit_armed: bool,
    pub suggestion: Option<Suggestion>,
    /// An interactive program that wants the real terminal: the interface runs it.
    pub pending_direct: Option<String>,
    /// A text to show by itself, for the user to copy: the interface does it.
    pub pending_copy: Option<Plain>,
    pub quit: bool,
    tx: Sender<Msg>,
    rx: Receiver<Msg>,
}

impl App {
    pub fn new(cfg: Config, nodes: [Node; 3], seele: Seele, choir: Choir) -> App {
        let (tx, rx) = std::sync::mpsc::channel();
        let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("/"));
        let branch = magi_git::branch(&cwd);
        App {
            cfg,
            nodes,
            node_state: [NodeState::Idle; 3],
            supervisor: Supervisor { seele, lamp: Lamp::Asleep, vetoes: 0, next_review: 1, helping: None, ran: None },
            choir,
            session: Session {
                cwd,
                home: std::env::var("HOME").unwrap_or_default(),
                env: Vec::new(),
                branch,
                last_exit: 0,
            },
            screen: Screen { show_council: true, ..Screen::default() },
            editor: LineEditor::default(),
            entrance: Entrance::default(),
            usage: Usage::default(),
            running: None,
            running_since: Instant::now(),
            help: false,
            deliberation: None,
            next_case: 1,
            mission: None,
            next_mission: 1,
            shelf: Vec::new(),
            reading: None,
            quit_armed: false,
            suggestion: None,
            pending_direct: None,
            pending_copy: None,
            quit: false,
            tx,
            rx,
        }
    }

    /// The mission whose page is open: one being read from the shelf, or the one at work.
    pub fn shown(&self) -> Option<&Mission> {
        match self.reading {
            Some(i) => self.shelf.get(i),
            None => self.mission.as_ref().filter(|m| m.open),
        }
    }

    fn shown_mut(&mut self) -> Option<&mut Mission> {
        match self.reading {
            Some(i) => self.shelf.get_mut(i),
            None => self.mission.as_mut().filter(|m| m.open),
        }
    }

    pub fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.index()]
    }

    /// A delayed answer, review or dispatch belongs to the prompt that requested it.
    /// Keep the command history available to the user in both cases.
    fn reset_context(&mut self, clear: bool) {
        if clear {
            self.screen.rows.clear();
            self.screen.scroll = 0;
        }
        self.screen.context_start = self.screen.rows.len();
        self.screen.epoch += 1;
        self.entrance.reset_context();
        self.suggestion = None;
        self.supervisor.helping = None;
        self.node_state.fill(NodeState::Idle);
        if !self.mission.as_ref().is_some_and(|m| m.stage == Stage::Supervising) {
            self.supervisor.lamp = Lamp::Asleep;
        }
    }

    /// The state to show for a node: a question or a vote in progress wins over the
    /// work of a mission, which goes on underneath.
    pub fn node_status(&self, id: NodeId) -> NodeState {
        let base = self.node_state[id.index()];
        let Some(m) = self.mission.as_ref().filter(|_| base == NodeState::Idle) else { return base };
        m.at_work().filter(|a| a.node == id).last().map_or(base, |a| NodeState::Playing(a.angel))
    }

    /// What Enter would do with the line as it is now.
    pub fn mode(&self) -> Mode {
        let sure = |request: &str| {
            let own = magi_router::own_words(request, &self.entrance.pasted);
            magi_angels::sure(request, &own)
        };
        match magi_router::classify(self.editor.text()) {
            Intent::Ask(request) => Mode::Ask(sure(&request)),
            Intent::Mission { brief, course: None } => match sure(&brief) {
                None | Some(Want::Work) => Mode::Mission(None),
                less => Mode::Ask(less),
            },
            Intent::Mission { course, .. } => Mode::Mission(course),
            Intent::Base(_) => Mode::Base,
            Intent::Dispatch(_) => Mode::Dispatch,
            Intent::Answer(_) => Mode::Answer,
            Intent::Goal(_) => Mode::Goal,
            Intent::Missed(_) => Mode::Missed,
            Intent::Note { own, .. } => Mode::Note { own },
            Intent::Bypass(_) => Mode::Bypass,
            Intent::Shell { risk: Some(risk), .. } => Mode::Risky(risk),
            Intent::Shell { .. } | Intent::Notes(_) | Intent::Empty => Mode::Command,
        }
    }

    /// Ctrl+D or `exit`: with a mission open it takes a confirmation.
    pub(crate) fn request_quit(&mut self) {
        if let Some(m) = &self.mission
            && !self.quit_armed
        {
            self.quit_armed = true;
            let what = if m.again {
                "is being fixed: leaving stops that, and keeps the copy as it was"
            } else if m.running() {
                "is running: leaving cancels it and removes its copy"
            } else {
                "is waiting for your decision: leaving keeps its copy"
            };
            self.screen.say(format!("◆ mission {} {what} · repeat to quit", m.label()), Ink::Accent);
            return;
        }
        self.quit = true;
    }

    /// The prompt: folder, git branch, an arrow that tells the last exit code.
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
        self.screen.push(Row::new(segs).hang(2).role(Role::Typed));
    }

    // ── running ────────────────────────────────────────────────────────

    fn emitter(&self) -> Emit {
        let tx = Mutex::new(self.tx.clone());
        Arc::new(move |e| tx.lock().map(|t| t.send(Msg::Shell(e)).is_ok()).unwrap_or(false))
    }

    fn execute(&mut self, cmd: String) {
        let prog = magi_shell::program(&cmd);
        // The command that magi has just found, with the user's data in it.
        let lead = self.entrance.lead.take().filter(|l| magi_shell::same_start(&l.cmd, &cmd));
        let typing = lead.as_ref().is_some_and(|l| l.typing);
        if typing || magi_shell::needs_terminal(&cmd, &self.cfg.interactive) {
            self.screen.log(vec![Seg::new(format!("{prog} → real terminal"), Ink::Soft)]);
            self.pending_direct = Some(cmd);
            return;
        }
        let s = &self.session;
        match magi_shell::spawn_captured(&self.cfg.shell, &cmd, &s.cwd, &s.env, self.emitter()) {
            Ok(r) => {
                self.running = Some(r);
                self.running_since = Instant::now();
                self.entrance.running = lead.map(|l| Lead { cmd, ..l });
            }
            Err(e) => {
                self.screen.say(format!("magi: cannot start {}: {e}", self.cfg.shell), Ink::Alert);
                self.session.last_exit = 127;
            }
        }
    }

    /// To be called when an interactive program gives the terminal back.
    pub fn after_direct(&mut self, cmd: &str, code: i32) {
        self.session.last_exit = code;
        self.session.branch = magi_git::branch(&self.session.cwd);
        if code != 0 {
            let text = format!("✕ exit {code} · {}", magi_text::one_line(cmd, 80));
            self.screen.push(Row::one(text, Ink::Alert).note());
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
                        let text = format!("✕ exit {code} · {}", view::duration(took));
                        self.screen.push(Row::one(text, Ink::Alert).note());
                    } else if slow {
                        self.screen.push(Row::one(format!("✓ {}", view::duration(took)), Ink::Muted).note());
                    }
                }
                self.session.branch = magi_git::branch(&self.session.cwd);
                if let Some(l) = self.entrance.running.take() {
                    let next = Next::Tell { request: l.request, cmd: l.cmd };
                    self.screen.push(Row::one(format!("F5: {}", next.label()), Ink::Muted).note());
                    self.entrance.next = Some(next);
                }
            }
        }
    }

    /// Dispatches the messages that came from the threads. To be called at every turn of the event loop.
    pub fn drain(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                Msg::Shell(e) => self.on_shell(e),
                Msg::Vote { case_id, node, result, place } => self.on_vote(case_id, node, result, place),
                Msg::Request { id, msg } => self.on_request(id, msg),
                Msg::Ruling { target, alarms, result, place, helps } => {
                    self.on_ruling(target, alarms, result, place, helps)
                }
                Msg::Help { target, result, place } => self.on_help(target, result, place),
                Msg::Dispatch { epoch, request, result } => self.on_dispatch(epoch, request, result),
                Msg::Mission { id, msg } => self.on_mission(id, msg),
            }
        }
    }
}
