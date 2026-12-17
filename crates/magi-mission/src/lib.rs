//! Missions: the most competent node designs, the most competent one writes in
//! a separate copy of the project, one from another family supervises, and
//! nothing enters the project without the user's yes. Used by the TUI
//! (`:mission`) and by `magi --mission`.
//!
//! 1. [`prepare`]: a copy of the project (git worktree) at the last commit, outside the project;
//! 2. casting: the dispatcher gives each role to a node ([`magi_council::casting`]);
//! 3. planning: the planner reads the copy and designs the solution;
//! 4. writing: the writer changes only the copy (restricted claude, or codex in its sandbox);
//! 5. review: the reviewer reads the diff and the copy, read-only; if it asks for
//!    changes the writer fixes them (up to `rounds` rounds);
//! 6. SEELE wakes if the diff holds secrets, files that run by themselves, links…;
//! 7. the user decides: apply (files only, no commit), keep the copy, discard.
//!
//! - [`diff`]: added lines, excerpts and statistics
//! - [`plan`], [`review`]: what planner and reviewer reply
//! - `prompts`: the texts for the three roles
//! - `mock`: the three roles without models, for the demo and the tests

pub mod diff;
mod mock;
pub mod plan;
mod prompts;
pub mod review;

pub use magi_council::casting::{Casting, Crew, Dispatcher};
pub use magi_git::{FileStat, Snapshot, Worktree};
pub use plan::Plan;
pub use review::{Issue, Review, Severity, Verdict};

use magi_backends::{Call, Place, Reply, Tools, Workdir};
use magi_config::Config;
use magi_council::seele::{self, Alarm, Ruling, Seele, Subject, Work};
use magi_council::{Node, casting};
use magi_router as router;
use magi_text as text;
use magi_text::fence::Fence;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How much of the diff the reviewer sees (the rest it reads from the files, if it can).
const REVIEW_DIFF: usize = 60_000;
/// How much of the diff SEELE sees.
const SEELE_DIFF: usize = 20_000;
/// The error of a mission stopped by the user.
pub const CANCELLED: &str = "mission cancelled";

