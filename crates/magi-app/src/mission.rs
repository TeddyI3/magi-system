//! Missions in the app. `:mission request` starts, in a thread, the copy of the
//! project and [`magi_mission::run`]; the events feed the mission view (F3).
//! At the end the user decides: apply, keep the copy, discard. Nothing enters
//! the project by itself, and never as a commit.

use super::view::{Ink, LogEntry, Row, Seg};
use super::{App, Key, Lamp, Msg};
use magi_angels::{AgentEvent, Angel};
use magi_council::NodeId;
use magi_council::engine::Responder;
use magi_council::seele::{self, Alarm, Ruling};
use magi_mission::diff::DiffLine;
use magi_mission::review::strictest;
use magi_mission::{
    self as mission, CANCELLED, Casting, Event, Finding, Phase, Plan, Report, Review, Severity, Team, Trial, Verdict,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

/// How much of the diff the view holds, at most.
const DIFF_BYTES: usize = 2_000_000;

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
    Prepared { copy: PathBuf, dirty: bool },
    Event(Event),
    Done(Result<Box<Report>, String>),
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
    pub id: u32,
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
    /// The project had uncommitted changes, which the copy does not have.
    pub dirty: bool,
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
        self.stage != Stage::Ready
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

impl App {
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
        let id = self.next_mission;
        self.next_mission += 1;
        self.screen.push(
            Row::new(vec![
                Seg::new("任務 ", Ink::Accent).bold(),
                Seg::new(format!("mission #{id:04} started"), Ink::Text),
                Seg::new(" · F3 opens it", Ink::Muted),
            ])
            .gutter(Ink::Accent),
        );
        self.screen.log(vec![Seg::new("任務 ", Ink::Accent), Seg::new(format!("#{id:04} started"), Ink::Soft)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let team = Team {
            nodes: self.nodes.clone(),
            choir: self.choir.clone(),
            seele: self.supervisor.seele.clone(),
            cfg: self.cfg.clone(),
        };
        let (tx, cwd, flag, text) = (self.tx.clone(), self.session.cwd.clone(), cancel.clone(), brief.clone());
        std::thread::spawn(move || {
            let send = |msg: MissionMsg| {
                let _ = tx.send(Msg::Mission { id, msg });
            };
            let prepared = match mission::prepare(&cwd, &parent) {
                Ok(p) => p,
                Err(e) => return send(MissionMsg::Done(Err(e))),
            };
            send(MissionMsg::Prepared { copy: prepared.worktree.path().to_path_buf(), dirty: prepared.dirty });
            let tx_events = std::sync::Mutex::new(tx.clone());
            let emit = move |e: Event| {
                if let Ok(t) = tx_events.lock() {
                    let _ = t.send(Msg::Mission { id, msg: MissionMsg::Event(e) });
                }
            };
            let result = mission::run(&text, prepared.worktree, &team, &flag, &emit);
            send(MissionMsg::Done(result.map(Box::new)));
        });
        let mut m = Mission {
            id,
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
            dirty: false,
            files: Vec::new(),
            trial: None,
            reviews: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            timeline: Vec::new(),
            report: None,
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
            if let MissionMsg::Done(Ok(report)) = msg {
                let _ = report.worktree.remove();
            }
            return;
        }
        match msg {
            MissionMsg::Prepared { copy, dirty } => self.mission_prepared(copy, dirty),
            MissionMsg::Event(e) => self.mission_event(e),
            MissionMsg::Done(result) => self.mission_done(result),
        }
    }

    fn mission_prepared(&mut self, copy: PathBuf, dirty: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        if dirty {
            m.note(vec![Seg::new(
                "the project has uncommitted changes: the copy starts from the last commit and does not have them",
                Ink::Accent,
            )]);
        }
        m.dirty = dirty;
        m.copy = Some(copy);
    }

    fn mission_event(&mut self, e: Event) {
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

    fn mission_done(&mut self, result: Result<Box<Report>, String>) {
        let Some(m) = self.mission.as_mut() else { return };
        let id = m.id;
        match result {
            Ok(report) => {
                m.stage = Stage::Ready;
                m.ended = Some(m.started.elapsed());
                m.diff = mission::diff::lines(&report.snapshot.text(), DIFF_BYTES);
                let ink = if report.clean_approval() { Ink::Good } else { Ink::Accent };
                let stat = report.stat();
                m.note(vec![Seg::new(format!("ready · {stat}"), ink).bold()]);
                m.report = Some(*report);
                self.screen.push(
                    Row::new(vec![
                        Seg::new("任務 ", Ink::Accent).bold(),
                        Seg::new(format!("mission #{id:04} ready"), ink).bold(),
                        Seg::new(format!(" · {stat} · F3 to decide"), Ink::Soft),
                    ])
                    .gutter(ink),
                );
                self.screen.log(vec![Seg::new(format!("任務 #{id:04} ready"), ink)]);
                // It opens by itself only if the user is not doing something else.
                let idle = self.editor.is_empty() && self.running.is_none() && self.deliberation.is_none();
                if idle && let Some(m) = self.mission.as_mut() {
                    m.open = true;
                }
            }
            Err(e) => {
                let (cancelled, brief) = (m.cancelling(), m.brief.clone());
                let writer = m.casting.as_ref().map(|c| c.crew.michael.id().name()).unwrap_or("the writer");
                self.mission = None;
                self.mission_failed(id, &e, cancelled, &brief, writer);
            }
        }
    }

    /// Says why a mission did not get to the end. The project is untouched and the copy is gone.
    fn mission_failed(&mut self, id: u32, e: &str, cancelled: bool, brief: &str, writer: &str) {
        let say =
            |app: &mut App, text: String, ink: Ink, gutter: Ink| app.screen.push(Row::one(text, ink).gutter(gutter));
        if cancelled {
            let detail = if e == CANCELLED { String::new() } else { format!(" ({})", magi_text::one_line(e, 200)) };
            say(
                self,
                format!("mission #{id:04} cancelled: copy removed, project untouched{detail}"),
                Ink::Muted,
                Ink::Muted,
            );
            self.screen.log(vec![Seg::new(format!("任務 #{id:04} cancelled"), Ink::Soft)]);
            return;
        }
        let refused = magi_backends::refused(e);
        let what = if refused { "stopped" } else { "failed" };
        say(self, format!("mission #{id:04} {what}: {}", magi_text::one_line(e, 400)), Ink::Alert, Ink::Alert);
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
        self.screen.log(vec![Seg::new(format!("任務 #{id:04} {what}"), Ink::Alert)]);
        // The request goes back to the command line, unless the user is typing something else.
        if self.editor.is_empty() {
            self.editor.set(format!(":mission {brief}"));
        }
    }

    /// The keys while the mission view is open.
    pub(super) fn on_mission_key(&mut self, key: Key) {
        let Some(m) = self.mission.as_mut() else { return };
        let confirmed = std::mem::take(&mut m.confirm);
        m.refused = false;
        match key {
            Key::Esc | Key::F(3) => m.open = false,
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
            _ => {}
        }
    }

    fn apply_mission(&mut self, forced: bool) {
        let Some(report) = self.mission.as_ref().and_then(|m| m.report.as_ref()) else { return };
        let forced = forced && !report.clean_approval();
        match report.worktree.apply(&report.snapshot) {
            Ok(()) => {
                let Some(m) = self.mission.take() else { return };
                let Some(report) = m.report else { return };
                let ink = if forced { Ink::Accent } else { Ink::Good };
                let how = match report.objection() {
                    Some(why) if forced => format!(" although {why}"),
                    _ => String::new(),
                };
                self.screen.push(
                    Row::new(vec![
                        Seg::new(format!("mission #{:04} applied{how}", m.id), ink).bold(),
                        Seg::new(format!(" · {}", report.stat()), Ink::Soft),
                    ])
                    .gutter(ink),
                );
                self.screen.push(
                    Row::one("No commit was made: check with git diff, commit when you like.", Ink::Muted).gutter(ink),
                );
                self.screen.log(vec![Seg::new(
                    format!("任務 #{:04} applied{}", m.id, if forced { " (forced)" } else { "" }),
                    ink,
                )]);
                std::thread::spawn(move || {
                    let _ = report.worktree.remove();
                });
                self.session.branch = magi_git::branch(&self.session.cwd);
            }
            Err(e) => {
                if let Some(m) = self.mission.as_mut() {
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
    }

    fn keep_mission(&mut self) {
        let Some(m) = self.mission.take() else { return };
        let Some(report) = m.report else { return };
        let path = report.worktree.keep().display().to_string();
        for line in [
            format!("mission #{:04}: the copy stays in {path}", m.id),
            format!("to apply it:  git -C {path} diff HEAD | git apply"),
            format!("to remove it: git worktree remove --force {path}"),
        ] {
            self.screen.push(Row::one(line, Ink::Soft).gutter(Ink::Muted));
        }
    }

    fn discard_mission(&mut self) {
        let Some(m) = self.mission.take() else { return };
        let text = format!("mission #{:04} discarded: copy removed, project untouched", m.id);
        self.screen.push(Row::one(text, Ink::Muted).gutter(Ink::Muted));
        if let Some(report) = m.report {
            std::thread::spawn(move || {
                let _ = report.worktree.remove();
            });
        }
    }

    /// Before leaving: a running mission is cancelled (and its copy removed), a
    /// ready one leaves its copy. Returns what to tell the user.
    pub fn shutdown(&mut self) -> Vec<String> {
        let Some(m) = self.mission.take() else { return Vec::new() };
        if let Some(report) = m.report {
            let path = report.worktree.keep();
            return vec![format!("magi: the copy of mission #{:04} stays in {}", m.id, path.display())];
        }
        m.cancel.store(true, Ordering::Relaxed);
        // Wait for the thread to stop the CLI and remove the copy (a few seconds at most).
        let deadline = Instant::now() + Duration::from_secs(8);
        while Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Msg::Mission { msg: MissionMsg::Done(result), .. }) => {
                    // Finished just as you were leaving: it was running, so the copy goes as promised.
                    if let Ok(report) = result {
                        let _ = report.worktree.remove();
                    }
                    return vec![format!("magi: mission #{:04} cancelled", m.id)];
                }
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        let dir = self.cfg.mission.dir().map(|d| d.display().to_string()).unwrap_or_default();
        vec![format!("magi: mission #{:04} interrupted; if a copy is left, it is in {dir}", m.id)]
    }
}
