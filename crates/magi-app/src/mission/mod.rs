//! Missions in the app. `:mission request` (or `:test`, `:audit`) starts, in a thread, the
//! copy of the project and [`magi_mission::run`]; the events feed the mission view (F3).
//! When an archangel asks something the mission waits: a digit in the view, or `:answer`.
//! At the end the user decides: apply, keep the copy, discard, or have what is left fixed.
//! Nothing enters the project by itself, and never as a commit. When no file changed (most
//! audits, some tests) there is nothing to decide: the mission ends in its report.
//!
//! However it ends, a mission goes to the shelf and to the archive
//! ([`magi_mission::archive`]) under its id (`dev_261218`): F3 opens the last one again,
//! `:missions` lists them all, `:missions <id>` opens one, from this session or an
//! earlier one.
//!
//! - `story`: what happens on the way, as state and as lines of the activity; the
//!   commands without a TUI (`magi --mission`) use it too
//! - `events`: how a mission starts, and what the shell does with what comes back
//! - `decide`: the keys of the view, and the user's decision
//! - `shelf`: the missions that are over

mod decide;
mod events;
mod shelf;
mod story;

use super::view::{Ink, LogEntry, Seg};
use magi_angels::Angel;
use magi_council::NodeId;
use magi_council::seele::{Alarm, Ruling};
use magi_mission::archive;
use magi_mission::diff::{self, DiffLine};
use magi_mission::record::{Part, Record};
use magi_mission::register;
use magi_mission::review::strictest;
use magi_mission::{
    Brief, Casting, Course, Event, Finding, Kind, Left, Plan, Question, Report, Review, Settled, Tokens, Trial,
    Verdict, Worktree,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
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
    /// The auditors examine the project.
    Auditing,
    /// Each auditor checks what another found.
    Checking,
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

    /// The parts of the mission's record that this page shows. The diff is a patch.
    fn parts(self) -> &'static [Part] {
        match self {
            Tab::Activity => &[Part::Activity],
            Tab::Angels => &[Part::Casting, Part::Agents],
            Tab::Plan => &[Part::Settled, Part::Plan, Part::Exploration],
            Tab::Files => &[Part::Files],
            Tab::Review => {
                &[Part::Audit, Part::Troubles, Part::Seele, Part::Notes, Part::Tests, Part::Reviews, Part::Work]
            }
            Tab::Diff => &[],
        }
    }
}

/// What arrives from the mission's thread.
pub enum MissionMsg {
    Prepared {
        copy: PathBuf,
        carried: magi_mission::Carried,
        created: bool,
    },
    Event(Event),
    Done(Result<Box<(Report, Worktree)>, String>),
    /// One more round on a work that was ready: if it did not go, the work is as it was.
    Again(Box<(Report, Worktree)>, Result<(), String>),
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
    pub tokens: Tokens,
}

impl AgentRun {
    pub fn at_work(&self) -> bool {
        self.took.is_none()
    }

    pub fn elapsed(&self) -> Duration {
        self.took.unwrap_or_else(|| self.started.elapsed())
    }

    /// `MICHAEL of MELCHIOR-1 (claude opus) · the code · 02:14 · 12.3k in · 850 out`, with
    /// the error if any.
    fn line(&self) -> String {
        let d = self.elapsed().as_secs();
        let tokens = if self.tokens.is_zero() { String::new() } else { format!(" · {}", self.tokens.label()) };
        let error = self.error.as_ref().map(|e| format!(" · error: {e}")).unwrap_or_default();
        let (angel, node) = (self.angel.name(), self.node.name());
        format!("{angel} of {node} ({}) · {} · {:02}:{:02}{tokens}{error}", self.model, self.task, d / 60, d % 60)
    }
}