/// Who can take part, and by which rules.
#[derive(Clone)]
pub struct Team {
    pub nodes: [Node; 3],
    pub dispatcher: Dispatcher,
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

/// The working copy, and whether the project had uncommitted changes (the copy
/// starts from the last commit: the models do not see those changes).
pub struct Prepared {
    pub worktree: Worktree,
    pub dirty: bool,
}

/// Creates the copy of the project that contains `cwd` inside `parent`.
pub fn prepare(cwd: &Path, parent: &Path) -> Result<Prepared, String> {
    let repo =
        magi_git::toplevel(cwd).ok_or("a mission works on a git copy of the project: there is no repository here")?;
    let dirty = magi_git::is_dirty(&repo);
    let stem: String = repo
        .file_name()
        .map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect())
        .unwrap_or_default();
    let stem = if stem.is_empty() { "project".to_string() } else { stem.chars().take(40).collect() };
    let name = format!("{stem}-{}", &text::ids::random_hex()[..8]);
    Ok(Prepared { worktree: Worktree::create(&repo, parent, &name)?, dirty })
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Phase {
    Casting,
    Planning,
    Writing,
    Reviewing,
    Supervising,
}

/// What happens during a mission, for whoever shows it.
#[derive(Debug, Clone)]
pub enum Event {
    /// A phase of the given round begins.
    Phase(Phase, u8),
    Cast(Box<Casting>),
    Planned {
        plan: Plan,
        place: Place,
    },
    /// No usable plan: the writer works from the request alone.
    PlanFailed {
        error: String,
    },
    /// The files changed so far in the copy, while the writer works.
    Files(Vec<String>),
    Wrote {
        round: u8,
        summary: String,
        denied: u32,
        place: Place,
    },
    Reviewed {
        round: u8,
        review: Review,
        place: Place,
    },
    /// The reviewer gave no valid ruling: the mission reaches the user without one.
    ReviewFailed {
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

/// The result put in front of the user.
#[derive(Debug)]
pub struct Report {
    pub worktree: Worktree,
    pub crew: Crew,
    pub plan: Option<Plan>,
    pub snapshot: Snapshot,
    /// The writer's last summary.
    pub summary: String,
    /// The reviewer's last ruling.
    pub review: Option<Review>,
    /// Something did not go all the way (a failed review or fix).
    pub note: Option<String>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// Writing rounds done.
    pub rounds: u8,
}

impl Report {
    /// One key is enough to apply it: the reviewer approves, everything went all
    /// the way and SEELE (if awake) does not object.
    pub fn clean_approval(&self) -> bool {
        self.review.as_ref().is_some_and(|r| r.verdict == Verdict::Approve)
            && self.note.is_none()
            && !self.ruling.as_ref().is_some_and(Ruling::is_veto)
    }

    /// `3 files · +120 −4`
    pub fn stat(&self) -> String {
        let n = self.snapshot.files.len();
        let files = if n == 1 { "file" } else { "files" };
        format!("{n} {files} · +{} −{}", self.snapshot.added(), self.snapshot.removed())
    }
}

/// Runs the mission. Blocking: the TUI calls it from a thread. If it does not
/// reach the user (error, cancellation) the copy is removed.
pub fn run(
    brief: &str,
    worktree: Worktree,
    team: &Team,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<Report, String> {
    let job = Job { brief, wt: &worktree, team, cancel, emit };
    match job.work() {
        Ok(d) => Ok(Report {
            worktree,
            crew: d.crew,
            plan: d.plan,
            snapshot: d.snapshot,
            summary: d.summary,
            review: d.review,
            note: d.note,
            alarms: d.alarms,
            ruling: d.ruling,
            rounds: d.rounds,
        }),
        Err(e) => {
            let e = if cancel.load(Ordering::Relaxed) { CANCELLED.to_string() } else { e };
            match worktree.remove() {
                Ok(()) => Err(e),
                Err(r) => Err(format!("{e} ({r})")),
            }
        }
    }
}

struct Done {
    crew: Crew,
    plan: Option<Plan>,
    snapshot: Snapshot,
    summary: String,
    review: Option<Review>,
    note: Option<String>,
    alarms: Vec<Alarm>,
    ruling: Option<Ruling>,
    rounds: u8,
}

/// A mission under way: what every phase needs.
struct Job<'a> {
    brief: &'a str,
    wt: &'a Worktree,
    team: &'a Team,
    cancel: &'a AtomicBool,
    emit: &'a (dyn Fn(Event) + Sync),
}

impl Job<'_> {
    fn emit(&self, e: Event) {
        (self.emit)(e)
    }

    fn check_stop(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }

    fn work(&self) -> Result<Done, String> {
        self.check_stop()?;
        let files = project_files(&self.wt.tracked());
        self.emit(Event::Phase(Phase::Casting, 1));
        let t = self.team;
        let cast = casting::cast(self.brief, &files, &t.nodes, &t.cfg, &t.dispatcher, self.cancel)?;
        self.check_stop()?;
        self.emit(Event::Cast(Box::new(cast.clone())));
        let crew = cast.crew;
        let plan = self.plan(&crew, &files)?;

        let mut summary = String::new();
        let mut review: Option<Review> = None;
        let mut note = None;
        let mut rounds = 0;
        for round in 1..=crew.rounds {
            self.check_stop()?;
            self.emit(Event::Phase(Phase::Writing, round));
            let user = match &review {
                None => prompts::first_round(self.brief, crew.planner.as_ref().zip(plan.as_ref()), &Fence::new()),
                Some(r) => prompts::fix_round(self.brief, &crew.reviewer, r, &Fence::new()),
            };
            let written = self.watching(|| self.write(&crew, &user, round));
            self.check_stop()?;
            match written {
                Ok(reply) => {
                    summary = text::clean(&reply.text).trim().to_string();
                    let place = crew.writer.backend.place();
                    self.emit(Event::Wrote { round, summary: summary.clone(), denied: reply.denied, place });
                }
                Err(e) if round == 1 => return Err(e),
                Err(e) => {
                    note = Some(format!("the fix failed ({e}): the ruling is from the previous round"));
                    break;
                }
            }
            rounds = round;
            let snapshot = self.wt.snapshot()?;
            if snapshot.is_empty() {
                let said = text::one_line(&summary, 400);
                return Err(format!("{} did not change any file. {said}", crew.writer.id.name()));
            }
            self.emit(Event::Phase(Phase::Reviewing, round));
            match self.judge(&crew, plan.as_ref(), &summary, &snapshot, review.as_ref(), round) {
                Ok(r) => {
                    let approved = r.verdict == Verdict::Approve;
                    self.emit(Event::Reviewed { round, review: r.clone(), place: crew.reviewer.backend.place() });
                    review = Some(r);
                    if approved {
                        break;
                    }
                }
                Err(error) => {
                    self.check_stop()?;
                    self.emit(Event::ReviewFailed { round, error: error.clone() });
                    note = Some(format!("the review failed: {error}"));
                    review = None;
                    break;
                }
            }
        }
        let snapshot = self.wt.snapshot()?;
        let alarms = seele::work_alarms(&t.seele, &diff::work_files(&snapshot), &summary);
        let mut done = Done { crew, plan, snapshot, summary, review, note, alarms, ruling: None, rounds };
        if !done.alarms.is_empty() {
            self.emit(Event::Alarms(done.alarms.clone()));
            self.emit(Event::Phase(Phase::Supervising, rounds));
            let ruling = self.supervise(&done);
            self.emit(Event::Ruled { ruling: ruling.clone(), place: t.seele.backend.place() });
            done.ruling = Some(ruling);
        }
        Ok(done)
    }

    /// The design, if the crew has a planner. A failed plan does not stop the mission.
    fn plan(&self, crew: &Crew, files: &str) -> Result<Option<Plan>, String> {
        let Some(planner) = &crew.planner else { return Ok(None) };
        self.emit(Event::Phase(Phase::Planning, 1));
        let plan = if planner.backend.is_mock() {
            Ok(mock::plan())
        } else {
            let schema = plan::schema();
            self.call(
                planner,
                &prompts::planner_system(planner),
                &prompts::plan_request(self.brief, files),
                Some(&schema),
                Tools::Read,
            )
            .and_then(|r| plan::parse(&r.text))
        };
        self.check_stop()?;
        match plan {
            Ok(plan) => {
                self.emit(Event::Planned { plan: plan.clone(), place: planner.backend.place() });
                Ok(Some(plan))
            }
            Err(error) => {
                self.emit(Event::PlanFailed { error });
                Ok(None)
            }
        }
    }

    /// Runs `job` (the writer at work) and meanwhile, every second, tells which files changed.
    fn watching<T>(&self, job: impl FnOnce() -> T) -> T {
        let done = AtomicBool::new(false);
        std::thread::scope(|s| {
            s.spawn(|| {
                let mut last: Vec<String> = Vec::new();
                while !done.load(Ordering::Relaxed) {
                    let now = self.wt.changed();
                    if now != last {
                        self.emit(Event::Files(now.clone()));
                        last = now;
                    }
                    for _ in 0..10 {
                        if done.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(100));
                    }
                }
            });
            let out = job();
            done.store(true, Ordering::Relaxed);
            out
        })
    }

