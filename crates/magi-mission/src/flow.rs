//! The course of a mission: who works, when, and on what. Readers (Uriel, Raguel) work
//! side by side; whoever writes is alone ([`magi_angels::Host`] enforces it).

use crate::review::{self, Review};
use crate::scout::{self, FOCUS, Finding};
use crate::trial::{self, Trial};
use crate::{Brief, CANCELLED, Event, Phase, Plan, Said, Team, Verdict, diff, mock, plan, project_files, prompts};
use magi_angels::{Agent, AgentEvent, Crew, Host, Order, StandIn, cast};
use magi_backends::{Place, Reply};
use magi_council::NodeId;
use magi_council::seele::{self, Alarm, Ruling, Subject, Work};
use magi_git::{Snapshot, Worktree};
use magi_router as router;
use magi_text as text;
use magi_text::fence::Fence;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// How much of the diff a reviewer sees (the rest it reads from the files, if it can).
const REVIEW_DIFF: usize = 60_000;
/// How much of the diff SEELE sees.
const SEELE_DIFF: usize = 20_000;

/// What a mission leaves, besides the copy.
pub(crate) struct Done {
    pub crew: Crew,
    pub findings: Vec<Finding>,
    pub plan: Option<Plan>,
    pub snapshot: Snapshot,
    pub said: Vec<Said>,
    pub reviews: Vec<(NodeId, Review)>,
    pub trial: Option<Trial>,
    pub problems: Vec<String>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    pub rounds: u8,
}

/// A mission under way: what every phase needs.
pub(crate) struct Flow<'a> {
    brief: &'a Brief,
    wt: &'a Worktree,
    team: &'a Team,
    cancel: &'a AtomicBool,
    emit: &'a (dyn Fn(Event) + Sync),
    host: Host<'a>,
}

/// Text on its way to an agent: real secrets are redacted for the cloud, the code stays readable.
fn hide(a: &Agent, s: &str) -> String {
    if a.node.backend.place() == Place::Cloud { router::redact_code(s).0 } else { s.to_string() }
}

/// Everything said so far by the agents that changed the files.
fn all_said(said: &[Said]) -> String {
    said.iter().map(|s| format!("{}:\n{}", s.who(), s.text)).collect::<Vec<_>>().join("\n\n")
}

