//! The course of a mission: who works, when, and on what. Readers (Uriel, Raguel) work
//! side by side; whoever writes is alone ([`magi_angels::Host`] enforces it). What can be
//! done without a model, magi does by itself: running the tests, comparing two versions,
//! telling whether something went wrong. Between one phase and the next, `steer` is at the
//! helm; an audit has its own course, in `inspect`.

use crate::Severity;
use crate::base;
use crate::bench::{self, Bench};
use crate::memory::{self, FOLDER};
use crate::needs::{self, Voice};
use crate::note::{self, Copy, Note};
use crate::prompts::{self, FixRequest, PlanRequest, ReviewRequest, TestRequest, WriteRequest};
use crate::review::{self, Review};
use crate::scout::{self, ABROAD, FOCUS, Finding};
use crate::trial::{self, Outcome, Suite, Trial};
use crate::{
    Ask, Brief, CANCELLED, Emit, Event, Left, Phase, Plan, Report, Said, Team, Verdict, diff, mock, plan,
    project_files, tree,
};
use magi_angels::{Agent, AgentEvent, Angel, Casting, Course, Host, Order, Outlook, Request, StandIn, Web, cast};
use magi_backends::{Backend, Place, Reply, refused};
use magi_council::seele::{self, Ruling, Subject, Work};
use magi_council::{Node, NodeId};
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
    /// SEELE's local model, to correct what it vetoes.
    helper: Option<StandIn>,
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
        flow.remember(&mut report)?;
        flow.close(&mut report)?;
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
    let local = (s.is_local() && !s.backend.is_mock()).then(|| StandIn {
        backend: s.backend.clone(),
        effort: s.effort.clone(),
        budget: team.cfg.seele.stand_in_chars,
        // A handoff can run commands without another confirmation.
        caged: true,
    });
    let stand_in = local.clone().filter(|_| team.cfg.seele.stand_in);
    let helper = local.filter(|_| s.help);
    // The local replacement continues from the files already changed by the CLI.
    let begun = || match wt.snapshot() {
        Ok(snap) => state(wt, &snap, &[], |_| Vec::new()).as_text(&Fence::new()),
        Err(_) => String::new(),
    };
    let host = Host::new(wt.path(), team.cfg.angels.bounded().at_once, cancel, &agents)
        .with_stand_in(stand_in, &begun)
        .with_local(team.cfg.seele.stand_in_chars, team.cfg.security.cage);
    let outlook = Mutex::new(Outlook::new(casting, &team.nodes, &team.cfg, &team.choir));
    let (bench, files, web) =
        (Bench::new(wt.repo(), wt.path(), team.cfg.security.cage), tree(&wt.tracked()), casting.reading.web);
    let (doubt, troubles) = (&doubt, &troubles);
    job(&Flow { brief, wt, team, cancel, emit, ask, host, bench, files, web, outlook, doubt, helper, troubles })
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
        let mut task = needs::task(&self.brief.task, &r.settled);
        if r.course != Course::Audit {
            task.push_str(&self.brief.known.as_text());
        }
        task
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
            } else {
                // Unlike `seen`, this includes tests Remiel wrote while the reviewers read their copy.
                let before = self.wt.mark()?;
                if let Err(e) = self.fix(r, round, "") {
                    self.check_stop()?;
                    self.wt.rewind(&before)?;
                    r.problems.push(format!("the fix failed ({e}) and was left out: the previous round stands"));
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
            if good(r) && !self.wt.since(&shown)?.is_empty() && !self.last_look(r, round, &shown, "", None)? {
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
        self.prepare_tests(r);
        let again = r.trial.as_ref().is_some_and(|t| t.serious().next().is_none());
        if again || r.crew.remiel.is_none() || r.crew.raguel.is_empty() || self.host.one_at_a_time() {
            r.trial = self.trial(r, round)?;
            r.snapshot = self.wt.snapshot()?;
            self.judge(r, round, seen)?;
            return self.wt.mark();
        }
        // Whatever git is asked for comes first: from here on the copy is in Remiel's hands.
        let look = Look { round, news: self.news(seen)?, testing: true, ..Look::default() };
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
        let fixed = self.fix(r, r.rounds + 1, "");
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
        if !self.last_look(r, round, seen.unwrap_or(&reviewed), &open, None)? {
            r.problems.push(UNSEEN_FIX.into());
        } else if let Some(t) = &mut r.trial {
            t.found.retain(|i| i.severity == Severity::Low);
        }
        Ok(())
    }

    /// What changed after `before`, as one reviewer sees it: one who was not satisfied, if
    /// there is one. `open`: what Remiel had found, to check too. `writer`: SEELE's model, when
    /// it wrote what changed and so cannot be the one who looks. Did anybody answer?
    fn last_look(
        &self,
        r: &mut Report,
        round: u8,
        before: &Mark,
        open: &str,
        writer: Option<&StandIn>,
    ) -> Result<bool, String> {
        let content = |a: &&Agent| r.reviews.iter().any(|(id, x)| *id == a.id() && x.verdict == Verdict::Approve);
        let others = r.crew.raguel.iter().filter(|a| writer.is_none_or(|w| other_model(&a.node.backend, &w.backend)));
        let Some(one) = others.min_by_key(content) else { return Ok(false) };
        let look = Look { round, news: self.news(Some(before))?, testing: false, open, own: writer.is_some() };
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
            let system = prompts::plan_system(a, r.crew.parts, r.crew.remiel.is_some());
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
        let before = if part == 0 {
            String::new()
        } else {
            hide(&a, &self.note(&self.wt.snapshot()?, &r.said, &[], None).as_text(&Fence::new()))
        };
        let text = self.change(&a, &task, None, |user| {
            *user = prompts::write_request(
                &WriteRequest {
                    brief: &self.task(r),
                    findings: &hide(&a, &scout::as_text(&r.findings)),
                    sources: &hide(&a, &scout::sources(&r.findings)),
                    memory: &hide(&a, &self.brief.memory),
                    plan: r.plan.as_ref(),
                    part,
                    parts,
                    before: &before,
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
        self.fix_by(r, round, veto, &a, None)
    }

    /// `helper`: SEELE's local model, when it is the one that does the work.
    fn fix_by(&self, r: &mut Report, round: u8, veto: &str, a: &Agent, helper: Option<&StandIn>) -> Result<(), String> {
        let task = if helper.is_some() { "what SEELE vetoed" } else { "what tests and reviews found" };
        let note = self.note(&r.snapshot, &r.said, &r.reviews, r.trial.as_ref());
        let text = self.change(a, task, helper, |user| {
            let request = FixRequest {
                brief: &self.task(r),
                reviews: r.reviews.iter().map(|(_, r)| r).collect(),
                trial: r.trial.as_ref(),
                veto,
                sources: &scout::sources(&r.findings),
            };
            *user = hide(a, &prompts::fix_request(&request, &Fence::new()));
            user.push_str(&hide(a, &note.as_text(&Fence::new())));
            prompts::fix_system(a)
        })?;
        r.said.push(Said::new(a, round, text));
        Ok(())
    }

    /// The note for whoever goes on: what changed, what was said, what to open first.
    fn note(&self, snap: &Snapshot, said: &[Said], reviews: &[(NodeId, Review)], trial: Option<&Trial>) -> Note {
        state(self.wt, snap, said, |copy| {
            let issues = reviews.iter().flat_map(|(_, r)| &r.issues).chain(trial.iter().flat_map(|t| t.serious()));
            note::named(issues, trial, said, copy)
        })
    }

    fn prepare_tests(&self, r: &mut Report) {
        self.look_again(r, &[Angel::Raphael, Angel::Remiel, Angel::Raguel]);
        let idle = r.course == Course::Create && diff::only_documents(&r.snapshot.files);
        if idle && r.crew.remiel.take_if(|a| !a.is_mock()).is_some() {
            self.emit(Event::Recast { crew: Box::new(r.crew.clone()), moves: Vec::new() });
        }
    }

    /// Remiel, then magi's own run of the tests. After a fix the same tests run again
    /// without asking anybody, unless Remiel had something to say about the code. A tester
    /// that fails is told, but it is not a fault of the work. A small request has no
    /// Remiel, nor one that changes only documents (the demo's note has, to show it), and
    /// magi runs the project's whole suite all the same.
    pub(crate) fn test(&self, r: &mut Report, round: u8) -> Result<(), String> {
        self.prepare_tests(r);
        r.trial = self.trial(r, round)?;
        r.snapshot = self.wt.snapshot()?;
        Ok(())
    }
    fn trial(&self, r: &Report, round: u8) -> Result<Option<Trial>, String> {
        let usual = bench::usual(self.wt.path());
        let nobody = r.crew.remiel.is_none();
        if nobody && (usual.is_none() || !self.team.cfg.angels.tests) {
            return Ok(None);
        }
        self.emit(Event::Phase(Phase::Testing, round));
        let previous = r.trial.clone();
        let again = previous.clone().filter(|t| t.serious().next().is_none());
        if let Some(mut again) = again.or(nobody.then(Trial::default)) {
            self.run_tests(r.course, &mut again)?;
            self.emit(Event::Tested { by: None, round, trial: again.clone() });
            return Ok(Some(again));
        }
        let Some(a) = r.crew.remiel.clone() else { return Ok(None) };
        let changed = diff::stat_text(&r.snapshot.files);
        let files = if r.course == Course::Test { &self.files } else { &changed };
        let said = if r.course == Course::Test { scout::as_text(&r.findings) } else { all_said(&r.said) };
        let brief = self.task(r);
        let ask = |task: &str, previous: Option<&Trial>| {
            self.watching(|| {
                self.host.send(&a, task, |desk| {
                    if a.is_mock() {
                        return mock::trial(self.wt.path(), r.course, &brief);
                    }
                    let system = prompts::test_system(&a, r.course, &self.bench.lent(), usual);
                    let request = TestRequest {
                        limits: &hide(&a, &limits(r)),
                        brief: &brief,
                        files,
                        said: &hide(&a, &said),
                        previous,
                    };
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
                Ok(Some(t))
            }
            Err(error) => {
                self.trouble(format!("no report on the tests ({error})"));
                self.emit(Event::TestFailed { round, error });
                Ok(None)
            }
        }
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
        r.reviews = self.rulings(r, &r.crew.raguel, &Look { round, news: self.news(seen)?, ..Look::default() })?;
        Ok(())
    }

    /// What changed since `seen`, cut to size.
    fn news(&self, seen: Option<&Mark>) -> Result<Option<(String, bool)>, String> {
        seen.map(|mark| Ok(diff::excerpt(&self.wt.since(mark)?, REVIEW_DIFF))).transpose()
    }

    fn rulings(&self, r: &Report, by: &[Agent], look: &Look) -> Result<Vec<(NodeId, Review)>, String> {
        let Look { round, news, testing, open, own } = look;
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
        let fixes: Vec<Said> =
            r.said.iter().filter(|s| s.angel == Angel::Raphael && s.round == round).cloned().collect();
        let (brief, said) = (self.task(r), all_said(&fixes));
        let reviews = self.host.beside(usize::from(testing), by, |_, a| {
            let previous = r.reviews.iter().find(|(id, _)| *id == a.id()).map(|(_, r)| r).filter(|_| news.is_some());
            let (text, truncated) = news.as_ref().filter(|_| previous.is_some()).unwrap_or(&whole);
            let task = if r.course == Course::Test { "the report" } else { "the changes" };
            let review: Result<Review, String> = self.host.send(a, task, |desk| {
                if a.is_mock() {
                    return Ok(mock::review(if r.course == Course::Test { 2 } else { round }, &brief));
                }
                let request = ReviewRequest {
                    brief: &brief,
                    approach: r.plan.as_ref().map_or("", |p| &p.approach),
                    sources: &hide(a, &scout::sources(&r.findings)),
                    trial: &hide(a, &trial),
                    open: &hide(a, open),
                    files: &diff::stat_text(&r.snapshot.files),
                    diff: &hide(a, text),
                    truncated: *truncated,
                    previous,
                    said: &hide(a, &said),
                };
                let system = prompts::review_system(a, &doer, r.course);
                let user = prompts::review_request(&request, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&review::schema()) };
                let reply = if *own { desk.call_own(&order) } else { desk.call(&order) };
                review::parse(&reply?.text)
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
    /// writes the user prompt and returns the system one; `helper` does the work in its place.
    fn change(
        &self,
        a: &Agent,
        task: &str,
        helper: Option<&StandIn>,
        order: impl FnOnce(&mut String) -> String,
    ) -> Result<String, String> {
        let reply: Reply = self.watching(|| {
            self.host.send(a, task, |desk| {
                let mut user = String::new();
                let system = prompts::remembering(order(&mut user), self.team.cfg.memory.enabled && helper.is_none());
                if a.is_mock() {
                    let (copy, fixes) = (self.wt.path(), a.angel == Angel::Raphael);
                    return if fixes { mock::fix(copy) } else { mock::write(copy, &self.brief.said, &user) };
                }
                let order = Order { system: &system, user: &user, schema: None };
                match helper {
                    Some(local) => desk.call_local(local, &order),
                    None => desk.call(&order),
                }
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
    /// if there is a reason. What it vetoes it also tries to correct, once, or says how to.
    pub(crate) fn close(&self, r: &mut Report) -> Result<(), String> {
        let mut happened = self.take_troubles();
        if !self.ruled(r, &happened).helps {
            return Ok(());
        }
        let Some(ruling) = &r.ruling else { return Ok(()) };
        let why = ruling.reason().to_string();
        // Only work whose flaw is in the files: a missing part or a report is not for a fix. And
        // only if somebody else can read the correction.
        let helper =
            self.helper.as_ref().filter(|h| r.crew.raguel.iter().any(|a| other_model(&a.node.backend, &h.backend)));
        let Some(helper) = helper.filter(|_| ruling.is_veto() && r.left() == Some(Left::Fix)) else {
            self.advise(r, &why);
            return Ok(());
        };
        let (before, vetoed) = (r.clone(), self.wt.mark()?);
        let helped = self.correct(r, &why, &vetoed, helper).and_then(|()| {
            happened.extend(self.take_troubles());
            // The user reads that whoever judges has also written.
            happened.push("SEELE vetoed the work, and its own model corrected it".into());
            let ruled = self.ruled(r, &happened);
            // Silence does not lift a veto, not even where the settings let it pass.
            if !r.alarms.is_empty() && !ruled.answered {
                return Err("SEELE did not rule on it".into());
            }
            match r.ruling.as_ref().filter(|x| x.is_veto()) {
                Some(again) => Err(format!("SEELE still objects: {}", again.reason())),
                None => Ok(()),
            }
        });
        if let Err(e) = helped {
            self.wt.rewind(&vetoed)?;
            self.check_stop()?;
            *r = before;
            let why = text::one_line(&e, 300);
            r.troubles.push(format!("SEELE tried to correct what it vetoed, and that was left out: {why}"));
            self.emit(Event::HelpLeftOut { why, report: Box::new(r.clone()) });
        }
        Ok(())
    }

    /// SEELE says how to address the alarm without changing the ruling.
    fn advise(&self, r: &mut Report, why: &str) {
        let seele = &self.team.seele;
        let advice = self.case(r, |case| seele::help(seele, case, why));
        let advice = advice.map(|(help, _)| help.said).map_err(|e| format!("{e:#}"));
        if let (Ok(said), Some(ruling)) = (&advice, &mut r.ruling) {
            ruling.advise(said);
        }
        self.emit(Event::Advised { advice, place: seele.backend.place() });
    }

    fn take_troubles(&self) -> Vec<String> {
        std::mem::take(&mut *self.troubles.lock().unwrap_or_else(PoisonError::into_inner))
    }

    /// SEELE's local model corrects what it vetoed (`why`), in the fixer's seat. It does not
    /// judge itself alone: the tests run again and a reviewer reads what changed since `vetoed`.
    fn correct(&self, r: &mut Report, why: &str, vetoed: &Mark, helper: &StandIn) -> Result<(), String> {
        self.check_stop()?;
        let seat = r.crew.raphael.as_ref().or(r.crew.michael.as_ref()).ok_or("nobody fixes in this mission")?;
        let (backend, effort) = (helper.backend.clone(), helper.effort.clone());
        let node = Node { backend, effort, ..seat.node.clone() };
        let a = Agent { angel: Angel::Raphael, node, ..seat.clone() };
        let round = r.rounds + 1;
        self.emit(Event::Helping(round));
        self.fix_by(r, round, why, &a, Some(helper))?;
        self.check_stop()?;
        if self.wt.since(vetoed)?.is_empty() {
            return Err("it changed nothing".into());
        }
        (r.ruling, r.rounds) = (None, round);
        r.snapshot = self.wt.snapshot()?;
        let mut open = String::new();
        if let Some(before) = r.trial.clone() {
            let mut trial = before.clone();
            self.emit(Event::Phase(Phase::Testing, round));
            self.run_tests(r.course, &mut trial)?;
            self.emit(Event::Tested { by: None, round, trial: trial.clone() });
            if trial.worse_than(&before) {
                return Err(format!("the tests got worse: {}", trial.headline()));
            }
            open = review::wire_all(trial.serious());
            r.trial = Some(trial);
        }
        if !self.last_look(r, round, vetoed, &open, Some(helper))? {
            return Err("no reviewer looked at it".into());
        }
        // Whoever looked last is the first.
        if r.reviews.first().is_none_or(|(_, x)| x.verdict != Verdict::Approve) {
            return Err("the reviewer did not approve it".into());
        }
        if let Some(t) = &mut r.trial {
            t.found.retain(|i| i.severity == Severity::Low);
        }
        Ok(())
    }

    /// Puts together what went wrong (`happened`, and what the report tells), and has SEELE
    /// rule if an alarm fires.
    fn ruled(&self, r: &mut Report, happened: &[String]) -> Heard {
        r.troubles = happened.to_vec();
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
            return Heard::default();
        }
        self.emit(Event::Alarms(r.alarms.clone()));
        self.emit(Event::Phase(Phase::Supervising, r.rounds.max(1)));
        let (ruling, heard) = self.supervise(r);
        self.emit(Event::Ruled { ruling: ruling.clone(), place: seele.backend.place() });
        r.ruling = Some(ruling);
        heard
    }

    fn supervise(&self, r: &Report) -> (Ruling, Heard) {
        let seele = &self.team.seele;
        let (ruled, helps) = self.case(r, |case| {
            let ruled = seele::review(seele, case);
            let helps = seele::helps(seele, case, &ruled);
            (ruled, helps)
        });
        let heard = Heard { answered: ruled.is_ok(), helps };
        (seele::settle(seele, ruled.map(|(r, _)| r).map_err(|e| format!("{e:#}"))), heard)
    }

    /// Has `ask` put the mission before SEELE.
    fn case<T>(&self, r: &Report, ask: impl FnOnce(&seele::Review) -> T) -> T {
        let mut verdict: Vec<String> =
            r.reviews.iter().map(|(by, r)| format!("{}: {} — {}", by.name(), r.verdict.label(), r.summary)).collect();
        verdict.extend(r.trial.as_ref().map(Trial::headline));
        verdict.extend(r.audit.as_ref().map(crate::Audit::headline));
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
            Some(a) => review::wire_all(a.open()),
            None => review::wire_all(r.reviews.iter().flat_map(|(_, r)| &r.issues)),
        };
        let work = Work {
            course: r.course,
            brief: &needs::task(&self.brief.short, &r.settled),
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
        ask(&seele::Review { subject: Subject::Mission(&work), alarms: &r.alarms, cwd: &cwd, git_status: &git })
    }
}

/// What came of asking SEELE, besides its ruling.
#[derive(Default)]
struct Heard {
    answered: bool,
    /// The alarm calls for help.
    helps: bool,
}

/// SEELE only writes through a local backend. Two names for the same command
/// do not make two reviewers, even if they feed it the prompt differently.
fn other_model(reviewer: &Backend, writer: &Backend) -> bool {
    match (reviewer, writer) {
        (Backend::Cmd { name: a, spec: x }, Backend::Cmd { name: b, spec: y }) => a != b && x.argv != y.argv,
        (Backend::Ollama { model: a }, Backend::Ollama { model: b }) => {
            a.trim_end_matches(":latest") != b.trim_end_matches(":latest")
        }
        (Backend::Cmd { .. }, Backend::Ollama { .. }) | (Backend::Ollama { .. }, Backend::Cmd { .. }) => false,
        (_, Backend::Cmd { .. } | Backend::Ollama { .. }) => true,
        _ => false,
    }
}

#[test]
fn command_aliases_cannot_review_each_other() {
    let backend = |name: &str| Backend::Cmd {
        name: name.into(),
        spec: magi_backends::CommandSpec { argv: vec!["local-model".into()], stdin: true, local: true },
    };
    assert!(!other_model(&backend("reviewer"), &backend("seele")));
    let ollama = |model: &str| Backend::Ollama { model: model.into() };
    assert!(!other_model(&ollama("x:latest"), &ollama("x")));
    assert!(other_model(&ollama("y"), &ollama("x")));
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
    /// SEELE's model does not stand in for them: it wrote what they read.
    own: bool,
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
