//! The course of a mission: who works, when, and on what. Readers (Uriel, Raguel) work
//! side by side; whoever writes is alone ([`magi_angels::Host`] enforces it). What can be
//! done without a model, magi does by itself: running the tests, comparing two versions,
//! telling whether something went wrong. Between one phase and the next, `steer` is at the
//! helm; an audit has its own course, in `inspect`.

use crate::base;
use crate::bench::{self, Bench};
use crate::needs::{self, Voice};
use crate::prompts::{self, FixRequest, PlanRequest, ReviewRequest, TestRequest, WriteRequest};
use crate::review::{self, Review};
use crate::scout::{self, ABROAD, FOCUS, Finding};
use crate::trial::{self, Outcome, Suite, Trial};
use crate::{
    Ask, Brief, CANCELLED, Emit, Event, Phase, Plan, Report, Said, Team, Verdict, diff, mock, plan, project_files, tree,
};
use magi_angels::{Agent, AgentEvent, Angel, Casting, Course, Host, Order, Outlook, Request, StandIn, Web, cast};
use magi_backends::{Place, Reply, refused};
use magi_council::seele::{self, Ruling, Subject, Work};
use magi_git::{Mark, Worktree};
use magi_router as router;
use magi_text as text;
use magi_text::fence::Fence;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How much of the diff a reviewer sees (the rest it reads from the files, if it can).
const REVIEW_DIFF: usize = 60_000;
/// How much of the diff SEELE sees.
const SEELE_DIFF: usize = 20_000;
/// Tests that take longer than this do not run a second time on the project as it was.
const SHORT_RUN: Duration = Duration::from_secs(120);

/// Where a mission runs, and who follows it.
#[derive(Clone, Copy)]
pub(crate) struct Scene<'a> {
    pub brief: &'a Brief,
    pub wt: &'a Worktree,
    pub team: &'a Team,
    pub cancel: &'a AtomicBool,
    pub emit: Emit<'a>,
    pub ask: Ask<'a>,
}

/// A mission under way: what every phase needs.
pub(crate) struct Flow<'a> {
    pub(crate) brief: &'a Brief,
    pub(crate) wt: &'a Worktree,
    pub(crate) team: &'a Team,
    pub(crate) cancel: &'a AtomicBool,
    emit: Emit<'a>,
    pub(crate) ask: Ask<'a>,
    pub(crate) host: Host<'a>,
    bench: Bench,
    /// The project's files, as the agents read them.
    pub(crate) files: String,
    /// What the web is to this request.
    web: Web,
    /// What the seats are weighed with from here on.
    pub(crate) outlook: Mutex<Outlook<'a>>,
    /// Somebody has just failed: its plan may have run out.
    pub(crate) doubt: &'a AtomicBool,
    /// What went wrong on the way, for SEELE.
    troubles: &'a Mutex<Vec<String>>,
}

/// Text on its way to an agent: real secrets are redacted for the cloud, the code stays readable.
pub(crate) fn hide(a: &Agent, s: &str) -> String {
    if a.node.backend.place() == Place::Cloud { router::redact_code(s).0 } else { s.to_string() }
}

/// Everything said so far by the agents that changed the files.
fn all_said(said: &[Said]) -> String {
    said.iter().map(|s| format!("{}: {}", s.angel.name(), s.text)).collect::<Vec<_>>().join("\n")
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
        recalled: !brief.recalled.is_empty(),
        itself: base::is_magi(root),
    };
    cast(&request, &team.nodes, &team.cfg, &team.choir, cancel)
}