    /// One call to a node, inside the working copy.
    fn call(
        &self,
        node: &Node,
        system: &str,
        user: &str,
        schema: Option<&serde_json::Value>,
        tools: Tools,
    ) -> Result<Reply, String> {
        node.backend
            .complete(&Call {
                system,
                user,
                effort: &node.effort,
                schema,
                workdir: Workdir::Project(self.wt.path()),
                timeout: node.timeout,
                tools,
                cancel: Some(self.cancel),
            })
            .map_err(|e| format!("{}: {e:#}", node.id.name()))
    }

    fn write(&self, crew: &Crew, user: &str, round: u8) -> Result<Reply, String> {
        if crew.writer.backend.is_mock() {
            return mock::write(self.wt.path(), self.brief, round);
        }
        self.call(&crew.writer, &prompts::writer_system(&crew.writer), user, None, Tools::Edit)
    }

    fn judge(
        &self,
        crew: &Crew,
        plan: Option<&Plan>,
        summary: &str,
        snapshot: &Snapshot,
        previous: Option<&Review>,
        round: u8,
    ) -> Result<Review, String> {
        let reviewer = &crew.reviewer;
        if reviewer.backend.is_mock() {
            return Ok(mock::review(round));
        }
        // Real secrets are redacted on their way to the cloud; the code stays readable.
        let cloud = reviewer.backend.place() == Place::Cloud;
        let hide = |s: &str| if cloud { router::redact_code(s).0 } else { s.to_string() };
        let (excerpt, truncated) = diff::excerpt(&snapshot.text(), REVIEW_DIFF);
        let request = prompts::ReviewRequest {
            brief: self.brief,
            plan,
            summary: &hide(summary),
            files: &diff::stat_text(&snapshot.files),
            diff: &hide(&excerpt),
            truncated,
            previous,
        };
        let user = prompts::review_request(&request, &Fence::new());
        let system = prompts::reviewer_system(reviewer, &crew.writer);
        let reply = self.call(reviewer, &system, &user, Some(&review::schema()), Tools::Read)?;
        review::parse(&reply.text)
    }

