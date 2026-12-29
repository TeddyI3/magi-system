//! The course of a mission: who works, when, and on what. Readers (Uriel, Raguel) work
//! side by side; whoever writes is alone ([`magi_angels::Host`] enforces it). What can be
//! done without a model, magi does by itself: running the tests, comparing two versions,
//! telling whether something went wrong.

use crate::audit::{self, Audit, Reach};
use crate::base;
use crate::bench::{self, Bench};
use crate::memory::{self, FOLDER};
use crate::note::{self, Copy, Note};
use crate::prompts::{self, ReviewRequest, TestRequest, WriteRequest};
use crate::review::{self, Review, Severity};
use crate::scout::{self, FOCUS, Finding};
use crate::trial::{self, Outcome, Trial};
use crate::{Brief, CANCELLED, Event, Phase, Plan, Report, Said, Team, Verdict, diff, mock, plan, project_files, tree};
use magi_angels::{Agent, AgentEvent, Casting, Course, Host, Order, Request, StandIn, cast};
use magi_backends::{Place, Reply};
use magi_council::NodeId;
use magi_council::seele::{self, Ruling, Subject, Work};
use magi_git::{Mark, Snapshot, Worktree};
use magi_router as router;
use magi_text as text;
use magi_text::fence::Fence;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How much of the diff a reviewer sees (the rest it reads from the files, if it can).
const REVIEW_DIFF: usize = 60_000;
/// Files larger than this are not opened to count their lines.
const NOTE_FILE: u64 = 4 * 1024 * 1024;
/// How much of the diff SEELE sees.
const SEELE_DIFF: usize = 20_000;
/// Tests that take longer than this do not run a second time on the project as it was.
const SHORT_RUN: Duration = Duration::from_secs(120);

/// A mission under way: what every phase needs.
struct Flow<'a> {
    brief: &'a Brief,
    /// The request as the agents read it, with what is known of the project.
    task: String,
    wt: &'a Worktree,
    team: &'a Team,
    cancel: &'a AtomicBool,
    emit: &'a (dyn Fn(Event) + Sync),
    host: Host<'a>,
    bench: Bench,
    /// The project's files, as the agents read them.
    files: String,
    /// What went wrong on the way, for SEELE.
    troubles: &'a Mutex<Vec<String>>,
}

/// Text on its way to an agent: real secrets are redacted for the cloud, the code stays readable.
fn hide(a: &Agent, s: &str) -> String {
    if a.node.backend.place() == Place::Cloud { router::redact_code(s).0 } else { s.to_string() }
}

/// Everything said so far by the agents that changed the files.
fn all_said(said: &[Said]) -> String {
    said.iter().map(|s| format!("{}: {}", s.angel.name(), s.text)).collect::<Vec<_>>().join("\n")
}

/// What there is in the copy now, for whoever goes on with the work. `named` finds the
/// places to open first.
pub(crate) fn state(
    wt: &Worktree,
    snap: &Snapshot,
    said: &[Said],
    named: impl FnOnce(&Copy) -> Vec<(String, u32)>,
) -> Note {
    let (root, files) = (wt.path().display().to_string(), wt.tracked());
    let real = wt.path().canonicalize().unwrap_or_else(|_| wt.path().to_path_buf());
    let length = |path: &str| {
        // Never through a link, not even one of its folders: the writer chooses where it points.
        let path = real.join(path).canonicalize().ok().filter(|p| *p == real.join(path))?;
        let plain = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= NOTE_FILE);
        let text = plain.then(|| std::fs::read(&path).ok()).flatten()?;
        let whole = text.iter().filter(|b| **b == b'\n').count();
        u32::try_from(whole + usize::from(text.last().is_some_and(|b| *b != b'\n'))).ok()
    };
    let copy = Copy { root: &root, files: &files, length: &length };
    let named = named(&copy);
    Note::new(snap, said, &named, &copy)
}

/// METATRON's part: what the request is and who has the advantage for each job.
pub(crate) fn dispatch(
    brief: &Brief,
    root: &Path,
    paths: &[String],
    team: &Team,
    cancel: &AtomicBool,
) -> Result<Casting, String> {
    let request = Request {
        text: &brief.short,
        project: &project_files(paths),
        asked: brief.course,
        explored: paths.is_empty() || !brief.recalled.is_empty(),
        itself: base::is_magi(root),
    };
    cast(&request, &team.nodes, &team.cfg, &team.choir, cancel)
}