pub(crate) fn run(scene: Scene) -> Result<Report, String> {
    let Scene { brief, wt, team, cancel, emit, .. } = scene;
    let stopped = || cancel.load(Ordering::Relaxed);
    if stopped() {
        return Err(CANCELLED.into());
    }
    emit(Event::Phase(Phase::Casting, 1));
    let casting = dispatch(brief, wt.path(), &wt.tracked(), team, cancel)?;
    if stopped() {
        return Err(CANCELLED.into());
    }
    emit(Event::Cast(Box::new(casting.clone())));

    let mut report = Report::new(casting.clone(), wt.snapshot()?);
    aboard(scene, &casting, |flow| {
        match report.course {
            Course::Create => flow.create(&mut report)?,
            Course::Test => flow.prove(&mut report)?,
            Course::Audit => flow.audit(&mut report)?,
        }
        flow.check_stop()?;
        flow.close(&mut report);
        flow.check_stop()
    })?;
    Ok(report)
}

/// Sets up what every phase needs, and has `job` done with it.
pub(crate) fn aboard<T>(
    scene: Scene,
    casting: &Casting,
    job: impl FnOnce(&Flow) -> Result<T, String>,
) -> Result<T, String> {
    let Scene { brief, wt, team, cancel, emit, ask } = scene;
    let (troubles, doubt) = (Mutex::new(Vec::new()), AtomicBool::new(false));
    let agents = |e: AgentEvent| {
        match &e {
            AgentEvent::StoodIn { angel, node, why, .. } => {
                let what = format!("SEELE's model stood in for {} of {}", angel.name(), node.name());
                let mut list = troubles.lock().unwrap_or_else(PoisonError::into_inner);
                list.push(format!("{what} ({})", text::one_line(why, 160)));
                doubt.store(true, Ordering::Relaxed);
            }
            // Whoever refuses has not run out of anything.
            AgentEvent::Ended { error: Some(e), .. } if !refused(e) => doubt.store(true, Ordering::Relaxed),
            _ => {}
        }
        emit(Event::Agent(e));
    };
    let s = &team.seele;
    let stand_in =
        (team.cfg.seele.stand_in && s.enabled && s.backend.place() == Place::Local && !s.backend.is_mock()).then(
            || StandIn { backend: s.backend.clone(), effort: s.effort.clone(), budget: team.cfg.seele.stand_in_chars },
        );
    let host = Host::new(wt.path(), team.cfg.angels.bounded().at_once, cancel, &agents).with_stand_in(stand_in);
    let outlook = Mutex::new(Outlook::new(casting, &team.nodes, &team.cfg, &team.choir));
    let (bench, files, web) = (Bench::new(wt.repo(), wt.path()), tree(&wt.tracked()), casting.reading.web);
    let (doubt, troubles) = (&doubt, &troubles);
    job(&Flow { brief, wt, team, cancel, emit, ask, host, bench, files, web, outlook, doubt, troubles })
}

