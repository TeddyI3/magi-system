//! Missions: the archangels ([`magi_angels`]) work on a request in a separate copy of the
//! project, and nothing enters the project without the user's yes. Used by the TUI
//! (`:mission`, `:test`, `:audit`) and by `magi --mission`, `--test`, `--audit`.
//!
//! 1. [`prepare`]: a copy of the project (git worktree) at the last commit, outside the project;
//! 2. METATRON reads the request and gives out the archangels, showing the advantage of
//!    each choice ([`magi_angels::cast`]; alone: [`dispatch`]);
//! 3. to **create** something:
//!    - Uriel explores: one or more scouts read the copy side by side;
//!    - Gabriel designs the solution, and splits a large one into parts;
//!    - Michael writes, one part after the other: only he changes the copy meanwhile;
//!    - Remiel writes the missing tests, and magi runs them;
//!    - Raguel reviews: one or two reviewers, side by side, read-only, from another family;
//!    - Raphael fixes what tests and reviews found, then tests and reviews again;
//! 4. to **test** something: Remiel tries it, magi runs the tests, Raguel checks the report;
//! 5. to **audit** something: the Raguels examine it side by side, then each checks what
//!    another found;
//! 6. SEELE is silent unless something is dangerous or went wrong, whatever it is;
//! 7. the user decides: apply (files only, no commit), keep the copy, discard, or have what
//!    is left fixed ([`again`]).
//!
//! On the way an archangel may lack something: then the mission asks the user, sends
//! somebody on the web, or gives the pen to somebody with a shell ([`needs`]).
//!
//! - [`archive`]: every mission stays readable once it is over (`dev_261218`)
//! - [`record`]: what a mission was, told in Markdown part by part
//! - [`register`]: what magi remembers of a project, out of the archive
//! - [`goal`]: what takes several missions, one step after the other
//! - [`inquiry`]: what needs no mission: a question, or a program to start
//! - `flow`: the course of a mission, `inspect`: that of an audit; `steer`: what happens between
//!   the phases
//! - [`scout`], [`plan`], [`trial`], [`review`], [`audit`]: what each archangel replies
//! - [`past`]: the problems that were known, in a new audit
//! - [`needs`]: what an archangel lacks, the questions to the user, and what was settled
//! - [`base`]: the missions on magi itself, and what its mistakes teach
//! - [`misread`]: the requests that magi took for something else, as the user says
//! - [`errand`]: what no mission can do, commit and push, and the commands that do it
//! - `wire`: the few words they use among themselves
//! - `note`: what whoever takes over the work is told about it
//! - [`memory`]: the notes that last, from one mission to the next
//! - `bench`: where magi runs the tests
//! - [`diff`]: added lines, excerpts and statistics
//! - `prompts`: the texts for the archangels
//! - `mock`: the archangels without models, for the demo and the tests

pub mod archive;
pub mod audit;
pub mod base;
mod bench;
pub mod diff;
pub mod errand;
mod flow;
pub mod goal;
pub mod guide;
pub mod inquiry;
mod inspect;
pub mod memory;
pub mod misread;
mod mock;
pub mod needs;
mod note;
pub mod past;
pub mod plan;
mod prompts;
pub mod record;
pub mod register;
pub mod review;
pub mod scout;
mod steer;
pub mod trial;
mod wire;

pub use audit::Audit;
pub use goal::{Goal, Step};
pub use guide::{Brief, Guide};
pub use inquiry::{Inquiry, Proposal, Sent, Told};
pub use magi_angels::{Agent, AgentEvent, Analysis, Angel, Casting, Choir, Course, Crew, Kind, Move};
pub use magi_git::{Carried, FileStat, Snapshot, Worktree};
pub use needs::{Question, Settled};
pub use plan::{Part, Plan};
pub use register::Register;
pub use review::{Issue, Review, Severity, Verdict};
pub use scout::Finding;
pub use trial::{Outcome, Trial};

pub use magi_backends::Tokens;

use flow::Scene;
use magi_backends::Place;
use magi_config::Config;
use magi_council::seele::{Alarm, Ruling, Seele};
use magi_council::{Node, NodeId};
use magi_text as text;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

/// The error of a mission stopped by the user.
pub const CANCELLED: &str = "mission cancelled";

/// Whoever follows a mission is told what happens.
pub type Emit<'a> = &'a (dyn Fn(Event) + Sync);
/// Whoever follows a mission answers for the user: one of the answers or other words
/// ([`Question::read`]). It may wait as long as it takes; `None` when there is nobody to ask.
pub type Ask<'a> = &'a (dyn Fn(&Question) -> Option<String> + Sync);

/// Who can take part, and by which rules.
#[derive(Clone)]
pub struct Team {
    pub nodes: [Node; 3],
    pub choir: Choir,
    pub seele: Seele,
    pub cfg: Config,
}

/// The sentence that sums up a summary: what was done, if it says so (`did: …`), or the
/// first line with real text, without markdown marks (a title such as "**Summary**" says
/// nothing).
pub fn headline(summary: &str) -> String {
    let plain =
        |l: &str| l.replace("**", "").replace('`', "").trim_start_matches(['#', '-', '*', ' ']).trim().to_string();
    let lines: Vec<String> = summary.lines().map(plain).filter(|l| !l.is_empty()).collect();
    let did = lines.iter().find_map(|l| l.strip_prefix("did:").map(str::trim)).filter(|l| !l.is_empty());
    did.or_else(|| lines.iter().map(String::as_str).find(|l| l.chars().count() >= 30 && !l.ends_with(':')))
        .or(lines.first().map(String::as_str))
        .map(|l| text::one_line(l, 200))
        .unwrap_or_else(|| "(no summary)".to_string())
}