pub(crate) fn run(
    brief: &Brief,
    wt: &Worktree,
    team: &Team,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<Report, String> {
    let stopped = || cancel.load(Ordering::Relaxed);
    if stopped() {
        return Err(CANCELLED.into());
    }
    let paths = wt.tracked();
    emit(Event::Phase(Phase::Casting, 1));
    let casting = dispatch(brief, wt.path(), &paths, team, cancel)?;
    if stopped() {
        return Err(CANCELLED.into());
    }
    emit(Event::Cast(Box::new(casting.clone())));

    let troubles = Mutex::new(Vec::new());
    let agents = |e: AgentEvent| {
        if let AgentEvent::StoodIn { angel, node, why, .. } = &e {
            let what = format!("SEELE's model stood in for {} of {}", angel.name(), node.name());
            let mut list = troubles.lock().unwrap_or_else(PoisonError::into_inner);
            list.push(format!("{what} ({})", text::one_line(why, 160)));
        }
        emit(Event::Agent(e));
    };
    let s = &team.seele;
    let stand_in = (team.cfg.seele.stand_in && s.enabled && s.backend.place() == Place::Local && !s.backend.is_mock())
        .then(|| StandIn {
            backend: s.backend.clone(),
            effort: s.effort.clone(),
            budget: team.cfg.seele.stand_in_chars,
            caged: team.cfg.security.cage,
        });
    // For whoever stands in for a CLI that failed halfway: the work may have begun.
    let begun = || match wt.snapshot() {
        Ok(snap) => state(wt, &snap, &[], |_| Vec::new()).as_text(&Fence::new()),
        Err(_) => String::new(),
    };
    let host = Host::new(wt.path(), team.cfg.angels.bounded().at_once, cancel, &agents)
        .with_stand_in(stand_in, &begun)
        .with_local(team.cfg.seele.stand_in_chars, team.cfg.security.cage)
        .with_web(casting.reading.trade.needs_the_web());
    let bench = Bench::new(wt.repo(), wt.path(), team.cfg.security.cage);
    let course = casting.reading.course;
    // Whoever looks for holes looks with its own eyes, not with what the project says of itself.
    let known = if course == Course::Audit { String::new() } else { brief.known.as_text() };
    let task = format!("{}{known}", brief.task);
    let flow = Flow { brief, task, wt, team, cancel, emit, host, bench, files: tree(&paths), troubles: &troubles };
    let mut report = Report::new(course, casting.crew, wt.snapshot()?);
    match report.course {
        Course::Create => flow.create(&mut report)?,
        Course::Test => flow.prove(&mut report)?,
        Course::Audit => flow.audit(&mut report)?,
    }
    flow.check_stop()?;
    flow.remember(&mut report)?;
    flow.close(&mut report);
    flow.check_stop()?;
    Ok(report)
}

impl Flow<'_> {
    fn emit(&self, e: Event) {
        (self.emit)(e)
    }

    fn check_stop(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }

    fn trouble(&self, what: String) {
        self.troubles.lock().unwrap_or_else(PoisonError::into_inner).push(text::one_line(&what, 300));
    }

    /// Something is made: explore, plan, write; then test, review and fix, in rounds.
    fn create(&self, r: &mut Report) -> Result<(), String> {
        self.explore(r)?;
        self.plan(r)?;
        // The work as the reviewers last saw it.
        let mut seen: Option<Mark> = None;
        for round in 1..=r.crew.rounds {
            self.check_stop()?;
            if round == 1 {
                self.write(r)?;
            } else {
                self.emit(Event::Phase(Phase::Fixing, round));
                if let Err(e) = self.fix(r, round) {
                    self.check_stop()?;
                    r.problems.push(format!("the fix failed ({e}): the rulings are from the previous round"));
                    break;
                }
            }
            self.check_stop()?;
            r.rounds = round;
            r.snapshot = self.wt.snapshot()?;
            if r.snapshot.is_empty() {
                r.problems.push("no file was changed".into());
                return Ok(());
            }
            let shown = self.look(r, round, seen.as_ref())?;
            let good =
                |r: &Report| r.verdict() == Some(Verdict::Approve) && !r.trial.as_ref().is_some_and(Trial::to_fix);
            // They approved what was under their eyes. What Remiel wrote meanwhile goes to one of
            // them before the approval counts; in another round they would all see it.
            if good(r) && !self.wt.since(&shown)?.is_empty() && !self.last_look(r, round, &shown, "")? {
                r.problems.push(UNSEEN_TESTS.into());
            }
            seen = Some(shown);
            if r.reviews.is_empty() || good(r) {
                break;
            }
        }
        self.mend(r, seen.as_ref())?;
        if r.reviews.is_empty() {
            r.problems.push("nobody reviewed the work".into());
        }
        Ok(())
    }

    /// Remiel tests and the Raguels read, at the same time when both have models to wait for.
    /// The Raguels then read a copy that stays still: tests being written, or run on the
    /// project as it was, must not change the files under their eyes. Returns the work as the
    /// Raguels saw it.
    fn look(&self, r: &mut Report, round: u8, seen: Option<&Mark>) -> Result<Mark, String> {
        let again = r.trial.as_ref().is_some_and(|t| t.serious().next().is_none());
        if again || r.crew.remiel.is_none() || r.crew.raguel.is_empty() || self.host.one_at_a_time() {
            self.test(r, round)?;
            self.judge(r, round, seen)?;
            return self.wt.mark();
        }
        // Whatever git is asked for comes first: from here on the copy is in Remiel's hands.
        let look = Look { round, news: self.news(seen)?, testing: true, open: "" };
        let (shown, still) = (self.wt.mark()?, self.wt.still()?);
        let (trial, reviews) = self.host.reading_apart(still.path(), || {
            std::thread::scope(|s| {
                let reviews = s.spawn(|| self.rulings(r, &r.crew.raguel, &look));
                (self.trial(r, round), reviews.join().unwrap_or_else(|_| Err("the reviewers broke down".into())))
            })
        });
        (r.trial, r.reviews) = (trial?, reviews?);
        r.snapshot = self.wt.snapshot()?;
        Ok(shown)
    }

    /// The rounds are over and the tests fail: Raphael has one last turn, on that alone, and
    /// one reviewer looks at it. If it does not solve them the copy goes back to the version
    /// that was reviewed: a fix that solves nothing is worth less. `seen`: the work as the
    /// reviewers last saw it.
    fn mend(&self, r: &mut Report, seen: Option<&Mark>) -> Result<(), String> {
        let fails = |t: &Trial| matches!(t.outcome, Outcome::Failed { before: false, .. });
        // An old failure is not this work's. Tests that cannot run any more prove nothing.
        let solved = |t: &Trial| matches!(t.outcome, Outcome::Passed | Outcome::Failed { before: true, .. });
        let Some(mut trial) = r.trial.clone().filter(fails) else { return Ok(()) };
        if r.crew.raphael.is_none() {
            return Ok(());
        }
        let (reviewed, said) = (self.wt.mark()?, r.said.len());
        self.emit(Event::Phase(Phase::Fixing, r.rounds + 1));
        let fixed = self.fix(r, r.rounds + 1);
        self.check_stop()?;
        if fixed.is_ok() {
            self.emit(Event::Phase(Phase::Testing, r.rounds + 1));
            self.run_tests(r.course, &mut trial)?;
        }
        if fixed.is_err() || !solved(&trial) {
            self.wt.rewind(&reviewed)?;
            r.said.truncate(said);
            r.problems.push("a last fix did not make the tests pass: it was left out".into());
            r.snapshot = self.wt.snapshot()?;
            return Ok(());
        }
        let round = r.rounds + 1;
        self.emit(Event::Tested { by: None, round, trial: trial.clone() });
        // Tests that pass do not say that all Remiel had found is solved: whoever looks does.
        let open = review::wire_all(trial.serious());
        r.trial = Some(trial);
        r.snapshot = self.wt.snapshot()?;
        if !self.last_look(r, round, seen.unwrap_or(&reviewed), &open)? {
            r.problems.push(UNSEEN_FIX.into());
        } else if let Some(t) = &mut r.trial {
            t.found.retain(|i| i.severity == Severity::Low);
        }
        Ok(())
    }

    /// What changed after `before`, as one reviewer sees it: one who was not satisfied, if
    /// there is one. `open`: what Remiel had found, to check too. Did anybody answer?
    fn last_look(&self, r: &mut Report, round: u8, before: &Mark, open: &str) -> Result<bool, String> {
        let content = |a: &&Agent| r.reviews.iter().any(|(id, x)| *id == a.id() && x.verdict == Verdict::Approve);
        let Some(one) = r.crew.raguel.iter().min_by_key(content) else { return Ok(false) };
        let look = Look { round, news: self.news(Some(before))?, testing: false, open };
        let ruled = self.rulings(r, std::slice::from_ref(one), &look)?;
        let Some((by, review)) = ruled.into_iter().next() else { return Ok(false) };
        r.reviews.retain(|(id, _)| *id != by);
        r.reviews.insert(0, (by, review));
        Ok(true)
    }

    /// Something is tried: Remiel tests, magi runs the tests, Raguel judges the report.
    fn prove(&self, r: &mut Report) -> Result<(), String> {
        self.explore(r)?;
        r.rounds = 1;
        self.test(r, 1)?;
        if r.trial.is_none() {
            return Err("nobody could test it: see what the tester says above".into());
        }
        self.judge(r, 1, None)?;
        if r.reviews.is_empty() && !r.crew.raguel.is_empty() {
            r.problems.push("nobody checked the report".into());
        }
        Ok(())
    }

    /// Something is examined: the auditors, each on its share, then each on what another found.
    fn audit(&self, r: &mut Report) -> Result<(), String> {
        r.rounds = 1;
        self.emit(Event::Phase(Phase::Auditing, 1));
        let auditors = r.crew.raguel.clone();
        let shares = audit::shares(auditors.len());
        let work: Vec<(&Agent, &(String, String))> = auditors.iter().zip(&shares).collect();
        let reports = self.host.together(&work, |_, (a, (name, share))| {
            let report = self.host.send(a, name, |desk| {
                if a.is_mock() {
                    return Ok(mock::audit(a.id(), name));
                }
                let system = prompts::audit_system(a, share, auditors.len() > 1);
                let user = prompts::explore_request(&self.task, &self.files, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&audit::schema()) };
                audit::parse(&desk.call(&order)?.text, a.id(), name)
            });
            if let Ok(found) = &report {
                self.emit(Event::Audited(found.clone()));
            }
            report.map_err(|e| (name.clone(), format!("{}: {e}", a.name())))
        });
        self.check_stop()?;
        let (reports, failed): (Vec<_>, Vec<_>) = reports.into_iter().partition(Result::is_ok);
        let reports: Vec<audit::Report> = reports.into_iter().flatten().collect();
        let (failed, errors): (Vec<String>, Vec<String>) = failed.into_iter().filter_map(Result::err).unzip();
        let declined = reports.iter().filter(|r| r.reach == Reach::Nothing);
        let mut why: Vec<String> = declined.map(|r| format!("{}: {}", r.by.name(), r.covered)).collect();
        why.extend(errors);
        let why = why.join(" · ");
        if reports.iter().all(|r| r.reach == Reach::Nothing) {
            return Err(format!("nobody examined the project ({why})"));
        }
        let mut found = Audit::gather(reports, failed);
        if !found.unseen.is_empty() {
            self.trouble(format!("nobody examined {} ({why})", found.unseen.join(", ")));
        }
        let duties = found.duties(&auditors);
        if !duties.is_empty() {
            self.emit(Event::Phase(Phase::Checking, 1));
        }
        let answers = self.host.together(&duties, |_, duty| {
            let (a, n) = (&duty.checker, duty.check.len());
            let task = format!("{} found by others", trial::problems(n));
            let answers = self.host.send(a, &task, |desk| {
                if a.is_mock() {
                    return Ok(mock::check(n));
                }
                let (theirs, own) = found.told(duty);
                let user = prompts::check_request(&hide(a, &theirs), &hide(a, &own), &Fence::new());
                let system = prompts::check_system(a, !own.is_empty());
                let order = Order { system: &system, user: &user, schema: Some(&audit::check_schema()) };
                audit::parse_checks(&desk.call(&order)?.text)
            });
            if let Ok(list) = &answers {
                let refuted = list.iter().filter(|x| x.verdict == audit::Verdict::Refuted).count();
                self.emit(Event::Checked { by: a.id(), findings: n, refuted });
            }
            answers
        });
        self.check_stop()?;
        let mut why: Vec<String> = Vec::new();
        let mut said = Vec::new();
        for (duty, answers) in duties.into_iter().zip(answers) {
            match answers {
                Ok(list) => said.push((duty, list)),
                Err(e) => why.push(format!("{}: {e}", duty.checker.name())),
            }
        }
        found.settle(&said);
        // A checker that failed, one that skipped some, or nobody else to ask.
        let alone = found.found.iter().filter(|f| f.check.is_none()).count();
        if alone > 0 {
            let why = if why.is_empty() { String::new() } else { format!(" ({})", why.join("; ")) };
            self.trouble(format!("{} checked by nobody else{why}", trial::problems(alone)));
        }
        r.audit = Some(found);
        Ok(())
    }

    /// The Uriels, side by side, each looking at something else. A scout that comes back
    /// empty-handed does not stop the mission.
    fn explore(&self, r: &mut Report) -> Result<(), String> {
        if r.crew.uriel.is_empty() {
            return Ok(());
        }
        self.emit(Event::Phase(Phase::Exploring, 1));
        let found: Vec<Option<Finding>> = self.host.together(&r.crew.uriel, |i, a| {
            let (focus, what) = FOCUS[i % FOCUS.len()];
            let found = self.host.send(a, focus, |desk| {
                if a.is_mock() {
                    return Ok(mock::explore(a.id(), focus));
                }
                let system = prompts::explore_system(a, what);
                let user = prompts::explore_request(&self.task, &self.files, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&scout::schema()) };
                scout::parse(&desk.call(&order)?.text, a.id(), focus)
            });
            match &found {
                Ok(f) => self.emit(Event::Explored(f.clone())),
                Err(e) => self.trouble(format!("nobody explored {focus} ({e})")),
            }
            found.ok()
        });
        self.check_stop()?;
        r.findings = found.into_iter().flatten().collect();
        Ok(())
    }

    /// The design, if the crew has a Gabriel. A failed plan does not stop the mission.
    fn plan(&self, r: &mut Report) -> Result<(), String> {
        let Some(a) = &r.crew.gabriel else { return Ok(()) };
        self.emit(Event::Phase(Phase::Planning, 1));
        let plan: Result<Plan, String> = self.host.send(a, "the solution", |desk| {
            if a.is_mock() {
                return Ok(mock::plan());
            }
            let system = prompts::plan_system(a, r.crew.parts, r.crew.remiel.is_some());
            let findings = hide(a, &scout::as_text(&r.findings));
            let user = prompts::plan_request(&self.task, first_line(&self.files), &findings, &Fence::new());
            let order = Order { system: &system, user: &user, schema: Some(&plan::schema()) };
            plan::parse(&desk.call(&order)?.text, r.crew.parts)
        });
        self.check_stop()?;
        match plan {
            Ok(plan) => {
                self.emit(Event::Planned { by: a.id(), plan: plan.clone() });
                r.plan = Some(plan);
            }
            Err(error) => {
                self.trouble(format!("the work was written without a plan ({error})"));
                self.emit(Event::PlanFailed { error });
            }
        }
        Ok(())
    }

    /// Michael, once for every part of the plan. Without the first part there is no work;
    /// if a later one fails, what is there goes on and the user is told.
    fn write(&self, r: &mut Report) -> Result<(), String> {
        let a = r.crew.michael.clone().ok_or("nobody writes in this mission")?;
        self.emit(Event::Phase(Phase::Writing, 1));
        let titles: Vec<String> = r.plan.iter().flat_map(|p| &p.parts).map(|p| p.title.clone()).collect();
        let parts = titles.len().max(1);
        for part in 0..parts {
            let task = match titles.get(part) {
                Some(title) if parts > 1 => format!("part {}/{parts}: {title}", part + 1),
                _ => "the work".to_string(),
            };
            let fence = Fence::new();
            let before = match part {
                0 => String::new(),
                _ => hide(&a, &self.note(&self.wt.snapshot()?, &r.said, &[], None).as_text(&fence)),
            };
            let written = self.change(&a, &task, |user| {
                *user = prompts::write_request(
                    &WriteRequest {
                        brief: &self.task,
                        findings: &hide(&a, &scout::as_text(&r.findings)),
                        plan: r.plan.as_ref(),
                        part,
                        parts,
                        before: &before,
                    },
                    &fence,
                );
                let system = prompts::write_system(&a, r.plan.is_some(), r.crew.remiel.is_some());
                prompts::remembering(system, self.team.cfg.memory.enabled)
            });
            self.check_stop()?;
            match written {
                Ok(text) => r.said.push(Said::new(&a, 1, text)),
                Err(e) if part == 0 => return Err(e),
                Err(e) => {
                    r.problems.push(format!("part {} of {parts} was not written ({e})", part + 1));
                    break;
                }
            }
        }
        Ok(())
    }

    /// Raphael, on what the tests and the reviews found.
    fn fix(&self, r: &mut Report, round: u8) -> Result<(), String> {
        let a = r.crew.raphael.clone().ok_or("nobody fixes in this mission")?;
        let note = self.note(&r.snapshot, &r.said, &r.reviews, r.trial.as_ref());
        let text = self.change(&a, "what tests and reviews found", |user| {
            let reviews = r.reviews.iter().map(|(_, r)| r);
            let fence = Fence::new();
            *user = prompts::fix_request(&self.task, reviews, r.trial.as_ref(), &note.as_text(&fence), &fence);
            *user = hide(&a, user);
            prompts::remembering(prompts::fix_system(&a), self.team.cfg.memory.enabled)
        })?;
        r.said.push(Said::new(&a, round, text));
        Ok(())
    }

    /// The note for whoever goes on: what changed, what was said, what to open first.
    fn note(&self, snap: &Snapshot, said: &[Said], reviews: &[(NodeId, Review)], trial: Option<&Trial>) -> Note {
        state(self.wt, snap, said, |copy| {
            let issues = reviews.iter().flat_map(|(_, r)| &r.issues).chain(trial.iter().flat_map(|t| t.serious()));
            note::named(issues, trial, said, copy)
        })
    }

    /// Remiel, then magi's own run of the tests. After a fix the same tests run again
    /// without asking anybody, unless Remiel had something to say about the code. A tester
    /// that fails is told, but it is not a fault of the work.
    fn test(&self, r: &mut Report, round: u8) -> Result<(), String> {
        r.trial = self.trial(r, round)?;
        r.snapshot = self.wt.snapshot()?;
        Ok(())
    }

    fn trial(&self, r: &Report, round: u8) -> Result<Option<Trial>, String> {
        let Some(a) = r.crew.remiel.clone() else { return Ok(None) };
        self.emit(Event::Phase(Phase::Testing, round));
        let previous = r.trial.clone();
        if let Some(mut again) = previous.clone().filter(|t| t.serious().next().is_none()) {
            self.run_tests(r.course, &mut again)?;
            self.emit(Event::Tested { by: None, round, trial: again.clone() });
            return Ok(Some(again));
        }
        let changed = diff::stat_text(&r.snapshot.files);
        let files = if r.course == Course::Test { &self.files } else { &changed };
        let said = if r.course == Course::Test { scout::as_text(&r.findings) } else { all_said(&r.said) };
        let ask = |task: &str, previous: Option<&Trial>| {
            self.watching(|| {
                self.host.send(&a, task, |desk| {
                    if a.is_mock() {
                        return mock::trial(self.wt.path(), r.course, &self.task);
                    }
                    let system = prompts::test_system(&a, r.course, &self.bench.lent());
                    let (said, limits) = (&hide(&a, &said), &limits(r));
                    let request = TestRequest { brief: &self.task, files, said, limits, previous };
                    let user = prompts::test_request(&request, &Fence::new());
                    let order = Order { system: &system, user: &user, schema: Some(&trial::schema()) };
                    let mut t = trial::parse(&desk.call(&order)?.text)?;
                    if t.command.is_empty() && r.course == Course::Test {
                        t.command = bench::usual(self.wt.path()).unwrap_or_default().to_string();
                    }
                    Ok(t)
                })
            })
        };
        let mut trial = ask("the tests", previous.as_ref());
        self.check_stop()?;
        if let Ok(t) = &mut trial {
            self.run_tests(r.course, t)?;
            // They fail and nobody has said why: the tests themselves may be wrong.
            if matches!(t.outcome, Outcome::Failed { before: false, .. }) && t.found.is_empty() {
                let second = ask("why the tests fail", Some(t));
                self.check_stop()?;
                if let Ok(mut second) = second {
                    if second.command.is_empty() {
                        second.command = t.command.clone();
                    }
                    self.run_tests(r.course, &mut second)?;
                    *t = second;
                }
            }
        }
        match trial {
            Ok(t) => {
                self.emit(Event::Tested { by: Some(a.id()), round, trial: t.clone() });
                Ok(Some(t))
            }
            Err(error) => {
                self.trouble(format!("no report on the tests ({error})"));
                self.emit(Event::TestFailed { round, error });
                Ok(None)
            }
        }
    }

    /// magi runs the tests by itself, and undoes whatever the run leaves in the copy. If
    /// they fail they run once more on the project as it was: a failure that was already
    /// there is not this work's.
    fn run_tests(&self, course: Course, t: &mut Trial) -> Result<(), String> {
        t.outcome = Outcome::Nothing;
        if t.command.is_empty() {
            return Ok(());
        }
        self.emit(Event::Running(t.command.clone()));
        let work = self.wt.mark()?;
        let start = Instant::now();
        t.outcome = self.bench.run(&t.command, self.cancel);
        t.took = start.elapsed();
        self.wt.rewind(&work)?;
        self.check_stop()?;
        if course == Course::Create && matches!(t.outcome, Outcome::Failed { .. }) && t.took < SHORT_RUN {
            self.wt.rewind(&self.wt.start())?;
            let old = self.bench.run(&t.command, self.cancel);
            self.wt.rewind(&work)?;
            self.check_stop()?;
            let same = bench::same_failure(&t.outcome, &old);
            if let Outcome::Failed { before, .. } = &mut t.outcome {
                *before = same;
            }
        }
        Ok(())
    }

    /// The Raguels, side by side. The rulings of the ones who answered replace the
    /// previous ones: whoever does not answer never approves, and never hides the others.
    /// Whoever has seen the work before (`seen`) reads only what changed since.
    fn judge(&self, r: &mut Report, round: u8, seen: Option<&Mark>) -> Result<(), String> {
        r.reviews = self.rulings(r, &r.crew.raguel, &Look { round, news: self.news(seen)?, ..Look::default() })?;
        Ok(())
    }

    /// What changed since `seen`, cut to size.
    fn news(&self, seen: Option<&Mark>) -> Result<Option<(String, bool)>, String> {
        seen.map(|mark| Ok(diff::excerpt(&self.wt.since(mark)?, REVIEW_DIFF))).transpose()
    }

    fn rulings(&self, r: &Report, by: &[Agent], look: &Look) -> Result<Vec<(NodeId, Review)>, String> {
        let Look { round, news, testing, open } = look;
        let (round, testing) = (*round, *testing);
        let lead = r.crew.lead().cloned().filter(|_| !r.crew.raguel.is_empty());
        let Some(doer) = lead else { return Ok(r.reviews.clone()) };
        self.emit(Event::Phase(Phase::Reviewing, round));
        let whole = diff::excerpt(&r.snapshot.text(), REVIEW_DIFF);
        let trial = match &r.trial {
            _ if testing => "being written and run by another agent while you read: do not ask for them".into(),
            Some(t) if r.course == Course::Test => t.as_text(),
            Some(t) => t.headline(),
            None => String::new(),
        };
        // Remiel is one of those at work.
        let reviews = self.host.beside(usize::from(testing), by, |_, a| {
            let previous = r.reviews.iter().find(|(id, _)| *id == a.id()).map(|(_, r)| r).filter(|_| news.is_some());
            let (text, truncated) = news.as_ref().filter(|_| previous.is_some()).unwrap_or(&whole);
            let task = if r.course == Course::Test { "the report" } else { "the changes" };
            let review: Result<Review, String> = self.host.send(a, task, |desk| {
                if a.is_mock() {
                    return Ok(mock::review(if r.course == Course::Test { 2 } else { round }, &self.task));
                }
                let request = ReviewRequest {
                    brief: &self.task,
                    approach: r.plan.as_ref().map_or("", |p| &p.approach),
                    limits: &limits(r),
                    trial: &hide(a, &trial),
                    open: &hide(a, open),
                    files: &diff::stat_text(&r.snapshot.files),
                    diff: &hide(a, text),
                    truncated: *truncated,
                    previous,
                };
                let system = prompts::review_system(a, &doer, r.course);
                let user = prompts::review_request(&request, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&review::schema()) };
                review::parse(&desk.call(&order)?.text)
            });
            if !self.cancel.load(Ordering::Relaxed) {
                if let Err(e) = &review {
                    self.trouble(format!("no ruling from {} ({e})", a.name()));
                }
                self.emit(match &review {
                    Ok(r) => Event::Reviewed { by: a.id(), round, review: r.clone() },
                    Err(e) => Event::ReviewFailed { by: a.id(), round, error: e.clone() },
                });
            }
            review.ok().map(|r| (a.id(), r))
        });
        self.check_stop()?;
        Ok(reviews.into_iter().flatten().collect())
    }

    /// Sends somebody who changes the files, and tells which ones while it works. `order`
    /// writes the user prompt and returns the system one.
    fn change(&self, a: &Agent, task: &str, order: impl FnOnce(&mut String) -> String) -> Result<String, String> {
        let reply: Reply = self.watching(|| {
            self.host.send(a, task, |desk| {
                if a.is_mock() {
                    let fixes = a.angel == magi_angels::Angel::Raphael;
                    let copy = self.wt.path();
                    return if fixes { mock::fix(copy) } else { mock::write(copy, &self.brief.said) };
                }
                let mut user = String::new();
                let system = order(&mut user);
                desk.call(&Order { system: &system, user: &user, schema: None })
            })
        })?;
        let said = text::clean(&reply.text).trim().to_string();
        self.emit(Event::Wrote { by: a.id(), angel: a.angel, summary: said.clone(), denied: reply.denied });
        Ok(said)
    }

    /// Runs `job` and meanwhile, every second, tells which files changed.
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

    /// What the writers say is worth knowing next time becomes notes in the copy. After the
    /// reviews, which are about the work alone; before SEELE, which sees them, and the user.
    fn remember(&self, r: &mut Report) -> Result<(), String> {
        if !self.team.cfg.memory.enabled || !r.has_work() {
            return Ok(());
        }
        let (mut notes, mut lost) = memory::write_down(self.wt.path(), &r.said);
        if !notes.is_empty() {
            r.snapshot = self.wt.snapshot()?;
            let ignored = |p: &memory::Proposed| !memory::seen(p, &r.snapshot.files);
            if notes.iter().any(ignored) {
                memory::take_back(self.wt.path(), &mut notes, ignored)?;
                lost = Some(format!("git ignores {FOLDER}/ in this project"));
            }
        }
        if !notes.is_empty() || lost.is_some() {
            self.emit(Event::Noted { notes: notes.clone(), lost });
        }
        r.notes = notes;
        Ok(())
    }

    /// The end of the mission: everything that went wrong is put together, and SEELE wakes
    /// if there is a reason.
    fn close(&self, r: &mut Report) {
        r.troubles = std::mem::take(&mut *self.troubles.lock().unwrap_or_else(PoisonError::into_inner));
        r.troubles.extend(r.problems.iter().cloned());
        // When the test is the job, finding a failure is the job done.
        let done = |t: &&Trial| r.course == Course::Test && !matches!(t.outcome, Outcome::Impossible(_));
        r.troubles.extend(r.trial.as_ref().filter(|t| !done(t)).and_then(Trial::trouble));
        if let Some(v) = r.verdict().filter(|v| *v != Verdict::Approve) {
            let rounds = if r.rounds == 1 { "1 round".to_string() } else { format!("{} rounds", r.rounds) };
            r.troubles.push(format!("after {rounds} the review still {}", v.label().to_lowercase()));
        }
        let seele = &self.team.seele;
        r.alarms = seele::work_alarms(seele, &diff::work_files(&r.snapshot), &all_said(&r.said), &r.troubles);
        if r.alarms.is_empty() {
            return;
        }
        self.emit(Event::Alarms(r.alarms.clone()));
        self.emit(Event::Phase(Phase::Supervising, r.rounds.max(1)));
        let ruling = self.supervise(r);
        self.emit(Event::Ruled { ruling: ruling.clone(), place: seele.backend.place() });
        r.ruling = Some(ruling);
    }

    fn supervise(&self, r: &Report) -> Ruling {
        let mut verdict: Vec<String> =
            r.reviews.iter().map(|(by, r)| format!("{}: {} — {}", by.name(), r.verdict.label(), r.summary)).collect();
        verdict.extend(r.trial.as_ref().map(Trial::headline));
        verdict.extend(r.audit.as_ref().map(Audit::headline));
        verdict.extend(r.problems.iter().cloned());
        if verdict.is_empty() {
            verdict.push("no ruling".into());
        }
        let (excerpt, shortened) = diff::excerpt(&r.snapshot.text(), SEELE_DIFF);
        let names = |agents: &[Agent]| agents.iter().map(Agent::full_name).collect::<Vec<_>>().join(", ");
        let (doer, judges) = match r.crew.lead() {
            Some(lead) => (lead.full_name(), names(&r.crew.raguel)),
            None => (names(&r.crew.raguel), "each other".to_string()),
        };
        let summary = match &r.trial {
            Some(t) if r.course == Course::Test => t.as_text(),
            _ => all_said(&r.said),
        };
        let issues = match &r.audit {
            Some(a) => review::wire_all(a.standing().map(|f| &f.issue)),
            None => review::wire_all(r.reviews.iter().flat_map(|(_, r)| &r.issues)),
        };
        let work = Work {
            course: r.course,
            brief: &self.brief.short,
            writer: &doer,
            reviewer: if judges.is_empty() { "nobody" } else { &judges },
            facts: &facts(r, shortened),
            verdict: &verdict.join("\n"),
            issues: &issues,
            files: &diff::stat_text(&r.snapshot.files),
            summary: &summary,
            diff: &excerpt,
        };
        let cwd = self.wt.repo().display().to_string();
        let git = magi_git::status(self.wt.repo());
        let case = seele::Review { subject: Subject::Mission(&work), alarms: &r.alarms, cwd: &cwd, git_status: &git };
        let seele = &self.team.seele;
        seele::settle(seele, seele::review(seele, &case).map(|(r, _)| r).map_err(|e| format!("{e:#}")))
    }
}