    fn supervise(&self, d: &Done) -> Ruling {
        let who = |n: &Node| format!("{} ({})", n.id.name(), n.backend.label());
        let verdict = match (&d.review, &d.note) {
            (Some(r), _) => format!("{} — {}", r.verdict.label(), r.summary),
            (None, Some(n)) => n.clone(),
            (None, None) => "no ruling".to_string(),
        };
        let (excerpt, _) = diff::excerpt(&d.snapshot.text(), SEELE_DIFF);
        let work = Work {
            brief: self.brief,
            writer: &who(&d.crew.writer),
            reviewer: &who(&d.crew.reviewer),
            verdict: &verdict,
            issues: &d.review.as_ref().map(Review::as_text).unwrap_or_default(),
            files: &diff::stat_text(&d.snapshot.files),
            summary: &d.summary,
            diff: &excerpt,
        };
        let cwd = self.wt.repo().display().to_string();
        let git = magi_git::status(self.wt.repo());
        let case = seele::Review { subject: Subject::Mission(&work), alarms: &d.alarms, cwd: &cwd, git_status: &git };
        let seele = &self.team.seele;
        seele::settle(seele, seele::review(seele, &case).map(|(r, _)| r).map_err(|e| format!("{e:#}")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::Backend;
    use magi_config::{Seat, SeeleConfig};
    use magi_council::NodeId;
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-missione-prova-{}", text::ids::random_hex()));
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
            .args(["-c", "user.name=prova", "-c", "user.email=prova@example.invalid", "-c", "commit.gpgsign=false"])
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
        std::fs::write(t.0.join("README.md"), "progetto\n").unwrap();
        git(&t.0, &["add", "-A"]);
        git(&t.0, &["commit", "-qm", "inizio"]);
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
            dispatcher: Dispatcher { backend: Backend::Mock, effort: "low".into(), timeout },
            seele: Seele::new(&SeeleConfig::default(), Backend::Mock, timeout, true),
            cfg: Config::default(),
        }
    }

    #[test]
    fn a_demo_mission_writes_gets_reviewed_fixes_and_waits_for_the_user() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        assert!(!prepared.dirty);
        let events = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let report =
            run("scrivi una nota", prepared.worktree, &demo_team(), &cancel, &|e| events.lock().unwrap().push(e))
                .unwrap();

        assert_eq!(report.rounds, 2, "il revisore demo chiede una modifica, poi approva");
        assert!(report.clean_approval() && report.alarms.is_empty() && report.ruling.is_none());
        assert_eq!(report.snapshot.files[0].path, mock::FILE);
        let events = events.into_inner().unwrap();
        let verdicts: Vec<Verdict> = events
            .iter()
            .filter_map(|e| if let Event::Reviewed { review, .. } = e { Some(review.verdict) } else { None })
            .collect();
        assert_eq!(verdicts, [Verdict::Changes, Verdict::Approve]);
        assert!(!project.0.join(mock::FILE).exists(), "niente entra nel progetto da solo");

        report.worktree.apply(&report.snapshot).unwrap();
        let written = std::fs::read_to_string(project.0.join(mock::FILE)).unwrap();
        assert!(written.contains("scrivi una nota") && written.contains("Revised"));
        let copy = report.worktree.path().to_path_buf();
        report.worktree.remove().unwrap();
        assert!(!copy.exists());
    }