impl Flow<'_> {
    pub(crate) fn emit(&self, e: Event) {
        (self.emit)(e)
    }

    pub(crate) fn check_stop(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }

    pub(crate) fn trouble(&self, what: String) {
        self.troubles.lock().unwrap_or_else(PoisonError::into_inner).push(text::one_line(&what, 300));
    }

    /// The request, with what was settled on the way.
    fn task(&self, r: &Report) -> String {
        needs::task(&self.brief.task, &r.settled)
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
                self.write(r, 0)?;
            } else if let Err(e) = self.fix(r, round, "") {
                self.check_stop()?;
                // Half a fix is nobody's work: the copy goes back to what was reviewed.
                seen.as_ref().map_or(Ok(()), |mark| self.wt.rewind(mark))?;
                r.problems.push(format!("the fix failed ({e}): the rulings are from the previous round"));
                break;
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

    /// The Uriels, side by side, each looking at something else, in the project or on the
    /// web. The two never meet: who is on the web reads the request and no file, and what
    /// it brings is all that the others know of the world outside. A scout that comes back
    /// empty-handed does not stop the mission, unless the answer was out there.
    fn explore(&self, r: &mut Report) -> Result<(), String> {
        let near = r.crew.uriel.iter().zip(FOCUS.iter().cycle());
        let far = r.crew.abroad.iter().zip(ABROAD.iter().cycle());
        let scouts: Vec<(&Agent, &(&str, &str))> = near.chain(far).collect();
        if scouts.is_empty() {
            return Ok(());
        }
        self.emit(Event::Phase(Phase::Exploring, 1));
        let found = self.host.together(&scouts, |_, (a, focus)| self.scout(a, focus, None));
        self.check_stop()?;
        r.findings = found.into_iter().flatten().collect();
        let outside = r.findings.iter().any(|f| f.abroad);
        if self.web == Web::Needed && !outside {
            return Err("the answer is on the web and nobody could look it up (see above): nothing was written, it \
                        would have been made up"
                .into());
        }
        let voice = |by, lack: &needs::Lack| Voice { angel: Angel::Uriel, node: by, lack: lack.clone() };
        let voices = r.findings.iter().flat_map(|f| f.lacks.iter().map(|l| voice(f.by, l)));
        // Whoever looked at the project does not know what the other one brought from the web.
        let voices = voices.filter(|v| !(outside && matches!(v.lack, needs::Lack::Web(_)))).collect();
        self.provide(r, voices)?;
        Ok(())
    }

    /// One Uriel. `only`: the one thing to look up, for whoever goes on the web later.
    pub(crate) fn scout(&self, a: &Agent, (focus, what): &(&str, &str), only: Option<&str>) -> Option<Finding> {
        let found = self.host.send(a, focus, |desk| {
            if a.is_mock() {
                return Ok(mock::explore(a, focus));
            }
            let (system, user) = if a.abroad {
                // Not the whole task: the guide and what other missions found stay here.
                let asked = router::redact(&self.brief.short).0;
                (prompts::search_system(what), prompts::search_request(&asked, only))
            } else {
                let user = prompts::explore_request(&self.brief.task, &self.files, &Fence::new());
                (prompts::explore_system(a, what), user)
            };
            let order = Order { system: &system, user: &user, schema: Some(&scout::schema(a.abroad)) };
            scout::parse(&desk.call(&order)?.text, a, focus)
        });
        match &found {
            Ok(f) => self.emit(Event::Explored(f.clone())),
            Err(e) => self.trouble(format!("nobody explored {focus} ({e})")),
        }
        found.ok()
    }

    /// The design, if the crew has a Gabriel. He plans for what he would do; when something
    /// he lacked turns out otherwise he plans once more, and what he asks then goes straight
    /// to the writer. A failed plan does not stop the mission.
    fn plan(&self, r: &mut Report) -> Result<(), String> {
        self.look_again(r, &Angel::ALL);
        for last in [false, true] {
            let Some(a) = r.crew.gabriel.clone() else { break };
            self.emit(Event::Phase(Phase::Planning, 1));
            let plan = self.design(r, &a);
            self.check_stop()?;
            let lacks = match plan {
                Ok(plan) => {
                    self.emit(Event::Planned { by: a.id(), plan: plan.clone() });
                    r.plan.insert(plan).lacks.clone()
                }
                Err(error) => {
                    let without = if r.plan.is_none() { "without a plan" } else { "on the first plan" };
                    self.trouble(format!("the work was written {without} ({error})"));
                    self.emit(Event::PlanFailed { error });
                    break;
                }
            };
            let voices = lacks.into_iter().map(|lack| Voice { angel: a.angel, node: a.id(), lack }).collect();
            let news = self.provide(r, voices)?;
            if last || !(news || r.plan.as_ref().is_some_and(Plan::is_empty)) {
                break;
            }
        }
        // Nothing to carry out: the writer works from the request.
        r.plan = r.plan.take().filter(|p| !p.is_empty());
        Ok(())
    }

    fn design(&self, r: &Report, a: &Agent) -> Result<Plan, String> {
        self.host.send(a, "the solution", |desk| {
            if a.is_mock() {
                return Ok(mock::plan());
            }
            let system = prompts::plan_system(a, r.crew.parts);
            let request = PlanRequest {
                brief: &self.task(r),
                files: first_line(&self.files),
                findings: &hide(a, &scout::as_text(&r.findings)),
                sources: &hide(a, &scout::sources(&r.findings)),
                memory: &hide(a, &self.brief.memory),
                previous: r.plan.as_ref(),
            };
            let user = prompts::plan_request(&request, &Fence::new());
            let order = Order { system: &system, user: &user, schema: Some(&plan::schema()) };
            plan::parse(&desk.call(&order)?.text, r.crew.parts)
        })
    }

    /// Michael, once for every part of the plan from `from` on. Without the first part there
    /// is no work; if a later one fails, what is there goes on and the user is told.
    pub(crate) fn write(&self, r: &mut Report, from: usize) -> Result<(), String> {
        const AHEAD: [Angel; 4] = [Angel::Michael, Angel::Raphael, Angel::Remiel, Angel::Raguel];
        self.emit(Event::Phase(Phase::Writing, r.rounds + 1));
        let titles: Vec<String> = r.plan.iter().flat_map(|p| &p.parts).map(|p| p.title.clone()).collect();
        let parts = titles.len().max(1);
        r.unwritten = None;
        for part in from..parts {
            self.look_again(r, &AHEAD);
            let mut written = self.write_part(r, part, &titles);
            if let Err(e) = &written {
                // The plan of whoever wrote may be used up: then the pen passes, once.
                let failed = r.crew.michael.as_ref().map(Agent::id);
                if !refused(e) && !self.cancel.load(Ordering::Relaxed) {
                    self.look_again(r, &AHEAD);
                }
                if r.crew.michael.as_ref().map(Agent::id) != failed {
                    written = self.write_part(r, part, &titles);
                }
            }
            self.check_stop()?;
            if let Ok((a, said)) = &written
                && r.plan.is_none()
                && self.wt.changed().is_empty()
            {
                // Nobody had said yet what is missing.
                let voice = |lack| Voice { angel: a.angel, node: a.id(), lack };
                let voices: Vec<Voice> = needs::declared(said).into_iter().map(voice).collect();
                if !voices.is_empty() {
                    self.provide(r, voices)?;
                    self.emit(Event::Phase(Phase::Writing, r.rounds + 1));
                    written = self.write_part(r, part, &titles);
                    self.check_stop()?;
                }
            }
            match written {
                Ok((a, text)) => r.said.push(Said::new(&a, r.rounds + 1, text)),
                Err(e) if part == 0 => return Err(e),
                Err(e) => {
                    r.problems.push(format!("part {} of {parts} was not written ({e})", part + 1));
                    r.unwritten = Some(part);
                    break;
                }
            }
        }
        Ok(())
    }

    /// One part, by whoever has the pen now.
    fn write_part(&self, r: &Report, part: usize, titles: &[String]) -> Result<(Agent, String), String> {
        let a = r.crew.michael.clone().ok_or("nobody writes in this mission")?;
        let parts = titles.len().max(1);
        let task = match titles.get(part) {
            Some(title) if parts > 1 => format!("part {}/{parts}: {title}", part + 1),
            _ => "the work".to_string(),
        };
        let text = self.change(&a, &task, |user| {
            *user = prompts::write_request(
                &WriteRequest {
                    brief: &self.task(r),
                    findings: &hide(&a, &scout::as_text(&r.findings)),
                    sources: &hide(&a, &scout::sources(&r.findings)),
                    memory: &hide(&a, &self.brief.memory),
                    plan: r.plan.as_ref(),
                    part,
                    parts,
                    done: &all_said(&r.said),
                },
                &Fence::new(),
            );
            prompts::write_system(&a, r.crew.remiel.is_some(), r.plan.is_none())
        })?;
        Ok((a, text))
    }

    /// Raphael, on what the tests and the reviews found, and on what SEELE objects to
    /// (`veto`), when the user wants it fixed.
    pub(crate) fn fix(&self, r: &mut Report, round: u8, veto: &str) -> Result<(), String> {
        self.look_again(r, &[Angel::Raphael, Angel::Remiel, Angel::Raguel]);
        self.emit(Event::Phase(Phase::Fixing, round));
        let a = r.crew.raphael.clone().ok_or("nobody fixes in this mission")?;
        let text = self.change(&a, "what tests and reviews found", |user| {
            let request = FixRequest {
                brief: &self.task(r),
                reviews: r.reviews.iter().map(|(_, r)| r).collect(),
                trial: r.trial.as_ref(),
                veto,
                sources: &scout::sources(&r.findings),
            };
            *user = hide(&a, &prompts::fix_request(&request, &Fence::new()));
            prompts::fix_system(&a)
        })?;
        r.said.push(Said::new(&a, round, text));
        Ok(())
    }

    /// Remiel, then magi's own run of the tests. After a fix the same tests run again
    /// without asking anybody, unless Remiel had something to say about the code. A tester
    /// that fails is told, but it is not a fault of the work. A small request has no
    /// Remiel, nor one that changes only documents (the demo's note has, to show it), and
    /// magi runs the project's whole suite all the same.
    pub(crate) fn test(&self, r: &mut Report, round: u8) -> Result<(), String> {
        self.look_again(r, &[Angel::Raphael, Angel::Remiel, Angel::Raguel]);
        let idle = r.course == Course::Create && diff::only_documents(&r.snapshot.files);
        if idle && r.crew.remiel.take_if(|a| !a.is_mock()).is_some() {
            self.emit(Event::Recast { crew: Box::new(r.crew.clone()), moves: Vec::new() });
        }
        let usual = bench::usual(self.wt.path());
        let nobody = r.crew.remiel.is_none();
        if nobody && (usual.is_none() || !self.team.cfg.angels.tests) {
            return Ok(());
        }
        self.emit(Event::Phase(Phase::Testing, round));
        let previous = r.trial.take();
        let again = previous.clone().filter(|t| t.serious().next().is_none());
        if let Some(mut again) = again.or(nobody.then(Trial::default)) {
            self.run_tests(r.course, &mut again)?;
            self.emit(Event::Tested { by: None, round, trial: again.clone() });
            r.trial = Some(again);
            return Ok(());
        }
        let Some(a) = r.crew.remiel.clone() else { return Ok(()) };
        let changed = diff::stat_text(&r.snapshot.files);
        let files = if r.course == Course::Test { &self.files } else { &changed };
        let said = if r.course == Course::Test { scout::as_text(&r.findings) } else { all_said(&r.said) };
        let brief = self.task(r);
        let ask = |task: &str, previous: Option<&Trial>| {
            self.watching(|| {
                self.host.send(&a, task, |desk| {
                    if a.is_mock() {
                        return Ok(mock::trial(r.course));
                    }
                    let system = prompts::test_system(&a, r.course, &self.bench.lent(), usual);
                    let request = TestRequest { brief: &brief, files, said: &hide(&a, &said), previous };
                    let user = prompts::test_request(&request, &Fence::new());
                    let order = Order { system: &system, user: &user, schema: Some(&trial::schema()) };
                    let mut t = trial::parse(&desk.call(&order)?.text)?;
                    if t.command.is_empty() && r.course == Course::Test {
                        t.command = usual.unwrap_or_default().to_string();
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

    /// magi runs the tests by itself: the ones the tester gave, then the project's whole
    /// suite, unless those were all of it. No model is asked.
    fn run_tests(&self, course: Course, t: &mut Trial) -> Result<(), String> {
        (t.outcome, t.took) =
            if t.command.is_empty() { (Outcome::Nothing, Duration::ZERO) } else { self.run_one(course, &t.command)? };
        let whole = bench::usual(self.wt.path()).filter(|usual| !bench::runs_all(&t.command, usual));
        let Some(command) = whole else {
            t.suite = None;
            return Ok(());
        };
        // One that could not run a round ago (no time, something missing) cannot now either.
        if !t.suite.as_ref().is_some_and(|s| s.command == command && matches!(s.outcome, Outcome::Impossible(_))) {
            let (outcome, took) = self.run_one(course, command)?;
            t.suite = Some(Suite { command: command.into(), outcome, took });
        }
        Ok(())
    }

    /// Runs one command, and undoes whatever it leaves in the copy. If it fails it runs once
    /// more on the project as it was: a failure that was already there is not this work's.
    fn run_one(&self, course: Course, command: &str) -> Result<(Outcome, Duration), String> {
        self.emit(Event::Running(command.to_string()));
        let work = self.wt.mark()?;
        let start = Instant::now();
        let mut outcome = self.bench.run(command, self.cancel);
        let took = start.elapsed();
        self.wt.rewind(&work)?;
        self.check_stop()?;
        if course == Course::Create && matches!(outcome, Outcome::Failed { .. }) && took < SHORT_RUN {
            self.wt.rewind(&self.wt.start())?;
            let old = self.bench.run(command, self.cancel);
            self.wt.rewind(&work)?;
            self.check_stop()?;
            let same = bench::same_failure(&outcome, &old);
            if let Outcome::Failed { before, .. } = &mut outcome {
                *before = same;
            }
        }
        Ok((outcome, took))
    }

    /// The Raguels, side by side. The rulings of the ones who answered replace the
    /// previous ones: whoever does not answer never approves, and never hides the others.
    /// Whoever has seen the work before (`seen`) reads only what changed since.
    pub(crate) fn judge(&self, r: &mut Report, round: u8, seen: Option<&Mark>) -> Result<(), String> {
        self.look_again(r, &[Angel::Raphael, Angel::Raguel]);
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
        let fixes: Vec<Said> =
            r.said.iter().filter(|s| s.angel == Angel::Raphael && s.round == round).cloned().collect();
        let (brief, said) = (self.task(r), all_said(&fixes));
        let reviews = self.host.together(&r.crew.raguel, |_, a| {
            let previous = r.reviews.iter().find(|(id, _)| *id == a.id()).map(|(_, r)| r).filter(|_| news.is_some());
            let (text, truncated) = news.as_ref().filter(|_| previous.is_some()).unwrap_or(&whole);
            let task = if r.course == Course::Test { "the report" } else { "the changes" };
            let review: Result<Review, String> = self.host.send(a, task, |desk| {
                if a.is_mock() {
                    return Ok(mock::review(if r.course == Course::Test { 2 } else { round }));
                }
                let request = ReviewRequest {
                    brief: &brief,
                    approach: r.plan.as_ref().map_or("", |p| &p.approach),
                    sources: &hide(a, &scout::sources(&r.findings)),
                    trial: &hide(a, &trial),
                    files: &diff::stat_text(&r.snapshot.files),
                    diff: &hide(a, text),
                    truncated: *truncated,
                    previous,
                    said: &hide(a, &said),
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
                let mut user = String::new();
                let system = order(&mut user);
                if a.is_mock() {
                    let (copy, fixes) = (self.wt.path(), a.angel == Angel::Raphael);
                    return if fixes { mock::fix(copy) } else { mock::write(copy, &self.brief.said, &user) };
                }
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
    pub(crate) fn close(&self, r: &mut Report) {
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
        verdict.extend(r.audit.as_ref().map(crate::Audit::headline));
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
            Some(a) => review::wire_all(a.open()),
            None => review::wire_all(r.reviews.iter().flat_map(|(_, r)| &r.issues)),
        };
        let work = Work {
            course: r.course,
            brief: &needs::task(&self.brief.short, &r.settled),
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