pub(crate) fn run(
    brief: &Brief,
    wt: &Worktree,
    team: &Team,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<Done, String> {
    let agents = |e: AgentEvent| emit(Event::Agent(e));
    let at_once = team.cfg.angels.bounded().at_once;
    let s = &team.seele;
    let stand_in =
        (team.cfg.seele.stand_in && s.enabled && s.backend.place() == Place::Local && !s.backend.is_mock()).then(
            || StandIn { backend: s.backend.clone(), effort: s.effort.clone(), budget: team.cfg.seele.stand_in_chars },
        );
    let host = Host::new(wt.path(), at_once, cancel, &agents).with_stand_in(stand_in);
    Flow { brief, wt, team, cancel, emit, host }.run()
}

impl Flow<'_> {
    fn emit(&self, e: Event) {
        (self.emit)(e)
    }

    fn check_stop(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Relaxed) { Err(CANCELLED.into()) } else { Ok(()) }
    }

    fn run(&self) -> Result<Done, String> {
        self.check_stop()?;
        let files = project_files(&self.wt.tracked());
        self.emit(Event::Phase(Phase::Casting, 1));
        let t = self.team;
        let casting = cast(&self.brief.short, &files, &t.nodes, &t.cfg, &t.choir, self.cancel)?;
        self.check_stop()?;
        self.emit(Event::Cast(Box::new(casting.clone())));
        let crew = casting.crew;
        let findings = self.explore(&crew, &files)?;
        let plan = self.plan(&crew, &files, &findings)?;

        let mut d = Done {
            snapshot: self.wt.snapshot()?,
            crew,
            findings,
            plan,
            said: Vec::new(),
            reviews: Vec::new(),
            trial: None,
            problems: Vec::new(),
            alarms: Vec::new(),
            ruling: None,
            rounds: 0,
        };
        for round in 1..=d.crew.rounds {
            self.check_stop()?;
            if round == 1 {
                self.write(&mut d)?;
            } else {
                self.emit(Event::Phase(Phase::Fixing, round));
                if let Err(e) = self.fix(&mut d, round) {
                    self.check_stop()?;
                    d.problems.push(format!("the fix failed ({e}): the rulings are from the previous round"));
                    break;
                }
            }
            self.check_stop()?;
            d.rounds = round;
            d.snapshot = self.wt.snapshot()?;
            if d.snapshot.is_empty() {
                let said = d.said.last().map(|s| text::one_line(&s.text, 400)).unwrap_or_default();
                return Err(format!("{} did not change any file. {said}", d.crew.michael.name()));
            }
            self.test(&mut d, round)?;
            self.judge(&mut d, round)?;
            let approved = review::strictest(d.reviews.iter().map(|(_, r)| r)) == Some(Verdict::Approve);
            let failed = d.trial.as_ref().is_some_and(Trial::failed);
            if d.reviews.is_empty() || (approved && !failed) {
                break;
            }
        }
        if d.reviews.is_empty() {
            d.problems.push("nobody reviewed the work".into());
        }
        d.alarms = seele::work_alarms(&t.seele, &diff::work_files(&d.snapshot), &all_said(&d.said));
        if !d.alarms.is_empty() {
            self.emit(Event::Alarms(d.alarms.clone()));
            self.emit(Event::Phase(Phase::Supervising, d.rounds));
            let ruling = self.supervise(&d);
            self.emit(Event::Ruled { ruling: ruling.clone(), place: t.seele.backend.place() });
            d.ruling = Some(ruling);
        }
        self.check_stop()?;
        Ok(d)
    }

    /// The Uriels, side by side, each looking at something else. A scout that comes back
    /// empty-handed does not stop the mission.
    fn explore(&self, crew: &Crew, files: &str) -> Result<Vec<Finding>, String> {
        if crew.uriel.is_empty() {
            return Ok(Vec::new());
        }
        self.emit(Event::Phase(Phase::Exploring, 1));
        let found = self.host.together(&crew.uriel, |i, a| {
            let (focus, what) = FOCUS[i % FOCUS.len()];
            let found = self.host.send(a, focus, || {
                if a.is_mock() {
                    return Ok(mock::explore(a.id(), focus));
                }
                let system = prompts::explore_system(a, what);
                let user = prompts::explore_request(&self.brief.task, files);
                let reply =
                    self.host.call(a, &Order { system: &system, user: &user, schema: Some(&scout::schema()) })?;
                scout::parse(&reply.text, a.id(), focus)
            });
            if let Ok(f) = &found {
                self.emit(Event::Explored(f.clone()));
            }
            found
        });
        self.check_stop()?;
        Ok(found.into_iter().flatten().collect())
    }

    /// The design, if the crew has a Gabriel. A failed plan does not stop the mission.
    fn plan(&self, crew: &Crew, files: &str, findings: &[Finding]) -> Result<Option<Plan>, String> {
        let Some(a) = &crew.gabriel else { return Ok(None) };
        self.emit(Event::Phase(Phase::Planning, 1));
        let plan = self.host.send(a, "the solution", || {
            if a.is_mock() {
                return Ok(mock::plan());
            }
            let system = prompts::plan_system(a, crew.parts);
            let user =
                prompts::plan_request(&self.brief.task, files, &hide(a, &prompts::findings(findings)), &Fence::new());
            let reply = self.host.call(a, &Order { system: &system, user: &user, schema: Some(&plan::schema()) })?;
            plan::parse(&reply.text, crew.parts)
        });
        self.check_stop()?;
        match plan {
            Ok(plan) => {
                self.emit(Event::Planned { by: a.id(), plan: plan.clone() });
                Ok(Some(plan))
            }
            Err(error) => {
                self.emit(Event::PlanFailed { error });
                Ok(None)
            }
        }
    }

    /// Michael, once for every part of the plan. Without the first part there is no work;
    /// if a later one fails, what is there goes on and the user is told.
    fn write(&self, d: &mut Done) -> Result<(), String> {
        self.emit(Event::Phase(Phase::Writing, 1));
        let a = &d.crew.michael;
        let parts = d.plan.as_ref().map(|p| p.parts.as_slice()).unwrap_or_default();
        let total = parts.len().max(1);
        for i in 0..total {
            let part = parts.get(i);
            let task = match part {
                Some(p) if total > 1 => format!("part {}/{total}: {}", i + 1, p.title),
                _ => "the code".to_string(),
            };
            let written = self.change(a, &task, || {
                if a.is_mock() {
                    return mock::write(self.wt.path(), &self.brief.said);
                }
                let system = prompts::write_system(a, d.crew.remiel.is_some());
                let request = prompts::WriteRequest {
                    brief: &self.brief.task,
                    findings: &hide(a, &prompts::findings(&d.findings)),
                    plan: d.plan.as_ref(),
                    part: part.map(|p| (p, i, total)),
                    done: &all_said(&d.said),
                };
                let user = prompts::write_request(&request, &Fence::new());
                self.host.call(a, &Order { system: &system, user: &user, schema: None })
            });
            self.check_stop()?;
            match written {
                Ok(text) => d.said.push(Said::new(a, 1, text)),
                Err(e) if i == 0 => return Err(e),
                Err(e) => {
                    d.problems.push(format!("part {} of {total} was not written ({e})", i + 1));
                    break;
                }
            }
        }
        Ok(())
    }

    /// Raphael, on what the tests and the reviews found.
    fn fix(&self, d: &mut Done, round: u8) -> Result<(), String> {
        let a = &d.crew.raphael;
        let text = self.change(a, "what tests and reviews found", || {
            if a.is_mock() {
                return mock::fix(self.wt.path());
            }
            let said = hide(a, &all_said(&d.said));
            let user = prompts::fix_request(&self.brief.task, &d.reviews, d.trial.as_ref(), &said, &Fence::new());
            self.host.call(a, &Order { system: &prompts::fix_system(a), user: &user, schema: None })
        })?;
        d.said.push(Said::new(a, round, text));
        Ok(())
    }

    /// Remiel. A failure of the tester is told, but it is not a fault of the work.
    fn test(&self, d: &mut Done, round: u8) -> Result<(), String> {
        let Some(a) = &d.crew.remiel else { return Ok(()) };
        // A tester that cannot run anything has nothing to add to its first look.
        if round > 1 && d.trial.as_ref().is_none_or(|t| !t.ran) {
            return Ok(());
        }
        self.emit(Event::Phase(Phase::Testing, round));
        let previous = d.trial.take();
        let trial = self.watching(|| {
            self.host.send(a, "the tests", || {
                if a.is_mock() {
                    return Ok(mock::trial());
                }
                let system = prompts::test_system(a);
                let files = diff::stat_text(&d.snapshot.files);
                let said = hide(a, &all_said(&d.said));
                let user = prompts::test_request(&self.brief.task, &said, &files, previous.as_ref(), &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&trial::schema()) };
                trial::parse(&self.host.call(a, &order)?.text, a.node.backend.runs_commands())
            })
        });
        self.check_stop()?;
        match trial {
            Ok(t) => {
                self.emit(Event::Tested { by: a.id(), round, trial: t.clone() });
                d.trial = Some(t);
            }
            Err(error) => self.emit(Event::TestFailed { round, error }),
        }
        d.snapshot = self.wt.snapshot()?;
        Ok(())
    }

    /// The Raguels, side by side. The rulings of the ones who answered replace the
    /// previous ones: whoever does not answer never approves, and never hides the others.
    fn judge(&self, d: &mut Done, round: u8) -> Result<(), String> {
        self.emit(Event::Phase(Phase::Reviewing, round));
        let (excerpt, truncated) = diff::excerpt(&d.snapshot.text(), REVIEW_DIFF);
        let reviews = self.host.together(&d.crew.raguel, |_, a| {
            let previous = d.reviews.iter().find(|(id, _)| *id == a.id()).map(|(_, r)| r);
            let review = self.host.send(a, "the changes", || {
                if a.is_mock() {
                    return Ok(mock::review(round));
                }
                let request = prompts::ReviewRequest {
                    brief: &self.brief.task,
                    plan: d.plan.as_ref(),
                    said: &hide(a, &all_said(&d.said)),
                    trial: &hide(a, &d.trial.as_ref().map(Trial::as_text).unwrap_or_default()),
                    files: &diff::stat_text(&d.snapshot.files),
                    diff: &hide(a, &excerpt),
                    truncated,
                    previous,
                };
                let system = prompts::review_system(a, &d.crew.michael);
                let user = prompts::review_request(&request, &Fence::new());
                let order = Order { system: &system, user: &user, schema: Some(&review::schema()) };
                review::parse(&self.host.call(a, &order)?.text)
            });
            if !self.cancel.load(Ordering::Relaxed) {
                self.emit(match &review {
                    Ok(r) => Event::Reviewed { by: a.id(), round, review: r.clone() },
                    Err(e) => Event::ReviewFailed { by: a.id(), round, error: e.clone() },
                });
            }
            review.ok().map(|r| (a.id(), r))
        });
        self.check_stop()?;
        d.reviews = reviews.into_iter().flatten().collect();
        Ok(())
    }

    /// Sends somebody who changes the files, and tells which ones while it works.
    fn change(&self, a: &Agent, task: &str, job: impl FnOnce() -> Result<Reply, String>) -> Result<String, String> {
        let reply = self.watching(|| self.host.send(a, task, job))?;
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

    fn supervise(&self, d: &Done) -> Ruling {
        let rulings: Vec<String> =
            d.reviews.iter().map(|(by, r)| format!("{}: {} — {}", by.name(), r.verdict.label(), r.summary)).collect();
        let mut verdict = if rulings.is_empty() { "no ruling".to_string() } else { rulings.join("\n") };
        if let Some(t) = &d.trial {
            verdict.push_str(&format!("\n{}", t.label()));
        }
        for p in &d.problems {
            verdict.push_str(&format!("\n{p}"));
        }
        let (excerpt, _) = diff::excerpt(&d.snapshot.text(), SEELE_DIFF);
        let reviewers: Vec<String> = d.crew.raguel.iter().map(Agent::full_name).collect();
        let work = Work {
            brief: &self.brief.short,
            writer: &d.crew.michael.full_name(),
            reviewer: &reviewers.join(", "),
            verdict: &verdict,
            issues: &d.reviews.iter().map(|(_, r)| r.as_text()).collect::<Vec<_>>().join("\n"),
            files: &diff::stat_text(&d.snapshot.files),
            summary: &all_said(&d.said),
            diff: &excerpt,
        };
        let cwd = self.wt.repo().display().to_string();
        let git = magi_git::status(self.wt.repo());
        let case = seele::Review { subject: Subject::Mission(&work), alarms: &d.alarms, cwd: &cwd, git_status: &git };
        let seele = &self.team.seele;
        seele::settle(seele, seele::review(seele, &case).map(|(r, _)| r).map_err(|e| format!("{e:#}")))
    }
}