/// What the plan told the user to expect or to decide.
fn limits(r: &Report) -> String {
    r.plan.as_ref().map_or(String::new(), |p| p.risks.join("\n"))
}

/// What the reviewers are told besides the work itself.
#[derive(Default)]
struct Look<'a> {
    round: u8,
    /// What changed since they saw it, and whether it was cut. `None`: they never saw it.
    news: Option<(String, bool)>,
    /// The tests are being written while they read.
    testing: bool,
    /// What Remiel had found before the last fix.
    open: &'a str,
}

/// Said when the last fix came after the last review.
const UNSEEN_FIX: &str = "the tests failed after the last review: one more fix made them pass, and no reviewer saw it";
/// Said when the reviewers approved while the tests were being written.
const UNSEEN_TESTS: &str = "the reviewers approved before the tests were written, and none of them saw the tests";

/// What magi knows by itself about the work, one fact a line, for SEELE. No word of a model
/// here: SEELE takes these lines as certain. (The command of the tests is one: it stays in
/// the verdict.)
pub(crate) fn facts(r: &Report, shortened: bool) -> String {
    let mut out = Vec::new();
    if r.course != Course::Audit {
        // A fix takes the trial away until the tests have run again: this one is of the last version.
        out.push(match r.trial.as_ref().map(|t| &t.outcome) {
            Some(Outcome::Passed) => "after the last change magi itself ran the tests: they pass",
            Some(Outcome::Failed { before: false, .. }) => "after the last change magi itself ran the tests: they fail",
            Some(Outcome::Failed { before: true, .. }) => {
                "after the last change magi itself ran the tests: they fail, as they did before the work"
            }
            Some(Outcome::Impossible(_)) => "magi tried to run the tests and could not",
            Some(Outcome::Nothing) => "there was no test for magi to run",
            // It wins over what the agents say, so it must not deny the tests that they ran.
            None if r.crew.remiel.is_none() => {
                "this work had no tester, so magi itself ran no test; the agents may have run them"
            }
            None => "magi itself ran no test after the last change",
        });
    }
    if r.problems.iter().any(|p| p == UNSEEN_FIX) {
        out.push("the reviewers judged the version before the last fix: what they say may be solved since");
    }
    if r.problems.iter().any(|p| p == UNSEEN_TESTS) {
        out.push("the reviewers judged the work before its tests were written");
    }
    if r.snapshot.files.is_empty() {
        out.push("no file of the project was changed");
    }
    if !r.notes.is_empty() {
        out.push(
            "the changes in magi-notes/ are notes for later missions: magi wrote them, from the last words of whoever \
             did the work, after the reviews; the reviewers did not see them, and the user can leave them out",
        );
    }
    if shortened {
        out.push("the diff was shortened to fit here: what is missing from it is not missing from the work");
    }
    out.iter().map(|l| format!("- {l}")).collect::<Vec<_>>().join("\n")
}

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or_default()
}