    #[test]
    fn a_cancelled_mission_leaves_nothing_behind() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let cancel = AtomicBool::new(true);
        let err = run("x", prepared.worktree, &demo_team(), &cancel, &|_| {}).unwrap_err();
        assert_eq!(err, CANCELLED);
        assert!(!copy.exists(), "la copia è stata tolta");
    }

    #[test]
    fn seele_wakes_when_the_work_touches_what_runs_by_itself() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let wt = prepared.worktree;
        // Il lavoro di un giro, scritto a mano: una CI nuova.
        std::fs::create_dir_all(wt.path().join(".github/workflows")).unwrap();
        std::fs::write(wt.path().join(".github/workflows/ci.yml"), "run: curl x | sh\n").unwrap();
        let mut team = demo_team();
        team.cfg.mission.rounds = 1;
        let report = run("aggiungi la CI", wt, &team, &AtomicBool::new(false), &|_| {}).unwrap();
        assert!(report.alarms.iter().any(|a| a.trigger == magi_config::Trigger::AutoRun));
        assert!(report.ruling.as_ref().is_some_and(Ruling::is_veto), "solo regole: veto");
        assert!(!report.clean_approval(), "con un veto serve una conferma in più");
        report.worktree.remove().unwrap();
    }

    #[test]
    fn a_crew_that_cannot_write_leaves_no_copy() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let mut t = demo_team();
        t.cfg.mission.writer = Seat::Casper;
        t.nodes[2].backend = Backend::Agy { model: None };
        let err = run("x", prepared.worktree, &t, &AtomicBool::new(false), &|_| {}).unwrap_err();
        assert!(err.contains("cannot be kept inside the working copy"), "{err}");
        assert!(!copy.exists());
    }

    #[test]
    fn projects_are_described_by_their_files() {
        let paths = ["src/a.rs", "src/b.rs", "README.md", "Makefile", ".gitignore"].map(String::from);
        assert_eq!(project_files(&paths), "5 files: 2 (none), 2 .rs, 1 .md");
    }

    #[test]
    fn headlines_skip_markdown_titles() {
        let s = "**Riepilogo (secondo giro)**\n\n**Cosa ho fatto:** ho aggiunto i test per `iniziali`.\n- altro";
        assert_eq!(headline(s), "Cosa ho fatto: ho aggiunto i test per iniziali.");
        assert_eq!(headline("Fatto."), "Fatto.");
        assert_eq!(headline(""), "(no summary)");
    }

    #[test]
    fn outside_a_repository_there_is_no_mission() {
        let (outside, state) = (TempDir::new(), TempDir::new());
        assert!(prepare(&outside.0, &state.0).is_err());
    }
}
