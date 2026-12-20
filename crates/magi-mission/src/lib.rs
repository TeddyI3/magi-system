//! Missions: the archangels ([`magi_angels`]) work on a request in a separate copy of the
//! project, and nothing enters the project without the user's yes. Used by the TUI
//! (`:mission`) and by `magi --mission`.
//!
//! 1. [`prepare`]: a copy of the project (git worktree) at the last commit, outside the project;
//! 2. casting: Metatron says how large the request is and which node supplies each
//!    archangel ([`magi_angels::casting`]);
//! 3. Uriel explores: one or more scouts read the copy side by side;
//! 4. Gabriel designs the solution, and splits a large one into parts;
//! 5. Michael writes, one part after the other: only he changes the copy meanwhile;
//! 6. Remiel writes the missing tests and runs them;
//! 7. Raguel reviews: one or two reviewers, side by side, read-only, from another family;
//! 8. Raphael fixes what tests and reviews found, then 6 and 7 again (up to `rounds`);
//! 9. SEELE wakes if the diff holds secrets, files that run by themselves, links…;
//! 10. the user decides: apply (files only, no commit), keep the copy, discard.
//!
//! - [`archive`]: every mission stays readable once it is over (`dev_261218`)
//! - `flow`: the course of a mission
//! - [`scout`], [`plan`], [`trial`], [`review`]: what Uriel, Gabriel, Remiel and Raguel reply
//! - [`diff`]: added lines, excerpts and statistics
//! - `prompts`: the texts for the archangels
//! - `mock`: the archangels without models, for the demo and the tests

pub mod archive;
pub mod diff;
mod flow;
pub mod guide;
mod mock;
pub mod plan;
mod prompts;
pub mod review;
pub mod scout;
pub mod trial;

pub use guide::{Brief, Guide};
pub use magi_angels::{Agent, AgentEvent, Angel, Casting, Choir, Crew, Kind};
pub use magi_git::{Carried, FileStat, Snapshot, Worktree};
pub use plan::{Part, Plan};
pub use review::{Issue, Review, Severity, Verdict};
pub use scout::Finding;
pub use trial::Trial;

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

/// Who can take part, and by which rules.
#[derive(Clone)]
pub struct Team {
    pub nodes: [Node; 3],
    pub choir: Choir,
    pub seele: Seele,
    pub cfg: Config,
}

/// The sentence that sums up a summary: the first line with real text, without
/// markdown marks (a title such as "**Summary**" says nothing).
pub fn headline(summary: &str) -> String {
    let plain =
        |l: &str| l.replace("**", "").replace('`', "").trim_start_matches(['#', '-', '*', ' ']).trim().to_string();
    let lines: Vec<String> = summary.lines().map(plain).filter(|l| !l.is_empty()).collect();
    lines
        .iter()
        .find(|l| l.chars().count() >= 30 && !l.ends_with(':'))
        .or(lines.first())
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
    let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.to_path_buf());
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from).and_then(|h| h.canonicalize().ok());
    if cwd.parent().is_none() || home.as_deref() == Some(cwd.as_path()) {
        return Err(format!(
            "magi does not make a repository of {}: cd into the folder the mission is about",
            cwd.display()
        ));
    }
    Ok(())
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Casting,
    Exploring,
    Planning,
    Writing,
    Testing,
    Reviewing,
    Fixing,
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
    /// The files changed so far in the copy, while somebody writes.
    Files(Vec<String>),
    /// Michael finished a part, or Raphael the fixes.
    Wrote {
        by: NodeId,
        angel: Angel,
        summary: String,
        denied: u32,
    },
    Tested {
        by: NodeId,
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
    /// SEELE wakes on these alarms.
    Alarms(Vec<Alarm>),
    Ruled {
        ruling: Ruling,
        place: Place,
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

/// The result put in front of the user. The copy it was made in comes with it from
/// [`run`], apart: a report outlives its copy, in the archive and on screen.
#[derive(Debug)]
pub struct Report {
    pub crew: Crew,
    pub findings: Vec<Finding>,
    pub plan: Option<Plan>,
    pub snapshot: Snapshot,
    /// What Michael and Raphael said, oldest first.
    pub said: Vec<Said>,
    /// The last ruling of every reviewer that answered.
    pub reviews: Vec<(NodeId, Review)>,
    /// The last report on the tests.
    pub trial: Option<Trial>,
    /// What did not go all the way (a part not written, a failed fix, no reviewer).
    pub problems: Vec<String>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// Rounds done.
    pub rounds: u8,
}

impl Report {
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
        } else if self.reviews.is_empty() {
            Some("nobody reviewed it")
        } else if self.verdict() != Some(Verdict::Approve) {
            Some("a reviewer did not approve it")
        } else if self.tests_fail() {
            Some("the tests fail")
        } else if !self.problems.is_empty() {
            Some("the work is not complete")
        } else {
            None
        }
    }

    /// `3 files · +120 −4`
    pub fn stat(&self) -> String {
        let n = self.snapshot.files.len();
        let files = if n == 1 { "file" } else { "files" };
        format!("{n} {files} · +{} −{}", self.snapshot.added(), self.snapshot.removed())
    }
}