pub struct Mission {
    /// For the messages of the mission's thread.
    pub id: u32,
    /// The id in the archive (`dev_261218`), once the kind is known.
    pub name: Option<String>,
    pub kind: Option<Kind>,
    /// What the user said it is for (`:test`, `:audit`), before Metatron reads it.
    asked: Option<Course>,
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
    /// What every call cost together, Metatron's and SEELE's aside.
    pub tokens: Tokens,
    pub findings: Vec<Finding>,
    /// What an archangel asks: the mission waits for the user.
    pub question: Option<Question>,
    /// The answer Enter would give, from 0: at first what the archangel would do.
    pub picked: usize,
    /// Where the answer goes, as long as somebody may be waiting for one.
    answers: Option<Sender<String>>,
    /// What the archangels lacked, and how it was settled.
    pub settled: Vec<Settled>,
    pub plan: Option<Plan>,
    /// The folder of the copy, once it exists.
    pub copy: Option<PathBuf>,
    /// The files changed so far, while the writer works.
    pub files: Vec<String>,
    /// The last report on the tests.
    pub trial: Option<Trial>,
    /// Every review with its round, oldest first.
    pub reviews: Vec<(u8, NodeId, Review)>,
    /// What the auditors brought back so far; the whole audit is in the report.
    pub audited: Vec<magi_mission::audit::Report>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// What happened, and when.
    pub timeline: Vec<LogEntry>,
    pub report: Option<Report>,
    /// The copy that holds the work, while the user decides.
    worktree: Option<Worktree>,
    /// The request as the models read it, to take the work up again.
    task: Option<Brief>,
    /// The work was ready, and one more round is under way.
    pub again: bool,
    pub diff: Vec<DiffLine>,
    /// The patch of a mission of an earlier session; otherwise it is in the report.
    patch: String,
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
    /// `asked` is the course the user named (`:test`, `:audit`), if any.
    pub fn new(id: u32, brief: String, project: PathBuf, asked: Option<Course>) -> Mission {
        Mission {
            id,
            name: None,
            kind: None,
            asked,
            closed: None,
            record: Vec::new(),
            project,
            started_at: SystemTime::now(),
            brief,
            stage: Stage::Preparing,
            round: 1,
            rounds: 1,
            started: Instant::now(),
            ended: None,
            casting: None,
            agents: Vec::new(),
            tokens: Tokens::default(),
            findings: Vec::new(),
            question: None,
            picked: 0,
            answers: None,
            settled: Vec::new(),
            plan: None,
            copy: None,
            files: Vec::new(),
            trial: None,
            reviews: Vec::new(),
            audited: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            timeline: Vec::new(),
            report: None,
            worktree: None,
            task: None,
            again: false,
            diff: Vec::new(),
            patch: String::new(),
            open: false,
            tab: Tab::Activity,
            tab_chosen: false,
            scroll: 0,
            confirm: false,
            refused: false,
            cancel: Arc::new(AtomicBool::new(false)),
        }
    }

    /// A mission read back from the archive: its report and its diff.
    fn from_archive(stored: archive::Stored) -> Mission {
        let e = stored.entry;
        let patch = String::from_utf8_lossy(&stored.patch).into_owned();
        Mission {
            name: Some(e.id),
            closed: Some(e.outcome),
            record: stored.report.lines().map(String::from).collect(),
            started_at: e.started.unwrap_or(SystemTime::UNIX_EPOCH),
            stage: Stage::Ready,
            ended: Some(e.took.unwrap_or_default()),
            diff: if patch.is_empty() { Vec::new() } else { diff::lines(&patch, DIFF_BYTES) },
            patch,
            tab_chosen: true,
            ..Mission::new(0, e.brief, PathBuf::from(e.project), None)
        }
    }

    pub fn running(&self) -> bool {
        self.stage != Stage::Ready && self.closed.is_none()
    }