/// The working copy, and what it took from the project besides the last commit: the
/// uncommitted changes and new files, except those that usually hold credentials.
pub struct Prepared {
    pub worktree: Worktree,
    pub carried: Carried,
    /// The folder had no repository, or one without commits: magi made it (local only).
    pub created: bool,
}

/// Creates the copy of the project that contains `cwd` inside `parent`.
pub fn prepare(cwd: &Path, parent: &Path) -> Result<Prepared, String> {
    let created = match magi_git::toplevel(cwd) {
        Some(repo) => magi_git::init(&repo, &|p: &str| !magi_router::secret_file(p))?,
        None => {
            refuse_as_project(cwd)?;
            magi_git::init(cwd, &|p: &str| !magi_router::secret_file(p))?
        }
    };
    let repo = magi_git::toplevel(cwd).ok_or("git did not make a repository here")?;
    let stem: String = repo
        .file_name()
        .map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect())
        .unwrap_or_default();
    let stem = if stem.is_empty() { "project".to_string() } else { stem.chars().take(40).collect() };
    let name = format!("{stem}-{}", &text::ids::random_hex()[..8]);
    let (worktree, carried) = Worktree::create(&repo, parent, &name, &|p: &str| !magi_router::secret_file(p))?;
    Ok(Prepared { worktree, carried, created })
}

/// Folders magi does not turn into a repository: `/` and the home folder hold
/// everything, and a mission there would copy all of it.
fn refuse_as_project(cwd: &Path) -> Result<(), String> {
    if !holds_everything(cwd) {
        return Ok(());
    }
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    Err(format!("magi does not make a repository of {}: cd into the folder the mission is about", cwd.display()))
}

/// `/` and the home folder, which are no project.
fn holds_everything(cwd: &Path) -> bool {
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).and_then(|h| h.canonicalize().ok());
    cwd.parent().is_none() || home.as_deref() == Some(cwd.as_path())
}

/// `128 files: 43 .rs, 9 .toml, 5 .md`: enough to tell what kind of project it is.
fn project_files(paths: &[String]) -> String {
    let mut by_ext: BTreeMap<String, usize> = BTreeMap::new();
    for p in paths {
        let name = p.rsplit('/').next().unwrap_or(p);
        let ext = name
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty())
            .map_or("(none)".into(), |(_, e)| format!(".{e}"));
        *by_ext.entry(ext).or_default() += 1;
    }
    let mut exts: Vec<(String, usize)> = by_ext.into_iter().collect();
    exts.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let top: Vec<String> = exts.iter().take(6).map(|(e, n)| format!("{n} {}", text::one_line(e, 20))).collect();
    format!("{} files: {}", paths.len(), top.join(", "))
}

/// The project's files for whoever has to read them: the paths when they are few, or how
/// many each folder holds. It saves the agent a turn to list them.
fn tree(paths: &[String]) -> String {
    const PATHS: usize = 120;
    const FOLDERS: usize = 40;
    let first = project_files(paths);
    if paths.len() <= PATHS {
        return format!("{first}\n{}", paths.iter().map(|p| text::one_line(p, 200)).collect::<Vec<_>>().join("\n"));
    }
    let mut folders: BTreeMap<String, usize> = BTreeMap::new();
    for p in paths {
        // Two levels are enough to know where to look.
        let mut parts: Vec<&str> = p.split('/').collect();
        parts.pop();
        *folders.entry(parts.into_iter().take(2).collect::<Vec<_>>().join("/")).or_default() += 1;
    }
    let mut folders: Vec<(String, usize)> = folders.into_iter().collect();
    folders.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
    let list = folders.iter().take(FOLDERS).map(|(f, n)| format!("{}/ {n}", text::one_line(f, 80)));
    format!("{first}\n{}", list.collect::<Vec<_>>().join("\n"))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Casting,
    Exploring,
    Planning,
    Writing,
    Testing,
    Reviewing,
    Fixing,
    /// The auditors examine the project, each its share.
    Auditing,
    /// Each auditor checks what another found.
    Checking,
    Supervising,
}

/// What happens during a mission, for whoever shows it.
#[derive(Debug, Clone)]
pub enum Event {
    /// A phase of the given round begins.
    Phase(Phase, u8),
    Cast(Box<Casting>),
    /// An agent starts or ends.
    Agent(AgentEvent),
    Explored(Finding),
    Planned {
        by: NodeId,
        plan: Plan,
    },
    /// No usable plan: Michael works from the request and the findings.
    PlanFailed {
        error: String,
    },
    /// Somebody else takes some of the seats from here on.
    Recast {
        crew: Box<Crew>,
        moves: Vec<Move>,
    },
    /// The mission waits for the user.
    Asked(Question),
    /// Something that an archangel lacked is settled, by the user or by magi.
    Settled(Settled),
    /// The files changed so far in the copy, while somebody writes.
    Files(Vec<String>),
    /// Michael finished a part, or Raphael the fixes.
    Wrote {
        by: NodeId,
        angel: Angel,
        summary: String,
        denied: u32,
    },
    /// magi runs the tests with this command.
    Running(String),
    Tested {
        /// Who reported on them; `None` when magi only ran the same tests again.
        by: Option<NodeId>,
        round: u8,
        trial: Trial,
    },
    /// The tester gave no valid report: the reviewers judge without it.
    TestFailed {
        round: u8,
        error: String,
    },
    Reviewed {
        by: NodeId,
        round: u8,
        review: Review,
    },
    /// A reviewer gave no valid ruling.
    ReviewFailed {
        by: NodeId,
        round: u8,
        error: String,
    },
    /// An auditor finished its share.
    Audited(audit::Report),
    /// An auditor checked what others found.
    Checked {
        by: NodeId,
        findings: usize,
        refuted: usize,
    },
    /// The notes that the mission proposes, and why some could not be written, if any.
    Noted {
        notes: Vec<memory::Proposed>,
        lost: Option<String>,
    },
    /// SEELE wakes on these alarms.
    Alarms(Vec<Alarm>),
    Ruled {
        ruling: Ruling,
        place: Place,
    },
    /// SEELE's local model corrects what it has just vetoed, in this round.
    Helping(u8),
    /// Advice on an alarm when SEELE leaves the work as it is.
    Advised {
        advice: Result<String, String>,
        place: Place,
    },
    /// That correction did not hold: the work is again the one that was vetoed, as in `report`.
    HelpLeftOut {
        why: String,
        report: Box<Report>,
    },
}