/// Runs the mission. Blocking: the TUI calls it from a thread. Returns the report
/// and the copy that holds the work; if it does not reach the user (error,
/// cancellation) the copy is removed.
pub fn run(
    brief: &Brief,
    worktree: Worktree,
    team: &Team,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<(Report, Worktree), String> {
    match flow::run(brief, &worktree, team, cancel, emit) {
        Ok(d) => Ok((
            Report {
                crew: d.crew,
                findings: d.findings,
                plan: d.plan,
                snapshot: d.snapshot,
                said: d.said,
                reviews: d.reviews,
                trial: d.trial,
                problems: d.problems,
                alarms: d.alarms,
                ruling: d.ruling,
                rounds: d.rounds,
            },
            worktree,
        )),
        Err(e) => {
            let e = if cancel.load(Ordering::Relaxed) { CANCELLED.to_string() } else { e };
            match worktree.remove() {
                Ok(()) => Err(e),
                Err(r) => Err(format!("{e} ({r})")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::Backend;
    use magi_config::{Seat, SeeleConfig};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;
    use std::time::Duration;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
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

    fn repo() -> TempDir {
        let t = TempDir::new();
        git(&t.0, &["init", "-q"]);
        std::fs::write(t.0.join("README.md"), "project\n").unwrap();
        git(&t.0, &["add", "-A"]);
        git(&t.0, &["commit", "-qm", "start"]);
        t
    }

    fn demo_team() -> Team {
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

    #[test]
    fn a_demo_mission_writes_gets_reviewed_fixes_and_waits_for_the_user() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        assert!(prepared.carried.paths.is_empty());
        let events = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let (report, worktree) = run(&Brief::plain("write a note"), prepared.worktree, &demo_team(), &cancel, &|e| {
            events.lock().unwrap().push(e)
        })
        .unwrap();

        assert_eq!(report.rounds, 2, "the demo reviewer asks for a change, then approves");
        assert!(report.clean_approval() && report.alarms.is_empty() && report.ruling.is_none());
        assert_eq!(report.snapshot.files[0].path, mock::FILE);
        let events = events.into_inner().unwrap();
        let verdicts: Vec<Verdict> = events
            .iter()
            .filter_map(|e| if let Event::Reviewed { review, .. } = e { Some(review.verdict) } else { None })
            .collect();
        assert_eq!(verdicts, [Verdict::Changes, Verdict::Approve]);
        let sent: Vec<Angel> = events
            .iter()
            .filter_map(|e| if let Event::Agent(AgentEvent::Started { angel, .. }) = e { Some(*angel) } else { None })
            .collect();
        use Angel::*;
        assert_eq!(sent, [Uriel, Gabriel, Michael, Remiel, Raguel, Raphael, Remiel, Raguel], "each in its turn");
        let ended = events.iter().filter(|e| matches!(e, Event::Agent(AgentEvent::Ended { error: None, .. }))).count();
        assert_eq!(ended, sent.len());
        assert_eq!((report.findings.len(), report.said.len()), (1, 2));
        assert!(!project.0.join(mock::FILE).exists(), "nothing enters the project by itself");

        worktree.apply(&report.snapshot).unwrap();
        let written = std::fs::read_to_string(project.0.join(mock::FILE)).unwrap();
        assert!(written.contains("write a note") && written.contains("Revised"));
        let copy = worktree.path().to_path_buf();
        worktree.remove().unwrap();
        assert!(!copy.exists());
    }

    #[test]
    fn a_cancelled_mission_leaves_nothing_behind() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let cancel = AtomicBool::new(true);
        let err = run(&Brief::plain("x"), prepared.worktree, &demo_team(), &cancel, &|_| {}).unwrap_err();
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
        let (report, worktree) = run(&Brief::plain("add the CI"), wt, &team, &AtomicBool::new(false), &|_| {}).unwrap();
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
        t.nodes[2].backend = Backend::Agy { model: None };
        let err = run(&Brief::plain("x"), prepared.worktree, &t, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(err.contains("cannot be kept inside the working copy"), "{err}");
        assert!(!copy.exists());
    }

    /// A program that plays `claude`: it answers by looking at which archangel it is asked to be.
    fn acting(dir: &TempDir, script: &str) -> Backend {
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
            backend: acting(&state, "cat >/dev/null; echo '{\"size\":\"large\",\"reason\":\"x\"}'"),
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
        let (report, worktree) = run(&Brief::plain("write a note"), wt, &t, &AtomicBool::new(false), &|_| {}).unwrap();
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
    fn projects_are_described_by_their_files() {
        let paths = ["src/a.rs", "src/b.rs", "README.md", "Makefile", ".gitignore"].map(String::from);
        assert_eq!(project_files(&paths), "5 files: 2 (none), 2 .rs, 1 .md");
    }

    #[test]
    fn headlines_skip_markdown_titles() {
        let s = "**Summary (second round)**\n\n**What I did:** added the tests for `initials`.\n- more";
        assert_eq!(headline(s), "What I did: added the tests for initials.");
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