    /// Stops it. Whoever was waiting for an answer waits no more.
    fn stop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
        (self.question, self.answers) = (None, None);
    }

    fn pick(&mut self, i: usize) {
        if self.question.as_ref().is_some_and(|q| i < q.options.len()) {
            self.picked = i;
        }
    }

    /// The user has answered: the mission goes on.
    fn answer(&mut self, answer: String) {
        self.question = None;
        if let Some(to) = &self.answers {
            let _ = to.send(answer);
        }
    }

    /// What one more round would do, once the work is ready and something stands in its way.
    pub fn left(&self) -> Option<Left> {
        let ready = self.stage == Stage::Ready && self.worktree.is_some();
        self.report.as_ref().filter(|_| ready).and_then(Report::left)
    }

    /// What it is for: as the user said, as Metatron understood, or something to make.
    pub fn course(&self) -> Course {
        let read = self.casting.as_ref().map(|c| c.reading.course);
        read.or(self.asked).unwrap_or(Course::Create)
    }

    /// The kind, or what the words say when Metatron never got to it.
    fn sort(&self) -> Kind {
        self.kind.unwrap_or_else(|| Kind::guess(&self.brief))
    }

    /// `dev_261218`, or a placeholder until Metatron has said what the mission is.
    pub fn label(&self) -> String {
        self.name.clone().unwrap_or_else(|| "(being named)".into())
    }

    /// The line that asks for it again.
    fn command(&self) -> String {
        register::command(self.asked, &self.project, &self.brief)
    }

    /// Does `job` with everything there is to tell about it.
    fn told<T>(&self, id: &str, job: impl FnOnce(&Record) -> T) -> T {
        let agents: Vec<String> = self.agents.iter().map(AgentRun::line).collect();
        let timeline: Vec<(SystemTime, String)> = self.timeline.iter().map(|e| (e.at, e.row.text())).collect();
        job(&Record {
            id,
            kind: self.sort(),
            course: self.course(),
            brief: &self.brief,
            project: &self.project,
            started: self.started_at,
            took: self.elapsed(),
            outcome: self.closed.as_deref().unwrap_or("open"),
            casting: self.casting.as_ref(),
            agents: &agents,
            tokens: self.tokens,
            findings: &self.findings,
            settled: &self.settled,
            plan: self.plan.as_ref(),
            report: self.report.as_ref(),
            reviews: &self.reviews,
            trial: self.trial.as_ref(),
            alarms: &self.alarms,
            ruling: self.ruling.as_ref(),
            timeline: &timeline,
        })
    }

    /// The page that is open, as text to copy: Markdown as in the archive, the diff as a
    /// patch. An earlier session left only the whole report.
    pub fn page(&self) -> String {
        match (self.tab, &self.report) {
            (Tab::Diff, Some(r)) => r.snapshot.text(),
            (Tab::Diff, None) => self.patch.clone(),
            _ if !self.record.is_empty() => self.record.join("\n"),
            (tab, _) => self.told("", |r| r.parts(tab.parts())),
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

    /// How it went, in Markdown, without what led there: for whoever has no pages to turn.
    pub fn results(&self) -> String {
        const RESULTS: [Part; 9] = [
            Part::Audit,
            Part::Settled,
            Part::Work,
            Part::Tests,
            Part::Reviews,
            Part::Troubles,
            Part::Seele,
            Part::Notes,
            Part::Files,
        ];
        self.told("", |r| r.parts(&RESULTS))
    }

    /// `reviewing`; for the Raguels of an audit, `auditing` and then `checking`.
    pub fn verb(&self, a: Angel) -> &'static str {
        match self.stage {
            Stage::Auditing => "auditing",
            Stage::Checking => "checking",
            _ => a.doing(),
        }
    }

    /// The agents at work now.
    pub fn at_work(&self) -> impl Iterator<Item = &AgentRun> {
        self.agents.iter().filter(|a| a.at_work())
    }

    /// The archangels a node supplies here.
    pub fn angels_of(&self, id: NodeId) -> Vec<Angel> {
        self.casting.as_ref().map(|c| c.crew.angels_of(id)).unwrap_or_default()
    }

    /// Follows the mission, unless the user picked a page.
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

fn seele_name() -> Seg {
    Seg::new("SEELE", Ink::Seele).bold()
}

/// `3 changes`, `1 change`.
fn plural(n: usize, word: &str) -> String {
    if n == 1 { format!("1 {word}") } else { format!("{n} {word}s") }
}