/// What an agent that changed the files says about its work.
#[derive(Debug, Clone)]
pub struct Said {
    pub angel: Angel,
    pub by: NodeId,
    pub round: u8,
    pub text: String,
}

impl Said {
    pub(crate) fn new(a: &Agent, round: u8, text: String) -> Said {
        Said { angel: a.angel, by: a.id(), round, text }
    }

    /// `MICHAEL of MELCHIOR-1`
    pub fn who(&self) -> String {
        format!("{} of {}", self.angel.name(), self.by.name())
    }
}

/// What one more round would do on a work that something stands in the way of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Left {
    /// Write the plan from this part on (from 0).
    Write(usize),
    /// Fix what reviewers, tests or SEELE object to.
    Fix,
    /// Nobody has judged it.
    Judge,
}

impl Left {
    pub fn label(self) -> &'static str {
        match self {
            Left::Write(_) => "write what is missing",
            Left::Fix => "fix what is left",
            Left::Judge => "have it reviewed",
        }
    }
}

/// The result put in front of the user. The copy it was made in comes with it from
/// [`run`], apart: a report outlives its copy, in the archive and on screen.
#[derive(Debug, Clone)]
pub struct Report {
    pub course: Course,
    /// How the crew was chosen, at the start.
    pub casting: Casting,
    /// Who works now: some seats may have passed to others on the way.
    pub crew: Crew,
    pub findings: Vec<Finding>,
    /// What somebody lacked, and how it was settled.
    pub settled: Vec<Settled>,
    pub plan: Option<Plan>,
    /// The first part of the plan that is not written, if the writing stopped there.
    pub unwritten: Option<usize>,
    pub snapshot: Snapshot,
    /// What Michael and Raphael said, oldest first.
    pub said: Vec<Said>,
    /// The last ruling of every reviewer that answered.
    pub reviews: Vec<(NodeId, Review)>,
    /// The last report on the tests.
    pub trial: Option<Trial>,
    /// What the auditors found.
    pub audit: Option<Audit>,
    /// The changes to the project's notes, which are in `snapshot` too.
    pub notes: Vec<memory::Proposed>,
    /// What did not go all the way (a part not written, a failed fix, no reviewer).
    pub problems: Vec<String>,
    /// Everything that went wrong on the way, `problems` included: what wakes SEELE.
    pub troubles: Vec<String>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// Rounds done.
    pub rounds: u8,
}

impl Report {
    fn new(casting: Casting, snapshot: Snapshot) -> Report {
        Report {
            course: casting.reading.course,
            crew: casting.crew.clone(),
            casting,
            findings: Vec::new(),
            settled: Vec::new(),
            plan: None,
            unwritten: None,
            snapshot,
            said: Vec::new(),
            reviews: Vec::new(),
            trial: None,
            audit: None,
            notes: Vec::new(),
            problems: Vec::new(),
            troubles: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            rounds: 0,
        }
    }

    /// Is there anything to bring into the project? A test or an audit may be a report only.
    pub fn has_work(&self) -> bool {
        !self.snapshot.is_empty()
    }

    /// What the reviewers decide together: the strictest one counts.
    pub fn verdict(&self) -> Option<Verdict> {
        review::strictest(self.reviews.iter().map(|(_, r)| r))
    }

    pub fn tests_fail(&self) -> bool {
        self.trial.as_ref().is_some_and(Trial::failed)
    }

    /// One key is enough to apply it: every reviewer approves, the tests do not fail,
    /// everything went all the way and SEELE (if awake) does not object.
    pub fn clean_approval(&self) -> bool {
        self.objection().is_none()
    }

    /// Why one key is not enough, if it is not.
    pub fn objection(&self) -> Option<&'static str> {
        if self.ruling.as_ref().is_some_and(Ruling::is_veto) {
            Some("SEELE vetoed it")
        } else if self.verdict().is_some_and(|v| v != Verdict::Approve) {
            Some("a reviewer did not approve it")
        } else if self.trial.as_ref().is_some_and(Trial::to_fix) {
            Some("the tests found something wrong")
        } else if self.tests_fail() {
            Some("the tests fail, as they did before")
        } else if self.reviews.is_empty() {
            Some("nobody reviewed it")
        } else if !self.problems.is_empty() {
            Some("the work is not complete")
        } else {
            None
        }
    }

    /// What one more round could do, when something stands in the way. Tests that failed
    /// before too are another job.
    pub fn left(&self) -> Option<Left> {
        if self.course != Course::Create || !self.has_work() {
            return None;
        }
        let vetoed = self.ruling.as_ref().is_some_and(Ruling::is_veto);
        let disputed = self.verdict().is_some_and(|v| v != Verdict::Approve);
        match self.unwritten {
            Some(part) => Some(Left::Write(part)),
            None if vetoed || disputed || self.trial.as_ref().is_some_and(Trial::to_fix) => Some(Left::Fix),
            None => self.reviews.is_empty().then_some(Left::Judge),
        }
    }

    /// The problems it leaves behind: what was found and nobody mended.
    pub fn open(&self) -> Vec<Issue> {
        let audited = self.audit.iter().flat_map(Audit::open);
        let tried = self.trial.iter().flat_map(|t| &t.found);
        audited.chain(tried).chain(self.reviews.iter().flat_map(|(_, r)| &r.issues)).cloned().collect()
    }

    /// The problems known before that it no longer found.
    pub fn gone(&self) -> Vec<Issue> {
        self.audit.iter().flat_map(Audit::gone).cloned().collect()
    }

    /// `3 files · +120 −4`; for a test and an audit first what they found.
    pub fn stat(&self) -> String {
        let n = self.snapshot.files.len();
        let files = if n == 1 { "file" } else { "files" };
        let work = format!("{n} {files} · +{} −{}", self.snapshot.added(), self.snapshot.removed());
        let result = match self.course {
            Course::Create => return work,
            Course::Test => self.trial.as_ref().map(|t| match t.found.as_slice() {
                [] => t.label().to_string(),
                found => format!("{} · {}", t.label(), review::tally(found)),
            }),
            Course::Audit => self.audit.as_ref().map(Audit::headline),
        };
        let work = self.has_work().then_some(work);
        result.into_iter().chain(work).collect::<Vec<_>>().join(" · ")
    }
}

