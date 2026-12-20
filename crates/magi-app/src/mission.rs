//! Missions in the app. `:mission request` starts, in a thread, the copy of the
//! project and [`magi_mission::run`]; the events feed the mission view (F3).
//! At the end the user decides: apply, keep the copy, discard. Nothing enters
//! the project by itself, and never as a commit.
//!
//! However it ends, a mission goes to the shelf and to the archive
//! ([`magi_mission::archive`]) under its id (`dev_261218`): F3 opens the last one again,
//! `:missions` lists them all, `:missions <id>` opens one, from this session or an
//! earlier one.

use super::view::{Ink, LogEntry, Row, Seg};
use super::{App, Key, Lamp, Msg};
use magi_angels::{AgentEvent, Angel};
use magi_council::NodeId;
use magi_council::engine::Responder;
use magi_council::seele::{self, Alarm, Ruling};
use magi_mission::archive::{self, Archive, Record};
use magi_mission::diff::DiffLine;
use magi_mission::guide::{self, Brief, Guide};
use magi_mission::review::strictest;
use magi_mission::{
    self as mission, CANCELLED, Casting, Event, Finding, Kind, Phase, Plan, Report, Review, Severity, Team, Trial,
    Verdict, Worktree,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How much of the diff the view holds, at most.
const DIFF_BYTES: usize = 2_000_000;

/// How many missions that are over stay in memory with their whole view.
const SHELF: usize = 40;

/// Where the mission stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stage {
    Preparing,
    Casting,
    Exploring,
    Planning,
    /// Michael writes, or Raphael fixes.
    Writing,
    Testing,
    Reviewing,
    Supervising,
    /// The work is ready: the user decides.
    Ready,
}

/// The pages of the mission view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Activity,
    Angels,
    Plan,
    Files,
    Review,
    Diff,
}

impl Tab {
    pub const ALL: [Tab; 6] = [Tab::Activity, Tab::Angels, Tab::Plan, Tab::Files, Tab::Review, Tab::Diff];

    pub fn label(self) -> &'static str {
        match self {
            Tab::Activity => "Activity",
            Tab::Angels => "Angels",
            Tab::Plan => "Plan",
            Tab::Files => "Files",
            Tab::Review => "Review",
            Tab::Diff => "Diff",
        }
    }

    fn step(self, by: isize) -> Tab {
        let i = Tab::ALL.iter().position(|t| *t == self).unwrap_or(0) as isize;
        Tab::ALL[(i + by).rem_euclid(Tab::ALL.len() as isize) as usize]
    }
}

/// What arrives from the mission's thread.
pub enum MissionMsg {
    Prepared { copy: PathBuf, carried: magi_mission::Carried, created: bool },
    Event(Event),
    Done(Result<Box<(Report, Worktree)>, String>),
}

/// An agent of the mission, at work or done.
#[derive(Clone, Debug)]
pub struct AgentRun {
    id: u32,
    pub angel: Angel,
    pub node: NodeId,
    pub model: String,
    pub task: String,
    started: Instant,
    /// How long it worked, once it is done.
    pub took: Option<Duration>,
    pub error: Option<String>,
}

impl AgentRun {
    pub fn at_work(&self) -> bool {
        self.took.is_none()
    }

    pub fn elapsed(&self) -> Duration {
        self.took.unwrap_or_else(|| self.started.elapsed())
    }
}

pub struct Mission {
    /// For the messages of the mission's thread.
    pub id: u32,
    /// The id in the archive (`dev_261218`), once the kind is known.
    pub name: Option<String>,
    pub kind: Option<Kind>,
    /// How it ended. While it is `None` the mission waits for work or for a decision.
    pub closed: Option<String>,
    /// A mission of an earlier session: its report, as the archive keeps it.
    pub record: Vec<String>,
    /// The project it works on.
    pub project: PathBuf,
    pub started_at: SystemTime,
    pub brief: String,
    pub stage: Stage,
    pub round: u8,
    pub rounds: u8,
    started: Instant,
    ended: Option<Duration>,
    pub casting: Option<Casting>,
    /// Every agent sent so far, oldest first.
    pub agents: Vec<AgentRun>,
    pub findings: Vec<Finding>,
    pub plan: Option<Plan>,
    /// The folder of the copy, once it exists.
    pub copy: Option<PathBuf>,
    /// The files changed so far, while the writer works.
    pub files: Vec<String>,
    /// The last report on the tests.
    pub trial: Option<Trial>,
    /// Every review with its round, oldest first.
    pub reviews: Vec<(u8, NodeId, Review)>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// What happened, and when.
    pub timeline: Vec<LogEntry>,
    pub report: Option<Report>,
    /// The copy that holds the work, while the user decides.
    worktree: Option<Worktree>,
    pub diff: Vec<DiffLine>,
    /// The mission view is open.
    pub open: bool,
    pub tab: Tab,
    /// The user picked a page: the view stops following the mission.
    tab_chosen: bool,
    /// First line shown. The view clamps it to the content.
    pub scroll: usize,
    /// `x` pressed once: the second press confirms.
    pub confirm: bool,
    /// `a` pressed on work that nobody approved: the view explains.
    pub refused: bool,
    cancel: Arc<AtomicBool>,
}

impl Mission {
    pub fn running(&self) -> bool {
        self.stage != Stage::Ready && self.closed.is_none()
    }

