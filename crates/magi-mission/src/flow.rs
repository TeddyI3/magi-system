//! The course of a mission: who works, when, and on what. Readers (Uriel, Raguel) work
//! side by side; whoever writes is alone ([`magi_angels::Host`] enforces it). What can be
//! done without a model, magi does by itself: running the tests, comparing two versions,
//! telling whether something went wrong.

use crate::audit::{self, Audit};
use crate::base;
use crate::bench::{self, Bench};
use crate::note::{self, Copy, Note};
use crate::prompts::{self, ReviewRequest, TestRequest, WriteRequest};
use crate::review::{self, Review};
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
    let stand_in =
        (team.cfg.seele.stand_in && s.enabled && s.backend.place() == Place::Local && !s.backend.is_mock()).then(
            || StandIn { backend: s.backend.clone(), effort: s.effort.clone(), budget: team.cfg.seele.stand_in_chars, caged: team.cfg.security.cage },
        );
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
    let flow = Flow { brief, wt, team, cancel, emit, host, bench, files: tree(&paths), troubles: &troubles };
    let mut report = Report::new(casting.reading.course, casting.crew, wt.snapshot()?);
    match report.course {
        Course::Create => flow.create(&mut report)?,
        Course::Test => flow.prove(&mut report)?,
        Course::Audit => flow.audit(&mut report)?,
    }
    flow.check_stop()?;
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
            self.test(r, round)?;
            self.judge(r, round, seen.as_ref())?;
            seen = Some(self.wt.mark()?);
            let to_fix = r.trial.as_ref().is_some_and(Trial::to_fix);
            if r.reviews.is_empty() || (r.verdict() == Some(Verdict::Approve) && !to_fix) {
                break;
            }
        }
        if r.reviews.is_empty() {
            r.problems.push("nobody reviewed the work".into());
        }
        Ok(())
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
                let user = prompts::explore_request(&self.brief.task, &self.files, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&audit::schema()) };
                audit::parse(&desk.call(&order)?.text, a.id(), name)
            });
            match &report {
                Ok(found) => self.emit(Event::Audited(found.clone())),
                Err(e) => self.trouble(format!("nobody examined {name} ({e})")),
            }
            report.ok()
        });
        self.check_stop()?;
        let reports: Vec<audit::Report> = reports.into_iter().flatten().collect();
        if reports.is_empty() {
            return Err("no auditor gave a report: see what each one says above".into());
        }
        let missing = auditors.len() - reports.len();
        if missing > 0 {
            r.problems.push(format!("{missing} of {} auditors gave no report", auditors.len()));
        }
        let mut found = Audit::gather(reports);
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
                let user = prompts::explore_request(&self.brief.task, &self.files, &Fence::new());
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
            let system = prompts::plan_system(a, r.crew.parts);
            let findings = hide(a, &scout::as_text(&r.findings));
            let user = prompts::plan_request(&self.brief.task, first_line(&self.files), &findings, &Fence::new());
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
                        brief: &self.brief.task,
                        findings: &hide(&a, &scout::as_text(&r.findings)),
                        plan: r.plan.as_ref(),
                        part,
                        parts,
                        before: &before,
                    },
                    &fence,
                );
                prompts::write_system(&a, r.plan.is_some(), r.crew.remiel.is_some())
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
            *user = prompts::fix_request(&self.brief.task, reviews, r.trial.as_ref(), &note.as_text(&fence), &fence);
            *user = hide(&a, user);
            prompts::fix_system(&a)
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
        let Some(a) = r.crew.remiel.clone() else { return Ok(()) };
        self.emit(Event::Phase(Phase::Testing, round));
        let previous = r.trial.take();
        if let Some(mut again) = previous.clone().filter(|t| t.serious().next().is_none()) {
            self.run_tests(r.course, &mut again)?;
            self.emit(Event::Tested { by: None, round, trial: again.clone() });
            r.trial = Some(again);
            return Ok(());
        }
        let changed = diff::stat_text(&r.snapshot.files);
        let files = if r.course == Course::Test { &self.files } else { &changed };
        let said = if r.course == Course::Test { scout::as_text(&r.findings) } else { all_said(&r.said) };
        let ask = |task: &str, previous: Option<&Trial>| {
            self.watching(|| {
                self.host.send(&a, task, |desk| {
                    if a.is_mock() {
                        return Ok(mock::trial(r.course));
                    }
                    let system = prompts::test_system(&a, r.course, &self.bench.lent());
                    let request = TestRequest { brief: &self.brief.task, files, said: &hide(&a, &said), previous };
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
                r.trial = Some(t);
            }
            Err(error) => {
                self.trouble(format!("no report on the tests ({error})"));
                self.emit(Event::TestFailed { round, error });
            }
        }
        r.snapshot = self.wt.snapshot()?;
        Ok(())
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
        let Some(doer) = r.crew.lead().cloned().filter(|_| !r.crew.raguel.is_empty()) else { return Ok(()) };
        self.emit(Event::Phase(Phase::Reviewing, round));
        let whole = diff::excerpt(&r.snapshot.text(), REVIEW_DIFF);
        let news = match seen {
            Some(mark) => Some(diff::excerpt(&self.wt.since(mark)?, REVIEW_DIFF)),
            None => None,
        };
        let trial = match &r.trial {
            Some(t) if r.course == Course::Test => t.as_text(),
            Some(t) => t.headline(),
            None => String::new(),
        };
        let reviews = self.host.together(&r.crew.raguel, |_, a| {
            let previous = r.reviews.iter().find(|(id, _)| *id == a.id()).map(|(_, r)| r).filter(|_| news.is_some());
            let (text, truncated) = news.as_ref().filter(|_| previous.is_some()).unwrap_or(&whole);
            let task = if r.course == Course::Test { "the report" } else { "the changes" };
            let review: Result<Review, String> = self.host.send(a, task, |desk| {
                if a.is_mock() {
                    return Ok(mock::review(if r.course == Course::Test { 2 } else { round }));
                }
                let request = ReviewRequest {
                    brief: &self.brief.task,
                    approach: r.plan.as_ref().map_or("", |p| &p.approach),
                    trial: &hide(a, &trial),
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
        r.reviews = reviews.into_iter().flatten().collect();
        Ok(())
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
        let (excerpt, _) = diff::excerpt(&r.snapshot.text(), SEELE_DIFF);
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

fn first_line(s: &str) -> &str {
    s.lines().next().unwrap_or_default()
}