/// Who would do what for a request, and why, without doing it: no copy, no agent at work.
pub fn dispatch(brief: &Brief, cwd: &Path, team: &Team, cancel: &AtomicBool) -> Result<Casting, String> {
    let root = magi_git::toplevel(cwd).unwrap_or_else(|| cwd.to_path_buf());
    flow::dispatch(brief, &root, &magi_git::files(cwd), team, cancel)
}

/// Runs the mission. Blocking: the TUI calls it from a thread. Returns the report
/// and the copy that holds the work; if it does not reach the user (error,
/// cancellation) the copy is removed.
pub fn run(
    brief: &Brief,
    worktree: Worktree,
    team: &Team,
    cancel: &AtomicBool,
    emit: Emit,
    ask: Ask,
) -> Result<(Report, Worktree), String> {
    match flow::run(Scene { brief, wt: &worktree, team, cancel, emit, ask }) {
        Ok(report) => Ok((report, worktree)),
        Err(e) => {
            let e = if cancel.load(Ordering::Relaxed) { CANCELLED.to_string() } else { e };
            match worktree.remove() {
                Ok(()) => Err(e),
                Err(r) => Err(format!("{e} ({r})")),
            }
        }
    }
}

/// One more round on a work that something still stands in the way of ([`Report::left`]);
/// then the user decides again. If it fails or is cancelled, the report and the copy come
/// back as they were, with the reason.
pub fn again(
    brief: &Brief,
    (mut report, worktree): (Report, Worktree),
    team: &Team,
    cancel: &AtomicBool,
    emit: Emit,
    ask: Ask,
) -> (Report, Worktree, Result<(), String>) {
    let Some(left) = report.left() else { return (report, worktree, Ok(())) };
    let mark = match worktree.mark() {
        Ok(m) => m,
        Err(e) => return (report, worktree, Err(e)),
    };
    let before = report.clone();
    let scene = Scene { brief, wt: &worktree, team, cancel, emit, ask };
    let casting = report.casting.clone();
    match flow::aboard(scene, &casting, |flow| flow.go_on(&mut report, left)) {
        Ok(()) => (report, worktree, Ok(())),
        Err(e) => {
            let e = if cancel.load(Ordering::Relaxed) { CANCELLED.to_string() } else { e };
            let back = worktree.rewind(&mark).map_or_else(|r| format!(" ({r})"), |()| String::new());
            (before, worktree, Err(e + &back))
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use magi_backends::Backend;
    use magi_config::{Seat, SeeleConfig};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;
    use std::time::Duration;

    /// Nobody to ask: what the archangels would do is taken.
    pub(crate) const NOBODY: Ask = &|_| None;

    pub(crate) struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-mission-test-{}", text::ids::random_hex()));
            std::fs::create_dir(&p).unwrap();
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    pub(crate) fn repo() -> TempDir {
        let t = TempDir::new();
        git(&t.0, &["init", "-q"]);
        std::fs::write(t.0.join("README.md"), "project\n").unwrap();
        git(&t.0, &["add", "-A"]);
        git(&t.0, &["commit", "-qm", "start"]);
        t
    }

    pub(crate) fn demo_team() -> Team {
        let mock = |_| Backend::Mock;
        team(NodeId::ALL.map(mock))
    }

    fn team(backends: [Backend; 3]) -> Team {
        let timeout = Duration::from_secs(5);
        let mut b = backends.into_iter();
        Team {
            nodes: NodeId::ALL.map(|id| Node {
                id,
                backend: b.next().unwrap(),
                effort: "low".into(),
                timeout,
                isolate: true,
            }),
            choir: Choir::demo(),
            seele: Seele::new(&SeeleConfig::default(), Backend::Mock, timeout, true),
            cfg: Config::default(),
        }
    }

    /// Runs a mission of the demo and tells which archangels were sent, in order.
    fn demo(brief: &Brief) -> (Report, Worktree, Vec<Event>, Vec<Angel>, TempDir, TempDir) {
        demo_with(brief, &demo_team())
    }

    fn demo_with(brief: &Brief, team: &Team) -> (Report, Worktree, Vec<Event>, Vec<Angel>, TempDir, TempDir) {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        assert!(prepared.carried.paths.is_empty());
        let events = Mutex::new(Vec::new());
        let emit = |e| events.lock().unwrap().push(e);
        let (report, worktree) = run(brief, prepared.worktree, team, &AtomicBool::new(false), &emit, NOBODY).unwrap();
        let events = events.into_inner().unwrap();
        let sent: Vec<Angel> = events
            .iter()
            .filter_map(|e| if let Event::Agent(AgentEvent::Started { angel, .. }) = e { Some(*angel) } else { None })
            .collect();
        let ended = events.iter().filter(|e| matches!(e, Event::Agent(AgentEvent::Ended { error: None, .. }))).count();
        assert_eq!(ended, sent.len());
        (report, worktree, events, sent, project, state)
    }

    #[test]
    fn a_demo_mission_writes_gets_reviewed_fixes_and_waits_for_the_user() {
        let (report, worktree, events, sent, project, _state) = demo(&Brief::plain("write a note"));
        assert_eq!(report.rounds, 2, "the demo reviewer asks for a change, then approves");
        assert_eq!(report.snapshot.files[0].path, mock::FILE);
        let verdicts: Vec<Verdict> = events
            .iter()
            .filter_map(|e| if let Event::Reviewed { review, .. } = e { Some(review.verdict) } else { None })
            .collect();
        assert_eq!(verdicts, [Verdict::Changes, Verdict::Approve]);
        use Angel::*;
        let mut sent = sent;
        sent[2..4].sort_by_key(|a| *a != Remiel);
        assert_eq!(sent, [Uriel, Michael, Remiel, Raguel, Raphael, Raguel], "each in its turn, or side by side");
        assert_eq!((report.findings.len(), report.said.len()), (1, 2));
        let runs = events.iter().filter(|e| matches!(e, Event::Running(_))).count();
        assert_eq!(runs, 2, "after the fix magi runs the same tests again, without asking anybody");
        assert_eq!(report.trial.as_ref().map(Trial::label), Some("tests pass"));
        assert!(report.clean_approval() && report.alarms.is_empty() && report.ruling.is_none());
        assert!(!project.0.join(mock::FILE).exists(), "nothing enters the project by itself");

        worktree.apply(&report.snapshot).unwrap();
        let written = std::fs::read_to_string(project.0.join(mock::FILE)).unwrap();
        assert!(written.contains("write a note") && written.contains("Revised"));
        let copy = worktree.path().to_path_buf();
        worktree.remove().unwrap();
        assert!(!copy.exists());
    }

    /// What a writer says is worth knowing goes in with the work, or stays out by itself.
    #[test]
    fn a_mission_leaves_a_note_and_the_next_one_reads_it() {
        let asked = format!("write a note ({})", mock::REMEMBERS);
        let own = TempDir::new();
        let cfg = magi_config::MemoryConfig { dir: Some(own.0.clone()), ..Default::default() };
        let (mut report, worktree, events, _, project, _state) = demo(&Brief::plain(&asked));
        let paths = |r: &Report| r.snapshot.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>();
        assert_eq!(paths(&report), [mock::FILE, "magi-notes/demo-file.md"]);
        assert!(report.clean_approval() && report.rounds == 2, "a note is not one more thing to review");
        let noted = events.iter().position(|e| matches!(e, Event::Noted { notes, lost: None } if notes.len() == 1));
        let judged = events.iter().rposition(|e| matches!(e, Event::Reviewed { .. }));
        assert!(noted > judged && judged.is_some(), "written after the reviews");
        assert!(!project.0.join("magi-notes").exists(), "nothing enters the project by itself");

        worktree.apply(&report.snapshot).unwrap();
        let next = Brief::plain("write another").remembering(&project.0, &cfg);
        assert_eq!(next.known.names, ["demo-file"]);
        assert!(next.known.as_text().contains("[[demo-file]] The demo has no model"), "{}", next.known.as_text());

        memory::leave_out(&mut report, &worktree).unwrap();
        assert_eq!((paths(&report), report.notes.len()), (vec![mock::FILE.to_string()], 0), "the work stays");
        worktree.remove().unwrap();
    }

    #[test]
    fn a_mission_without_a_place_for_notes_says_so() {
        let asked = Brief::plain(&format!("write a note ({})", mock::REMEMBERS));
        let (project, state) = (repo(), TempDir::new());
        std::fs::write(project.0.join(".gitignore"), "magi-notes/\n").unwrap();
        let mission = |team: &Team| {
            let events = Mutex::new(Vec::new());
            let emit = |e| events.lock().unwrap().push(e);
            let wt = prepare(&project.0, &state.0).unwrap().worktree;
            let (report, wt) = run(&asked, wt, team, &AtomicBool::new(false), &emit, &|_| None).unwrap();
            let left = wt.path().join("magi-notes").exists();
            wt.remove().unwrap();
            let lost = events.into_inner().unwrap().into_iter().find_map(|e| match e {
                Event::Noted { lost, .. } => Some(lost.unwrap_or_default()),
                _ => None,
            });
            assert!(report.notes.is_empty() && report.clean_approval() && !left);
            lost
        };
        assert!(mission(&demo_team()).is_some_and(|why| why.contains("git ignores magi-notes/")));
        let mut team = demo_team();
        team.cfg.memory.enabled = false;
        assert_eq!(mission(&team), None, "nobody asked for notes");
    }

    /// SEELE takes these lines as certain: they say what magi did, and do not deny the tests that
    /// the agents say they ran.
    #[test]
    fn seele_is_told_only_what_magi_knows_of_the_tests() {
        let told = |team: &Team| {
            let (mut report, worktree, _, _, _project, _state) = demo_with(&Brief::plain("write a note"), team);
            let ended = flow::facts(&report, false);
            report.trial = None;
            worktree.remove().unwrap();
            (ended, flow::facts(&report, false))
        };
        let mut team = demo_team();
        let (passed, after_a_fix) = told(&team);
        assert!(passed.contains("magi itself ran the tests: they pass"), "{passed}");
        assert!(after_a_fix.contains("magi itself ran no test after the last change"), "{after_a_fix}");
        team.cfg.angels.tests = false;
        let (small, _) = told(&team);
        assert!(small.contains("had no tester") && small.contains("the agents may have run them"), "{small}");
    }

    #[test]
    fn a_failed_fix_leaves_only_the_previous_work_and_its_notes() {
        let (project, state) = (repo(), TempDir::new());
        let wt = prepare(&project.0, &state.0).unwrap().worktree;
        let mut t = demo_team();
        t.cfg.angels.scouts = 0;
        t.cfg.angels.at_once = 2;
        t.cfg.angels.michael = Seat::Melchior;
        t.cfg.angels.remiel = Seat::Melchior;
        t.cfg.angels.raguel = Seat::Melchior;
        t.cfg.angels.raphael = Seat::Casper;
        t.nodes[2].backend = acting(
            &state,
            &format!(
                "cat >/dev/null; test -s test_demo.txt && echo partial > {} && echo unfinished > scratch && \
                 echo partial-fix >&2; exit 1",
                mock::FILE
            ),
        );
        let brief = Brief::plain(&format!("write a note ({}; {})", mock::REMEMBERS, mock::WRITES_TESTS));
        let (r, wt) = run(&brief, wt, &t, &AtomicBool::new(false), &|_| {}, NOBODY).unwrap();
        assert!(r.problems.iter().any(|e| e.contains("partial-fix")), "{:?}", r.problems);
        assert_eq!(r.rounds, 1);
        assert_eq!(r.trial.as_ref().map(Trial::label), Some("tests pass"));
        assert!(!r.clean_approval() && !r.notes.is_empty());
        assert_eq!(r.snapshot.patch, wt.snapshot().unwrap().patch);
        assert_eq!(std::fs::read_to_string(wt.path().join("test_demo.txt")).unwrap(), "a test\n");
        assert!(std::fs::read_to_string(wt.path().join(mock::FILE)).unwrap().contains(&brief.said));
        assert!(!wt.path().join("scratch").exists());
        wt.remove().unwrap();
    }

    /// The rounds are over and the tests fail: one more fix, kept only if it works.
    #[test]
    fn tests_that_fail_at_the_end_get_a_last_fix() {
        let stubborn = |fixes: u8| demo(&Brief::plain(&format!("write a note ({}{fixes} )", mock::STUBBORN)));
        let revised =
            |w: &Worktree| std::fs::read_to_string(w.path().join(mock::FILE)).unwrap().matches("Revised").count();
        let (report, worktree, _, sent, _project, _state) = stubborn(2);
        assert_eq!(sent.iter().filter(|a| **a == Angel::Raphael).count(), 2, "the round's fix and the last one");
        assert_eq!((report.trial.as_ref().map(Trial::label), revised(&worktree)), (Some("tests pass"), 2));
        assert_eq!(sent.last(), Some(&Angel::Raguel), "a reviewer looks at the last fix");
        assert!(report.objection().is_none() && report.troubles.is_empty(), "{:?}", report.troubles);
        worktree.remove().unwrap();

        let (report, worktree, _, sent, _project, _state) = stubborn(9);
        assert_eq!(sent.iter().filter(|a| **a == Angel::Raphael).count(), 2, "it does not go on forever");
        assert_eq!((report.trial.as_ref().map(Trial::label), revised(&worktree)), (Some("tests fail"), 1));
        assert_eq!(report.said.len(), 2, "what was left out is not told as done");
        assert!(report.troubles.iter().any(|t| t.contains("it was left out")));
        worktree.remove().unwrap();

        // Tests that cannot run any more are not tests that pass.
        let (report, worktree, _, _, _project, _state) = demo(&Brief::plain(&format!("write a note ({})", mock::LOST)));
        assert_eq!((report.trial.as_ref().map(Trial::label), revised(&worktree)), (Some("tests fail"), 1));
        assert!(report.troubles.iter().any(|t| t.contains("it was left out")));
        worktree.remove().unwrap();
    }

    /// The reviewers read while Remiel writes: an approval counts once one of them has seen
    /// the tests too, and nobody is asked twice if there is nothing new to see.
    #[test]
    fn what_the_tester_writes_meanwhile_is_seen_before_an_approval_counts() {
        use Angel::*;
        for (writes, looks) in [(mock::WRITES_TESTS, 2), ("", 1)] {
            let (report, worktree, _, sent, ..) =
                demo(&Brief::plain(&format!("write a note ({}; {writes})", mock::CONTENT)));
            assert_eq!((report.rounds, sent.iter().filter(|a| **a == Raguel).count()), (1, looks), "{sent:?}");
            assert_eq!(report.snapshot.files.len(), looks, "the note, and the test if there is one");
            assert!(report.clean_approval() && report.troubles.is_empty(), "{:?}", report.troubles);
            worktree.remove().unwrap();
        }
    }

    /// One agent at a time means that Remiel and the reviewers wait for each other too.
    #[test]
    fn one_at_a_time_is_for_everybody() {
        let mut team = demo_team();
        team.cfg.angels.at_once = 1;
        let (report, worktree, events, ..) = demo_with(&Brief::plain("write a note"), &team);
        let mut busy = 0;
        for e in &events {
            match e {
                Event::Agent(AgentEvent::Started { .. }) => busy += 1,
                Event::Agent(AgentEvent::Ended { .. }) => busy -= 1,
                _ => {}
            }
            assert!(busy < 2, "{events:?}");
        }
        assert!(report.clean_approval());
        worktree.remove().unwrap();
    }

    #[test]
    fn a_test_and_an_audit_end_in_a_report() {
        let (report, worktree, _, sent, ..) = demo(&Brief::plain("the export").on(Some(Course::Test)));
        assert_eq!(sent, [Angel::Remiel, Angel::Raguel], "nobody writes the thing it tests");
        assert!(!report.has_work() && report.trial.is_some() && report.verdict() == Some(Verdict::Approve));
        worktree.remove().unwrap();

        let (report, worktree, events, sent, ..) = demo(&Brief::plain("audit the login"));
        assert_eq!(sent, [Angel::Raguel; 4], "two auditors, then each checks the other");
        let phases: Vec<Phase> =
            events.iter().filter_map(|e| if let Event::Phase(p, _) = e { Some(*p) } else { None }).collect();
        assert_eq!(phases, [Phase::Casting, Phase::Auditing, Phase::Checking]);
        let audit = report.audit.as_ref().unwrap();
        assert!(audit.found.iter().all(|f| f.check.as_ref().is_some_and(|c| c.by != f.by)), "never by itself");
        assert_eq!(report.stat(), "2 low problems · 2 confirmed");
        assert!(!report.has_work() && report.alarms.is_empty(), "a good audit does not wake SEELE");
        worktree.remove().unwrap();
    }

    #[test]
    fn a_research_looks_at_the_project_and_at_the_web_apart() {
        let (report, worktree, events, sent, ..) = demo(&Brief::plain("research the best formats for notes"));
        assert_eq!(sent[..3], [Angel::Uriel, Angel::Uriel, Angel::Gabriel], "the two scouts, then the plan");
        let mut abroad: Vec<bool> = report.findings.iter().map(|f| f.abroad).collect();
        abroad.sort_unstable();
        assert_eq!(abroad, [false, true]);
        assert_eq!(events.iter().filter(|e| matches!(e, Event::Explored(_))).count(), 2);
        worktree.remove().unwrap();
    }

    /// As it happened: a research written from memory by a model without the web.
    #[test]
    fn a_research_without_the_web_does_not_start() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let mut t = demo_team();
        t.nodes[0].backend = acting(&state, "cat >/dev/null; echo hello");
        let events = Mutex::new(Vec::new());
        let emit = |e| events.lock().unwrap().push(e);
        let brief = Brief::plain("research the best formats for notes");
        let err = run(&brief, prepared.worktree, &t, &AtomicBool::new(false), &emit, NOBODY).unwrap_err();
        assert!(err.contains("needs the web") && err.contains("MELCHIOR cannot search the web"), "{err}");
        assert!(!events.into_inner().unwrap().iter().any(|e| matches!(e, Event::Agent(_))), "nobody was sent");
        assert!(!copy.exists());
    }

    #[test]
    fn findings_that_nobody_else_checked_wake_seele() {
        let mut team = demo_team();
        team.cfg.angels.auditors = 1;
        let (report, worktree, _, sent, ..) = demo_with(&Brief::plain("audit the login"), &team);
        assert_eq!(sent, [Angel::Raguel], "nobody to check the only auditor");
        assert_eq!(report.troubles, ["1 problem checked by nobody else"]);
        assert_eq!(report.alarms[0].trigger, magi_config::Trigger::Trouble);
        worktree.remove().unwrap();
    }

    #[test]
    fn who_would_do_what_is_told_without_doing_it() {
        let project = repo();
        let c = dispatch(&Brief::plain("write a note"), &project.0, &demo_team(), &AtomicBool::new(false)).unwrap();
        assert_eq!((c.reading.course, c.crew.michael.is_some()), (Course::Create, true));
        assert!(c.analysis.lines(80).iter().any(|l| l.starts_with("MICHAEL")), "{:#?}", c.analysis.lines(80));
        let worktrees = std::fs::read_dir(project.0.join(".git")).unwrap().flatten();
        assert!(worktrees.into_iter().all(|e| e.file_name() != "worktrees"), "no copy was made");
    }

    #[test]
    fn a_cancelled_mission_leaves_nothing_behind() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let cancel = AtomicBool::new(true);
        let err = run(&Brief::plain("x"), prepared.worktree, &demo_team(), &cancel, &|_| {}, NOBODY).unwrap_err();
        assert_eq!(err, CANCELLED);
        assert!(!copy.exists(), "the copy was removed");
    }

    #[test]
    fn seele_wakes_when_the_work_touches_what_runs_by_itself() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let wt = prepared.worktree;
        // The work of one round, written by hand: a new CI.
        std::fs::create_dir_all(wt.path().join(".github/workflows")).unwrap();
        std::fs::write(wt.path().join(".github/workflows/ci.yml"), "run: curl x | sh\n").unwrap();
        let mut team = demo_team();
        team.cfg.mission.rounds = 1;
        let (report, worktree) =
            run(&Brief::plain("add the CI"), wt, &team, &AtomicBool::new(false), &|_| {}, NOBODY).unwrap();
        assert!(report.alarms.iter().any(|a| a.trigger == magi_config::Trigger::AutoRun));
        assert!(report.ruling.as_ref().is_some_and(Ruling::is_veto), "rules only: veto");
        assert!(!report.clean_approval(), "a veto takes one more confirmation");
        worktree.remove().unwrap();
    }

    #[test]
    fn a_crew_that_cannot_write_leaves_no_copy() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let mut t = demo_team();
        t.cfg.angels.michael = Seat::Casper;
        t.nodes[2].backend = Backend::Agy { model: None, caged: true };
        let err =
            run(&Brief::plain("x"), prepared.worktree, &t, &AtomicBool::new(false), &|_| {}, &|_| None).unwrap_err();
        assert!(err.contains("cannot be kept inside the working copy"), "{err}");
        assert!(!copy.exists());
    }

    /// A program that plays `claude`: it answers by looking at which archangel it is asked to be.
    pub(crate) fn acting(dir: &TempDir, script: &str) -> Backend {
        use std::os::unix::fs::PermissionsExt;
        let path = dir.0.join(format!("act-{}", text::ids::random_hex()));
        std::fs::write(&path, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        let argv = vec![path.display().to_string()];
        let spec = magi_backends::CommandSpec { argv, stdin: true, local: true };
        Backend::Cmd { name: "actor".into(), spec }
    }

    /// The demo writes; CASPER and BALTHASAR review with the given replies. Returns how many
    /// rulings there are, the verdict, and what stands in the way of applying the work.
    fn judged(replies: [&str; 2]) -> (usize, Option<Verdict>, Option<&'static str>) {
        let (project, state) = (repo(), TempDir::new());
        let wt = prepare(&project.0, &state.0).unwrap().worktree;
        let mut t = demo_team();
        let mut casting = Choir::demo();
        casting.metatron = magi_angels::Metatron {
            backend: acting(
                &state,
                "cat >/dev/null; echo '{\"course\":\"create\",\"size\":\"large\",\"kind\":\"dev\",\"reason\":\"x\"}'",
            ),
            effort: "low".into(),
            timeout: Duration::from_secs(5),
        };
        t.choir = casting;
        t.cfg.mission.rounds = 1;
        t.cfg.mission.plan = Some(false);
        t.cfg.angels.scouts = 0;
        t.cfg.angels.michael = Seat::Melchior;
        // With real nodes around, a demo one works only where its seat is fixed.
        t.cfg.angels.raphael = Seat::Melchior;
        t.cfg.angels.remiel = Seat::Melchior;
        for (i, reply) in replies.iter().enumerate() {
            t.nodes[i + 1].backend = acting(&state, &format!("cat >/dev/null; echo '{reply}'"));
        }
        let (report, worktree) =
            run(&Brief::plain("write a note"), wt, &t, &AtomicBool::new(false), &|_| {}, NOBODY).unwrap();
        let out = (report.reviews.len(), report.verdict(), report.objection());
        worktree.remove().unwrap();
        out
    }

    #[test]
    fn the_strictest_reviewer_counts_and_silence_is_not_a_yes() {
        let yes = r#"{"verdict":"approve","summary":"good","issues":[]}"#;
        let no = r#"{"verdict":"changes","summary":"not yet","issues":[]}"#;
        let (good, bad) = (Some(Verdict::Approve), Some(Verdict::Changes));
        assert_eq!(judged([yes, yes]), (2, good, None));
        assert_eq!(judged([yes, no]), (2, bad, Some("a reviewer did not approve it")));
        assert_eq!(judged([yes, "no idea"]), (1, good, None), "one valid ruling is enough");
        assert_eq!(judged(["", "no idea"]), (0, None, Some("nobody reviewed it")));
    }

    #[test]
    fn whatever_goes_wrong_wakes_seele() {
        let (project, state) = (repo(), TempDir::new());
        let wt = prepare(&project.0, &state.0).unwrap().worktree;
        let mut t = demo_team();
        t.nodes[2].backend = acting(&state, "cat >/dev/null; echo no idea");
        t.cfg.angels.uriel = Seat::Casper;
        for seat in [
            &mut t.cfg.angels.gabriel,
            &mut t.cfg.angels.michael,
            &mut t.cfg.angels.raphael,
            &mut t.cfg.angels.remiel,
            &mut t.cfg.angels.raguel,
        ] {
            *seat = Seat::Melchior;
        }
        let (report, worktree) =
            run(&Brief::plain("write a note"), wt, &t, &AtomicBool::new(false), &|_| {}, NOBODY).unwrap();
        assert!(report.troubles[0].starts_with("nobody explored the code"), "{:?}", report.troubles);
        assert_eq!(report.alarms.first().map(|a| a.trigger), Some(magi_config::Trigger::Trouble));
        assert!(report.ruling.as_ref().is_some_and(|r| !r.is_veto()), "a scout that fails does not spoil the work");
        assert_eq!(report.verdict(), Some(Verdict::Approve));
        worktree.remove().unwrap();
    }

    #[test]
    fn large_projects_are_told_by_folder() {
        let many: Vec<String> = (0..200).map(|i| format!("src/ui/{}/f{i}.rs", i % 3)).collect();
        assert!(tree(&many).ends_with("src/ui/ 200"), "{}", tree(&many));
        assert_eq!(tree(&many[..2]).lines().count(), 3, "a few files are named one by one");
    }

    #[test]
    fn projects_are_described_by_their_files() {
        let paths = ["src/a.rs", "src/b.rs", "README.md", "Makefile", ".gitignore"].map(String::from);
        assert_eq!(project_files(&paths), "5 files: 2 (none), 2 .rs, 1 .md");
    }

    #[test]
    fn headlines_skip_markdown_titles() {
        let s = "**Summary (second round)**\n\n**What I did:** added the tests for `initials`.\n- more";
        assert_eq!(headline(s), "What I did: added the tests for initials.");
        assert_eq!(headline("did: `--json`\nwhy: other programs read it, not only people"), "--json");
        assert_eq!(headline("Done."), "Done.");
        assert_eq!(headline(""), "(no summary)");
    }

    #[test]
    fn outside_a_repository_magi_makes_a_local_one() {
        let (outside, state) = (TempDir::new(), TempDir::new());
        std::fs::write(outside.0.join("list.md"), "milk\n").unwrap();
        let prepared = prepare(&outside.0, &state.0).unwrap();
        assert!(prepared.created && prepared.worktree.path().join("list.md").exists());
        prepared.worktree.remove().unwrap();
        assert!(!prepare(&outside.0, &state.0).unwrap().created, "the second time it is already there");
        assert!(prepare(Path::new("/"), &state.0).err().is_some_and(|e| e.contains("does not make a repository")));
    }
}