    /// `dev_261218`, or a placeholder until Metatron has said what the mission is.
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| "(being named)".into())
    }

    /// A mission read back from the archive: its report and its diff.
    fn from_archive(stored: archive::Stored) -> Mission {
        let e = stored.entry;
        let patch = String::from_utf8_lossy(&stored.patch).into_owned();
        Mission {
            id: 0,
            name: Some(e.id),
            kind: None,
            closed: Some(e.outcome),
            record: stored.report.lines().map(String::from).collect(),
            project: PathBuf::from(e.project),
            started_at: e.started.unwrap_or(SystemTime::UNIX_EPOCH),
            brief: e.brief,
            stage: Stage::Ready,
            round: 1,
            rounds: 1,
            started: Instant::now(),
            ended: Some(e.took.unwrap_or_default()),
            casting: None,
            agents: Vec::new(),
            findings: Vec::new(),
            plan: None,
            copy: None,
            files: Vec::new(),
            trial: None,
            reviews: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            timeline: Vec::new(),
            report: None,
            worktree: None,
            diff: if patch.is_empty() { Vec::new() } else { mission::diff::lines(&patch, DIFF_BYTES) },
            open: false,
            tab: Tab::Activity,
            tab_chosen: true,
            scroll: 0,
            confirm: false,
            refused: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// What the archive keeps of it.
    fn record<'a>(&'a self, id: &'a str, agents: &'a [String], timeline: &'a [(SystemTime, String)]) -> Record<'a> {
        Record {
            id,
            kind: self.kind.unwrap_or_else(|| Kind::guess(&self.brief)),
            brief: &self.brief,
            project: &self.project,
            started: self.started_at,
            took: self.elapsed(),
            outcome: self.closed.as_deref().unwrap_or("open"),
            casting: self.casting.as_ref(),
            agents,
            findings: &self.findings,
            plan: self.plan.as_ref(),
            report: self.report.as_ref(),
            reviews: &self.reviews,
            trial: self.trial.as_ref(),
            alarms: &self.alarms,
            ruling: self.ruling.as_ref(),
            timeline,
        }
    }

    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Time at work: it stops when the mission is ready.
    pub fn elapsed(&self) -> Duration {
        self.ended.unwrap_or_else(|| self.started.elapsed())
    }

    /// The verdict of the last round: the strictest one.
    pub fn verdict(&self) -> Option<Verdict> {
        let (last, ..) = self.reviews.last()?;
        strictest(self.reviews.iter().filter(|(round, ..)| round == last).map(|(_, _, r)| r))
    }

    /// The last verdict of a node.
    pub fn verdict_of(&self, id: NodeId) -> Option<Verdict> {
        self.reviews.iter().rev().find(|(_, by, _)| *by == id).map(|(_, _, r)| r.verdict)
    }

    /// The agents at work now.
    pub fn at_work(&self) -> impl Iterator<Item = &AgentRun> {
        self.agents.iter().filter(|a| a.at_work())
    }

    /// The archangels a node supplies here.
    pub fn angels_of(&self, id: NodeId) -> Vec<Angel> {
        self.casting.as_ref().map(|c| c.crew.angels_of(id)).unwrap_or_default()
    }

    fn agent_event(&mut self, e: AgentEvent) -> Option<magi_backends::Place> {
        match e {
            AgentEvent::Started { id, angel, node, model, task } => {
                let started = Instant::now();
                self.agents.push(AgentRun { id, angel, node, model, task, started, took: None, error: None });
                None
            }
            AgentEvent::Ended { id, place, error } => {
                if let Some(a) = self.agents.iter_mut().find(|a| a.id == id) {
                    a.took = Some(a.started.elapsed());
                    a.error = error.map(|e| magi_text::one_line(&e, 300));
                }
                Some(place)
            }
            AgentEvent::StoodIn { angel, node, model, why } => {
                self.note(vec![
                    Seg::new("SEELE ", Ink::Seele).bold(),
                    Seg::new(
                        format!(
                            "stands in for {} of {} ({model}): {}",
                            angel.name(),
                            node.name(),
                            magi_text::one_line(&why, 200)
                        ),
                        Ink::Accent,
                    ),
                ]);
                Some(magi_backends::Place::Local)
            }
        }
    }

    fn note(&mut self, segs: Vec<Seg>) {
        self.timeline.push(LogEntry { at: SystemTime::now(), row: Row::new(segs) });
    }

    fn show(&mut self, tab: Tab) {
        if !self.tab_chosen && self.tab != tab {
            self.tab = tab;
            self.scroll = 0;
        }
    }

    fn choose(&mut self, tab: Tab) {
        self.tab_chosen = true;
        if self.tab != tab {
            self.tab = tab;
            self.scroll = 0;
        }
    }
}

/// `MICHAEL of MELCHIOR-1`, in the node's colour.
fn who(angel: Angel, id: NodeId) -> Vec<Seg> {
    vec![
        Seg::new(angel.name(), Ink::Who(Responder::Node(id))).bold(),
        Seg::new(format!(" of {}", id.name()), Ink::Muted),
    ]
}

fn seele_name() -> Seg {
    Seg::new("SEELE", Ink::Seele).bold()
}

pub(crate) fn verdict_ink(v: Verdict) -> Ink {
    match v {
        Verdict::Approve => Ink::Good,
        Verdict::Changes => Ink::Accent,
        Verdict::Reject => Ink::Alert,
    }
}

/// `no issues`, `1 issue`, `4 issues, 2 serious`.
fn count_issues(r: &Review) -> String {
    let serious = r.count(Severity::High);
    let all = match r.issues.len() {
        0 => return "no issues".into(),
        1 => "1 issue".to_string(),
        n => format!("{n} issues"),
    };
    if serious > 0 { format!("{all}, {serious} serious") } else { all }
}

/// `3 changes`, `1 change`.
fn plural(n: usize, word: &str) -> String {
    if n == 1 { word.to_string() } else { format!("{word}s") }
}

/// The first few paths, cleaned, and how many more.
fn some_paths(paths: &[String]) -> String {
    let shown: Vec<String> = paths.iter().take(4).map(|p| magi_text::one_line(p, 80)).collect();
    let more = paths.len().saturating_sub(shown.len());
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

impl App {
    /// What the mission is asked: with the project's guide once the user has approved it.
    /// `None` (and a message) when the request is a command of a guide not approved yet.
    fn brief_for(&mut self, request: &str) -> Option<Brief> {
        match Guide::find(&self.session.cwd) {
            None => Some(Brief::plain(request)),
            Some(Err(e)) => {
                self.screen.say(format!("◆ {}: {e} — the mission runs without it", guide::FILE), Ink::Accent);
                Some(Brief::plain(request))
            }
            Some(Ok(g)) if g.approved() => {
                let what = match request.split_whitespace().next().and_then(|w| g.command(w)) {
                    Some(c) => format!("the guide's command \"{}\"", magi_text::one_line(&c.title, 60)),
                    None => "with the project's guide".to_string(),
                };
                self.screen.log(vec![Seg::new(format!("{} · {what}", guide::FILE), Ink::Soft)]);
                Some(g.brief(request))
            }
            Some(Ok(g)) => {
                if request.split_whitespace().next().and_then(|w| g.command(w)).is_some() {
                    self.screen.say(
                        format!(
                            "◆ that is a command of {}, which you have not approved: :guide to read it",
                            guide::FILE
                        ),
                        Ink::Accent,
                    );
                    return None;
                }
                self.screen.say(
                    format!("◆ {} is not approved: the mission runs without it (:guide to read it)", guide::FILE),
                    Ink::Muted,
                );
                Some(Brief::plain(request))
            }
        }
    }

    /// A command of the project's guide typed as a line (`compile`, `audit core/`): a
    /// mission. A real program of the same name always wins.
    pub(super) fn guide_command(&mut self, line: &str) -> bool {
        let parsed = magi_router::lexer::parse(line);
        let Some(word) = parsed.simple().and_then(|c| c.words.first().cloned()) else { return false };
        let path = self.session.var("PATH").map(str::to_string).or_else(|| std::env::var("PATH").ok());
        if magi_shell::on_path(&word, path.as_deref()) {
            return false;
        }
        let Some(Ok(g)) = Guide::find(&self.session.cwd) else { return false };
        if g.command(&word).is_none() {
            return false;
        }
        self.start_mission(line.to_string());
        true
    }

    /// `:guide`: the project's guide, its commands and whether it is approved.
    pub(super) fn show_guide(&mut self) {
        let g = match Guide::find(&self.session.cwd) {
            None => {
                return self.screen.say(
                    format!(
                        "no {} in this project: write there the instructions every model of a mission should follow",
                        guide::FILE
                    ),
                    Ink::Muted,
                );
            }
            Some(Err(e)) => return self.screen.say(format!("◆ {}: {e}", guide::FILE), Ink::Alert),
            Some(Ok(g)) => g,
        };
        let approved = g.approved();
        let (state, ink) = if approved { ("approved", Ink::Good) } else { ("not approved", Ink::Accent) };
        self.screen.push(Row::new(vec![
            Seg::new(format!("{} ", guide::FILE), Ink::Text).bold(),
            Seg::new(state, ink),
            Seg::new(format!("  {} · {} KiB", g.path.display(), g.text.len() / 1024), Ink::Muted),
        ]));
        for c in &g.commands {
            let other = if c.names.len() > 1 { format!(" ({})", c.names[1..].join(", ")) } else { String::new() };
            self.screen.push(Row::new(vec![
                Seg::new(format!("  {:<14}", magi_text::one_line(&c.names[0], 14)), Ink::Accent),
                Seg::new(format!("{}{other}", magi_text::one_line(&c.title, 70)), Ink::Text),
            ]));
        }
        if !g.imports.is_empty() {
            self.screen.say(format!("  imports {}", some_paths(&g.imports)), Ink::Muted);
        }
        for m in &g.missing {
            self.screen.say(format!("  not imported: {}", magi_text::one_line(m, 100)), Ink::Accent);
        }
        if !approved {
            self.screen.say(
                "  read it, then :guide approve: every model of a mission will follow it as your own instructions",
                Ink::Muted,
            );
        }
    }

    /// `:guide approve`: the user approves the guide as it is now.
    pub(super) fn approve_guide(&mut self) {
        match Guide::find(&self.session.cwd) {
            Some(Ok(g)) => match g.approve() {
                Ok(()) => {
                    self.screen.say(format!("◆ {} approved; if it changes, magi asks again", guide::FILE), Ink::Good)
                }
                Err(e) => self.screen.say(format!("◆ {e}"), Ink::Alert),
            },
            Some(Err(e)) => self.screen.say(format!("◆ {}: {e}", guide::FILE), Ink::Alert),
            None => self.screen.say(format!("no {} in this project", guide::FILE), Ink::Muted),
        }
    }

    pub(super) fn start_mission(&mut self, brief: String) {
        if let Some(m) = &mut self.mission {
            m.open = true;
            if !brief.is_empty() {
                self.screen.say("◆ a mission is already open: F3 to follow it", Ink::Accent);
            }
            return;
        }
        if brief.is_empty() {
            self.screen.say(
                "usage: :mission <request> — the archangels explore, plan, write, test and review it in a copy; you decide",
                Ink::Muted,
            );
            return;
        }
        let Some(parent) = self.cfg.mission.dir() else {
            self.screen.say("◆ mission: nowhere to create the copy (HOME is not set)", Ink::Alert);
            return;
        };
        let Some(task) = self.brief_for(&brief) else { return };
        let id = self.next_mission;
        self.next_mission += 1;
        self.reading = None;
        self.screen.push(
            Row::new(vec![
                Seg::new("任務 ", Ink::Accent).bold(),
                Seg::new("mission started", Ink::Text),
                Seg::new(" · F3 opens it", Ink::Muted),
            ])
            .gutter(Ink::Accent),
        );
        self.screen.log(vec![Seg::new("任務 ", Ink::Accent), Seg::new("mission started", Ink::Soft)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let team = Team {
            nodes: self.nodes.clone(),
            choir: self.choir.clone(),
            seele: self.supervisor.seele.clone(),
            cfg: self.cfg.clone(),
        };
        let (tx, cwd, flag) = (self.tx.clone(), self.session.cwd.clone(), cancel.clone());
        std::thread::spawn(move || {
            let send = |msg: MissionMsg| {
                let _ = tx.send(Msg::Mission { id, msg });
            };
            let prepared = match mission::prepare(&cwd, &parent) {
                Ok(p) => p,
                Err(e) => return send(MissionMsg::Done(Err(e))),
            };
            send(MissionMsg::Prepared {
                copy: prepared.worktree.path().to_path_buf(),
                carried: prepared.carried,
                created: prepared.created,
            });
            let tx_events = std::sync::Mutex::new(tx.clone());
            let emit = move |e: Event| {
                if let Ok(t) = tx_events.lock() {
                    let _ = t.send(Msg::Mission { id, msg: MissionMsg::Event(e) });
                }
            };
            let result = mission::run(&task, prepared.worktree, &team, &flag, &emit);
            send(MissionMsg::Done(result.map(Box::new)));
        });
        let mut m = Mission {
            id,
            name: None,
            kind: None,
            closed: None,
            record: Vec::new(),
            project: magi_git::toplevel(&self.session.cwd).unwrap_or_else(|| self.session.cwd.clone()),
            started_at: SystemTime::now(),
            brief,
            stage: Stage::Preparing,
            round: 1,
            rounds: self.cfg.mission.rounds(),
            started: Instant::now(),
            ended: None,
            casting: None,
            agents: Vec::new(),
            findings: Vec::new(),
            plan: None,
            copy: None,
            files: Vec::new(),
            trial: None,
            reviews: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            timeline: Vec::new(),
            report: None,
            worktree: None,
            diff: Vec::new(),
            open: true,
            tab: Tab::Activity,
            tab_chosen: false,
            scroll: 0,
            confirm: false,
            refused: false,
            cancel,
        };
        m.note(vec![Seg::new("copying the project at its last commit", Ink::Soft)]);
        self.mission = Some(m);
    }

    pub(super) fn on_mission(&mut self, id: u32, msg: MissionMsg) {
        if self.mission.as_ref().is_none_or(|m| m.id != id) {
            // A mission already closed: only its result matters, so no copy is left behind.
            if let MissionMsg::Done(Ok(done)) = msg {
                let _ = done.1.remove();
            }
            return;
        }
        match msg {
            MissionMsg::Prepared { copy, carried, created } => self.mission_prepared(copy, carried, created),
            MissionMsg::Event(e) => self.mission_event(e),
            MissionMsg::Done(result) => self.mission_done(result),
        }
    }

    fn mission_prepared(&mut self, copy: PathBuf, carried: magi_mission::Carried, created: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        if created {
            m.note(vec![Seg::new(
                "no git here: magi made a local repository with a first commit (credential files left out)",
                Ink::Accent,
            )]);
            self.session.branch = magi_git::branch(&self.session.cwd);
        }
        if !carried.paths.is_empty() {
            let n = carried.paths.len();
            m.note(vec![Seg::new(
                format!("the copy has the project as it is: {n} uncommitted {} came along", plural(n, "change")),
                Ink::Muted,
            )]);
        }
        if !carried.left.is_empty() {
            m.note(vec![Seg::new(
                format!("kept out of the copy (credentials or not a file): {}", some_paths(&carried.left)),
                Ink::Accent,
            )]);
        }
        m.copy = Some(copy);
    }

    fn mission_event(&mut self, e: Event) {
        let archive = self.archive();
        let Some(m) = self.mission.as_mut() else { return };
        match e {
            Event::Phase(phase, round) => {
                m.round = round;
                m.stage = match phase {
                    Phase::Casting => Stage::Casting,
                    Phase::Exploring => Stage::Exploring,
                    Phase::Planning => Stage::Planning,
                    Phase::Writing | Phase::Fixing => Stage::Writing,
                    Phase::Testing => Stage::Testing,
                    Phase::Reviewing => Stage::Reviewing,
                    Phase::Supervising => Stage::Supervising,
                };
                if phase == Phase::Fixing {
                    m.note(vec![Seg::new(format!("round {round}: fixing what tests and reviews found"), Ink::Soft)]);
                }
            }
            Event::Cast(c) => {
                m.note(vec![
                    Seg::new(format!("a {} request, archangels by {}", c.size.label(), c.by), Ink::Text).bold(),
                    Seg::new(if c.reason.is_empty() { String::new() } else { format!(": {}", c.reason) }, Ink::Soft),
                ]);
                let mut seats = Vec::new();
                for a in c.crew.all() {
                    if !seats.is_empty() {
                        seats.push(Seg::new(" · ", Ink::Muted));
                    }
                    seats.push(Seg::new(a.angel.name(), Ink::Who(Responder::Node(a.id()))).bold());
                    seats.push(Seg::new(format!(" {}", a.node.backend.label()), Ink::Soft));
                }
                m.note(seats);
                if c.crew.same_family() {
                    m.note(vec![Seg::new(
                        "writer and reviewer are of the same family: the cross-check is worth less",
                        Ink::Accent,
                    )]);
                }
                if let Some(place) = c.place {
                    self.usage.count(place);
                }
                // The kind is known: the mission takes its id in the archive.
                m.kind = Some(c.kind);
                if m.name.is_none()
                    && let Some(a) = &archive
                {
                    match a.reserve(c.kind, m.started_at) {
                        Ok(id) => {
                            m.note(vec![
                                Seg::new(format!("named {id}"), Ink::Accent).bold(),
                                Seg::new(format!(" · {}", c.kind.about()), Ink::Soft),
                            ]);
                            self.screen.log(vec![Seg::new(format!("任務 {id} · {}", c.kind.about()), Ink::Soft)]);
                            m.name = Some(id);
                        }
                        Err(e) => m.note(vec![Seg::new(format!("no id in the archive: {e}"), Ink::Accent)]),
                    }
                }
                m.casting = Some(*c);
            }
            Event::Agent(e) => {
                if let Some(place) = m.agent_event(e) {
                    self.usage.count(place);
                }
            }
            Event::Explored(f) => {
                let mut segs = who(Angel::Uriel, f.by);
                segs.push(Seg::new(
                    format!(" explored {}: {}", f.focus, magi_text::one_line(&f.summary, 240)),
                    Ink::Soft,
                ));
                m.note(segs);
                m.findings.push(f);
            }
            Event::Planned { by, plan } => {
                let mut segs = who(Angel::Gabriel, by);
                let parts =
                    if plan.parts.len() > 1 { format!(" in {} parts", plan.parts.len()) } else { String::new() };
                segs.push(Seg::new(format!(" planned {} steps{parts}", plan.steps()), Ink::Soft));
                m.note(segs);
                m.plan = Some(plan);
                m.show(Tab::Plan);
            }
            Event::PlanFailed { error } => {
                let why = magi_text::one_line(&error, 200);
                m.note(vec![Seg::new(format!("no plan ({why}): the writer works from the request"), Ink::Accent)]);
            }
            // The models choose the names: cleaned before they reach the terminal.
            Event::Files(files) => {
                m.files = files.iter().map(|f| magi_text::one_line(f, 300)).collect();
                if !m.files.is_empty() && m.reviews.is_empty() {
                    m.show(Tab::Files);
                }
            }
            Event::Wrote { by, angel, summary, denied } => {
                let mut segs = who(angel, by);
                segs.push(Seg::new(format!(" {}", mission::headline(&summary)), Ink::Soft));
                if denied > 0 {
                    segs.push(Seg::new(format!(" · {denied} actions denied by the sandbox"), Ink::Privacy));
                }
                m.note(segs);
            }
            Event::Tested { by, trial, .. } => {
                let ink = match (trial.ran, trial.passed) {
                    (false, _) => Ink::Accent,
                    (true, true) => Ink::Good,
                    (true, false) => Ink::Alert,
                };
                let mut segs = who(Angel::Remiel, by);
                segs.push(Seg::new(format!(" {}", trial.label()), ink).bold());
                segs.push(Seg::new(format!(" · {}", magi_text::one_line(&trial.summary, 240)), Ink::Soft));
                m.note(segs);
                m.trial = Some(trial);
            }
            Event::TestFailed { error, .. } => {
                let why = magi_text::one_line(&error, 200);
                m.note(vec![Seg::new(format!("no report on the tests: {why}"), Ink::Accent)]);
                m.trial = None;
            }
            Event::Reviewed { by, round, review } => {
                let mut segs = who(Angel::Raguel, by);
                segs.push(
                    Seg::new(
                        format!(" {} {}", review.verdict.kanji(), review.verdict.label().to_lowercase()),
                        verdict_ink(review.verdict),
                    )
                    .bold(),
                );
                segs.push(Seg::new(format!(" · {}", count_issues(&review)), Ink::Soft));
                m.note(segs);
                m.reviews.push((round, by, review));
                m.show(Tab::Review);
            }
            Event::ReviewFailed { by, error, .. } => {
                let mut segs = who(Angel::Raguel, by);
                segs.push(Seg::new(format!(" gave no ruling: {}", magi_text::one_line(&error, 200)), Ink::Alert));
                m.note(segs);
            }
            Event::Alarms(alarms) => {
                m.note(vec![seele_name(), Seg::new(format!(" wakes: {}", seele::describe(&alarms)), Ink::Soft)]);
                let names = alarms.iter().map(|a| a.trigger.label()).collect::<Vec<_>>().join(", ");
                self.screen.log(vec![seele_name(), Seg::new(format!(" wakes · {names}"), Ink::Soft)]);
                self.supervisor.lamp = Lamp::Reviewing;
                m.alarms = alarms;
            }
            Event::Ruled { ruling, place } => {
                let ink = if ruling.is_veto() { Ink::Seele } else { Ink::Good };
                m.note(vec![
                    seele_name(),
                    Seg::new(format!(" {} {}", ruling.kanji(), ruling.label().to_lowercase()), ink).bold(),
                    Seg::new(format!(": {}", ruling.reason()), Ink::Soft),
                ]);
                self.usage.count(place);
                self.supervisor.lamp = if ruling.is_veto() { Lamp::Vetoed } else { Lamp::Passed };
                if ruling.is_veto() {
                    self.supervisor.vetoes += 1;
                }
                m.ruling = Some(ruling);
            }
        }
    }

    fn mission_done(&mut self, result: Result<Box<(Report, Worktree)>, String>) {
        let Some(m) = self.mission.as_mut() else { return };
        let label = m.label();
        match result {
            Ok(done) => {
                let (report, worktree) = *done;
                m.worktree = Some(worktree);
                m.stage = Stage::Ready;
                m.ended = Some(m.started.elapsed());
                m.diff = mission::diff::lines(&report.snapshot.text(), DIFF_BYTES);
                let ink = if report.clean_approval() { Ink::Good } else { Ink::Accent };
                let stat = report.stat();
                m.note(vec![Seg::new(format!("ready · {stat}"), ink).bold()]);
                m.report = Some(report);
                self.screen.push(
                    Row::new(vec![
                        Seg::new("任務 ", Ink::Accent).bold(),
                        Seg::new(format!("mission {label} ready"), ink).bold(),
                        Seg::new(format!(" · {stat} · F3 to decide"), Ink::Soft),
                    ])
                    .gutter(ink),
                );
                self.screen.log(vec![Seg::new(format!("任務 {label} ready"), ink)]);
                // It opens by itself only if the user is not doing something else.
                let idle = self.editor.is_empty() && self.running.is_none() && self.deliberation.is_none();
                if idle && let Some(m) = self.mission.as_mut() {
                    m.open = true;
                }
            }
            Err(e) => {
                let (cancelled, brief) = (m.cancelling(), m.brief.clone());
                let writer = m.casting.as_ref().map(|c| c.crew.michael.id().name()).unwrap_or("the writer");
                let Some(m) = self.mission.take() else { return };
                let outcome = self.mission_failed(&label, &e, cancelled, &brief, writer);
                self.shelve(m, outcome);
            }
        }
    }

    /// Says why a mission did not get to the end, and returns it in a few words. The
    /// project is untouched and the copy is gone.
    fn mission_failed(&mut self, label: &str, e: &str, cancelled: bool, brief: &str, writer: &str) -> String {
        let say =
            |app: &mut App, text: String, ink: Ink, gutter: Ink| app.screen.push(Row::one(text, ink).gutter(gutter));
        if cancelled {
            let detail = if e == CANCELLED { String::new() } else { format!(" ({})", magi_text::one_line(e, 200)) };
            say(
                self,
                format!("mission {label} cancelled: copy removed, project untouched{detail}"),
                Ink::Muted,
                Ink::Muted,
            );
            self.screen.log(vec![Seg::new(format!("任務 {label} cancelled"), Ink::Soft)]);
            return format!("cancelled{detail}");
        }
        let refused = magi_backends::refused(e);
        let what = if refused { "stopped" } else { "failed" };
        say(self, format!("mission {label} {what}: {}", magi_text::one_line(e, 400)), Ink::Alert, Ink::Alert);
        if refused {
            say(
                self,
                "Often a false positive (cybersecurity, biology). Project untouched, copy removed.".into(),
                Ink::Soft,
                Ink::Alert,
            );
            say(
                self,
                format!("Rephrase the request, or give michael to another node than {writer} in [angels]."),
                Ink::Accent,
                Ink::Alert,
            );
        }
        self.screen.log(vec![Seg::new(format!("任務 {label} {what}"), Ink::Alert)]);
        // The request goes back to the command line, unless the user is typing something else.
        if self.editor.is_empty() {
            self.editor.set(format!(":mission {brief}"));
        }
        format!("{what}: {}", magi_text::one_line(e, 400))
    }

    /// The keys while the mission view is open.
    pub(super) fn on_mission_key(&mut self, key: Key) {
        if let Some(i) = self.reading {
            match (key, self.shelf.get_mut(i)) {
                (Key::Esc | Key::F(3), _) | (_, None) => self.reading = None,
                (key, Some(m)) => browse(m, key),
            }
            return;
        }
        let Some(m) = self.mission.as_mut() else { return };
        let confirmed = std::mem::take(&mut m.confirm);
        m.refused = false;
        match key {
            Key::Esc | Key::F(3) => m.open = false,
            Key::Char('x') if !confirmed => m.confirm = true,
            Key::Char('x') if m.running() => {
                m.cancel.store(true, Ordering::Relaxed);
                m.note(vec![Seg::new("cancelling: stopping the CLI and removing the copy", Ink::Alert)]);
            }
            Key::Char('x') => self.discard_mission(),
            Key::Char('a') if m.stage == Stage::Ready => {
                if m.report.as_ref().is_some_and(Report::clean_approval) {
                    self.apply_mission(false);
                } else {
                    m.refused = true;
                }
            }
            Key::Char('!') if m.stage == Stage::Ready => self.apply_mission(true),
            Key::Char('k') if m.stage == Stage::Ready => self.keep_mission(),
            key => browse(m, key),
        }
    }

    fn apply_mission(&mut self, forced: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        let (Some(report), Some(worktree)) = (m.report.as_ref(), m.worktree.as_ref()) else { return };
        let forced = forced && !report.clean_approval();
        match worktree.apply(&report.snapshot) {
            Ok(()) => {
                let Some(mut m) = self.mission.take() else { return };
                let Some(report) = m.report.as_ref() else { return };
                let ink = if forced { Ink::Accent } else { Ink::Good };
                let how = match report.objection() {
                    Some(why) if forced => format!(" although {why}"),
                    _ => String::new(),
                };
                let label = m.label();
                self.screen.push(
                    Row::new(vec![
                        Seg::new(format!("mission {label} applied{how}"), ink).bold(),
                        Seg::new(format!(" · {}", report.stat()), Ink::Soft),
                    ])
                    .gutter(ink),
                );
                self.screen.push(
                    Row::one("No commit was made: check with git diff, commit when you like.", Ink::Muted).gutter(ink),
                );
                self.screen
                    .log(vec![Seg::new(format!("任務 {label} applied{}", if forced { " (forced)" } else { "" }), ink)]);
                if let Some(worktree) = m.worktree.take() {
                    std::thread::spawn(move || {
                        let _ = worktree.remove();
                    });
                }
                self.session.branch = magi_git::branch(&self.session.cwd);
                self.shelve(m, format!("applied{how}"));
            }
            Err(e) => {
                m.note(vec![Seg::new(format!("it does not apply to the project as it is now: {e}"), Ink::Alert)]);
                m.note(vec![Seg::new(
                    "nothing was changed: k keeps the copy to merge it by hand, x discards it",
                    Ink::Soft,
                )]);
                m.choose(Tab::Activity);
                m.scroll = usize::MAX;
            }
        }
    }

    fn keep_mission(&mut self) {
        let Some(mut m) = self.mission.take() else { return };
        let Some(worktree) = m.worktree.take() else { return };
        let path = worktree.keep().display().to_string();
        for line in [
            format!("mission {}: the copy stays in {path}", m.label()),
            format!("to apply it:  git -C {path} diff HEAD | git apply"),
            format!("to remove it: git worktree remove --force {path}"),
        ] {
            self.screen.push(Row::one(line, Ink::Soft).gutter(Ink::Muted));
        }
        self.shelve(m, format!("kept: the copy stays in {path}"));
    }

    fn discard_mission(&mut self) {
        let Some(mut m) = self.mission.take() else { return };
        let text = format!("mission {} discarded: copy removed, project untouched", m.label());
        self.screen.push(Row::one(text, Ink::Muted).gutter(Ink::Muted));
        if let Some(worktree) = m.worktree.take() {
            std::thread::spawn(move || {
                let _ = worktree.remove();
            });
        }
        self.shelve(m, "discarded".into());
    }

    /// The archive, where the settings put it.
    fn archive(&self) -> Option<Archive> {
        self.cfg.mission.archive_dir().map(Archive::new)
    }

    /// A mission is over: it goes to the archive, and to the shelf for F3.
    fn shelve(&mut self, mut m: Mission, outcome: String) {
        m.closed = Some(outcome);
        m.ended.get_or_insert_with(|| m.started.elapsed());
        (m.open, m.confirm, m.refused) = (false, false, false);
        if let Some(a) = self.archive() {
            if m.name.is_none() {
                let kind = m.kind.unwrap_or_else(|| Kind::guess(&m.brief));
                m.name = a.reserve(kind, m.started_at).ok();
            }
            let agents: Vec<String> = m.agents.iter().map(agent_line).collect();
            let timeline: Vec<(SystemTime, String)> = m
                .timeline
                .iter()
                .map(|e| (e.at, e.row.segs.iter().map(|s| s.text.as_str()).collect::<String>()))
                .collect();
            let written = match &m.name {
                Some(id) => a.write(&m.record(id, &agents, &timeline)),
                None => Err("no free id".into()),
            };
            match written {
                Ok(_) => self.screen.log(vec![Seg::new(format!("任務 {} archived · F3", m.label()), Ink::Soft)]),
                Err(e) => self.screen.say(format!("◆ mission not archived: {e}"), Ink::Alert),
            }
        }
        self.shelf.push(m);
        if self.shelf.len() > SHELF {
            self.shelf.remove(0);
            self.reading = self.reading.and_then(|i| i.checked_sub(1));
        }
    }

    /// F3 without a mission at work: the last one that is over, also from an earlier session.
    pub(super) fn open_last_mission(&mut self) {
        if !self.shelf.is_empty() {
            self.reading = Some(self.shelf.len() - 1);
            return;
        }
        match self.archive().and_then(|a| a.list().into_iter().next()) {
            Some(e) => self.open_mission(&e.id),
            None => self.screen.log(vec![Seg::new("no mission yet · :mission <request>", Ink::Soft)]),
        }
    }

    /// `:missions <id>`: from the shelf, or read back from the archive.
    pub(super) fn open_mission(&mut self, id: &str) {
        let id = id.trim().to_ascii_lowercase();
        if let Some(i) = self.shelf.iter().rposition(|m| m.name.as_deref() == Some(id.as_str())) {
            self.reading = Some(i);
            return;
        }
        match self.archive().and_then(|a| a.load(&id)) {
            Some(stored) => {
                self.shelf.push(Mission::from_archive(stored));
                if self.shelf.len() > SHELF {
                    self.shelf.remove(0);
                }
                self.reading = Some(self.shelf.len() - 1);
            }
            None => self.screen.say(format!("no mission {id} in the archive · :missions lists them"), Ink::Muted),
        }
    }

    /// `:missions`: the latest ones, the newest first.
    pub(super) fn list_missions(&mut self) {
        let Some(a) = self.archive() else {
            self.screen.say("◆ no archive: HOME is not set", Ink::Alert);
            return;
        };
        let all = a.list();
        if all.is_empty() {
            self.screen.say("no mission yet · :mission <request>", Ink::Muted);
            return;
        }
        for e in all.iter().take(20) {
            let stat = if e.stat.is_empty() { String::new() } else { format!(" · {}", e.stat) };
            self.screen.push(
                Row::new(vec![
                    Seg::new(format!("{:<14}", e.id), Ink::Accent).bold(),
                    Seg::new(magi_text::one_line(&e.outcome, 60), Ink::Soft),
                    Seg::new(stat, Ink::Muted),
                    Seg::new(format!("  {}", magi_text::one_line(&e.brief, 70)), Ink::Text),
                ])
                .hang(16),
            );
        }
        let more = if all.len() > 20 { format!("{} more · ", all.len() - 20) } else { String::new() };
        self.screen.say(
            format!("{more}:missions <id> opens one · F3 the last · everything is in {}", a.dir().display()),
            Ink::Muted,
        );
    }

    /// Before leaving: a running mission is cancelled (and its copy removed), a
    /// ready one leaves its copy. Either way it is archived. Returns what to tell the user.
    pub fn shutdown(&mut self) -> Vec<String> {
        let Some(mut m) = self.mission.take() else { return Vec::new() };
        let label = m.label();
        if let Some(worktree) = m.worktree.take() {
            let path = worktree.keep();
            self.shelve(m, format!("left when magi closed: the copy stays in {}", path.display()));
            return vec![format!("magi: the copy of mission {label} stays in {}", path.display())];
        }
        m.cancel.store(true, Ordering::Relaxed);
        // Wait for the thread to stop the CLI and remove the copy (a few seconds at most).
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Msg::Mission { msg: MissionMsg::Done(result), .. }) => {
                    // Finished just as you were leaving: it was running, so the copy goes as promised.
                    if let Ok(done) = result {
                        let _ = done.1.remove();
                    }
                    self.shelve(m, "cancelled when magi closed".into());
                    return vec![format!("magi: mission {label} cancelled")];
                }
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        let dir = self.cfg.mission.dir().map(|d| d.display().to_string()).unwrap_or_default();
        self.shelve(m, format!("interrupted when magi closed; if a copy is left, it is in {dir}"));
        vec![format!("magi: mission {label} interrupted; if a copy is left, it is in {dir}")]
    }
}

/// The keys that only move around the pages, for a mission at work or over.
fn browse(m: &mut Mission, key: Key) {
    match key {
        Key::Tab | Key::Right => m.choose(m.tab.step(1)),
        Key::Left => m.choose(m.tab.step(-1)),
        Key::Char(c @ '1'..='6') => m.choose(Tab::ALL[c as usize - '1' as usize]),
        Key::Char('d') => m.choose(Tab::Diff),
        Key::Down => m.scroll = m.scroll.saturating_add(1),
        Key::Up => m.scroll = m.scroll.saturating_sub(1),
        Key::PageDown | Key::Char(' ') => m.scroll = m.scroll.saturating_add(15),
        Key::PageUp => m.scroll = m.scroll.saturating_sub(15),
        Key::Home => m.scroll = 0,
        Key::End => m.scroll = usize::MAX,
        _ => {}
    }
}

/// `MICHAEL of MELCHIOR-1 (claude opus) · the code · 02:14`, with the error if any.
fn agent_line(a: &AgentRun) -> String {
    let d = a.elapsed();
    let error = a.error.as_ref().map(|e| format!(" · error: {e}")).unwrap_or_default();
    format!(
        "{} of {} ({}) · {} · {:02}:{:02}{error}",
        a.angel.name(),
        a.node.name(),
        a.model,
        a.task,
        d.as_secs() / 60,
        d.as_secs() % 60
    )
}
