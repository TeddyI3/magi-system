//! What happens during a mission, told: every event becomes state, and a line of the
//! activity. The view and the commands without a TUI both read it from here.

use super::{AgentRun, DIFF_BYTES, Mission, Stage, Tab, plural, seele_name};
use crate::view::{Ink, LogEntry, Row, Seg};
use magi_angels::{AgentEvent, Angel};
use magi_backends::Place;
use magi_council::NodeId;
use magi_council::engine::Responder;
use magi_council::seele;
use magi_mission::archive::Archive;
use magi_mission::audit::Extent;
use magi_mission::memory::Known;
use magi_mission::{
    self as mission, Carried, Casting, Course, Event, Left, Phase, Report, Review, Severity, Tokens, Trial, Verdict,
    diff,
};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

fn verdict_ink(v: Verdict) -> Ink {
    match v {
        Verdict::Approve => Ink::Good,
        Verdict::Changes => Ink::Accent,
        Verdict::Reject => Ink::Alert,
    }
}

fn trial_ink(t: &Trial) -> Ink {
    match t.good() {
        Some(false) => Ink::Alert,
        Some(true) => Ink::Good,
        None => Ink::Accent,
    }
}

/// `no issues`, `1 issue`, `4 issues, 2 serious`.
fn count_issues(r: &Review) -> String {
    if r.issues.is_empty() {
        return "no issues".into();
    }
    let all = plural(r.issues.len(), "issue");
    let serious = r.count(Severity::High);
    if serious > 0 { format!("{all}, {serious} serious") } else { all }
}

/// The first few paths, cleaned, and how many more.
fn some_paths(paths: &[String]) -> String {
    let shown: Vec<String> = paths.iter().take(4).map(|p| magi_text::one_line(p, 80)).collect();
    let more = paths.len().saturating_sub(shown.len());
    if more > 0 { format!("{} and {more} more", shown.join(", ")) } else { shown.join(", ") }
}

/// `MICHAEL of MELCHIOR-1`, in the node's colour.
fn who(angel: Angel, id: NodeId) -> Vec<Seg> {
    vec![
        Seg::new(angel.name(), Ink::Who(Responder::Node(id))).bold(),
        Seg::new(format!(" of {}", id.name()), Ink::Muted),
    ]
}

fn stage(phase: Phase) -> Stage {
    match phase {
        Phase::Casting => Stage::Casting,
        Phase::Exploring => Stage::Exploring,
        Phase::Planning => Stage::Planning,
        Phase::Writing | Phase::Fixing => Stage::Writing,
        Phase::Testing => Stage::Testing,
        Phase::Reviewing => Stage::Reviewing,
        Phase::Auditing => Stage::Auditing,
        Phase::Checking => Stage::Checking,
        Phase::Supervising => Stage::Supervising,
    }
}

impl Mission {
    /// A line of the activity.
    pub(super) fn note(&mut self, segs: Vec<Seg>) {
        self.timeline.push(LogEntry { at: SystemTime::now(), row: Row::new(segs) });
    }

    fn remark(&mut self, text: impl Into<String>, ink: Ink) {
        self.note(vec![Seg::new(text, ink)]);
    }

    /// The request names earlier missions: what they found comes along.
    pub fn recalled(&mut self, ids: &[String]) {
        if !ids.is_empty() {
            self.remark(format!("what {} found comes along", ids.join(", ")), Ink::Soft);
        }
    }

    /// What is remembered and goes along with the request.
    pub fn remembered(&mut self, known: &Known) {
        let (notes, others) = (plural(known.names.len(), "note"), known.others);
        let told = match (known.names.is_empty(), others) {
            (true, 0) => None,
            (true, _) => Some(format!("{} from earlier work, by name alone", plural(others, "note"))),
            (false, 0) => Some(format!("{notes} from earlier work: {}", some_paths(&known.names))),
            (false, _) => {
                Some(format!("{notes} from earlier work: {} ({others} more by name)", some_paths(&known.names)))
            }
        };
        if let Some(told) = told {
            self.remark(told, Ink::Soft);
        }
        if known.own > 0 {
            self.remark(format!("{} of yours, for every project", plural(known.own, "note")), Ink::Soft);
        }
        for why in &known.left_out {
            self.remark(format!("a note of the project was not read: {}", magi_text::one_line(why, 200)), Ink::Alert);
        }
    }

    /// The copy is ready, with what came along from the project and what did not.
    pub fn prepared(&mut self, copy: PathBuf, carried: &Carried, created: bool) {
        if created {
            let text = "no git here: magi made a local repository with a first commit (credential files left out)";
            self.remark(text, Ink::Accent);
        }
        if !carried.paths.is_empty() {
            let changes = plural(carried.paths.len(), "uncommitted change");
            self.remark(format!("the copy has the project as it is: {changes} came along"), Ink::Muted);
        }
        if !carried.left.is_empty() {
            let left = some_paths(&carried.left);
            self.remark(format!("kept out of the copy (credentials or not a file): {left}"), Ink::Accent);
        }
        self.copy = Some(copy);
    }

    /// Something happened. Returns where a model was called, to count the call.
    pub fn take(&mut self, e: Event) -> Option<Place> {
        match e {
            Event::Cast(c) => return self.cast(*c),
            Event::Agent(e) => return self.agent(e),
            Event::Phase(phase, round) => {
                self.round = round;
                self.stage = stage(phase);
                if phase == Phase::Fixing {
                    self.remark(format!("round {round}: fixing what tests and reviews found"), Ink::Soft);
                }
            }
            Event::Explored(f) => {
                let mut segs = who(Angel::Uriel, f.by);
                let first = f.facts.first().map(|x| magi_text::one_line(x, 200)).unwrap_or_default();
                let more = if f.facts.len() > 1 { format!(" · {} more", f.facts.len() - 1) } else { String::new() };
                segs.push(Seg::new(format!(" explored {}: {first}{more}", f.focus), Ink::Soft));
                self.note(segs);
                self.findings.push(f);
            }
            Event::Planned { by, plan } => {
                let mut segs = who(Angel::Gabriel, by);
                let parts =
                    if plan.parts.len() > 1 { format!(" in {} parts", plan.parts.len()) } else { String::new() };
                segs.push(Seg::new(format!(" planned {}{parts}", plural(plan.steps(), "step")), Ink::Soft));
                self.note(segs);
                self.plan = Some(plan);
                self.show(Tab::Plan);
            }
            Event::PlanFailed { error } => {
                let why = magi_text::one_line(&error, 200);
                self.remark(format!("no plan ({why}): the writer works from the request"), Ink::Accent);
            }
            Event::Recast { crew, moves } => {
                for x in moves {
                    let mut segs = who(x.angel, x.to);
                    segs.push(Seg::new(format!(" takes over from {}: {}", x.from.name(), x.why), Ink::Accent));
                    self.note(segs);
                }
                let tester = self.casting.as_ref().is_some_and(|c| c.crew.remiel.is_some());
                if tester && crew.remiel.is_none() {
                    self.remark("only documents changed: there are no tests to write", Ink::Soft);
                }
                if let Some(c) = &mut self.casting {
                    c.crew = *crew;
                }
            }
            Event::Asked(q) => {
                let mut segs = who(q.angel, q.node);
                segs.push(Seg::new(format!(" asks: {}", q.text), Ink::Accent).bold());
                self.note(segs);
                (self.question, self.picked) = (Some(q), 0);
            }
            Event::Settled(s) => {
                self.question = None;
                self.remark(s.line(), Ink::Soft);
                self.settled.push(s);
            }
            // The models choose the names: cleaned before they reach the terminal.
            Event::Files(files) => {
                self.files = files.iter().map(|f| magi_text::one_line(f, 300)).collect();
                if !self.files.is_empty() && self.reviews.is_empty() {
                    self.show(Tab::Files);
                }
            }
            Event::Wrote { by, angel, summary, denied } => {
                let mut segs = who(angel, by);
                segs.push(Seg::new(format!(" {}", mission::headline(&summary)), Ink::Soft));
                if denied > 0 {
                    segs.push(Seg::new(format!(" · {denied} actions denied by the sandbox"), Ink::Privacy));
                }
                self.note(segs);
            }
            Event::Running(command) => {
                self.remark(format!("magi runs the tests: {}", magi_text::one_line(&command, 200)), Ink::Soft);
            }
            Event::Tested { by, trial, .. } => {
                let mut segs = match by {
                    Some(id) => who(Angel::Remiel, id),
                    None if self.trial.is_none() => vec![Seg::new("the project's own tests", Ink::Muted)],
                    None => vec![Seg::new("the same tests again", Ink::Muted)],
                };
                segs.push(Seg::new(format!(" {}", trial.headline()), trial_ink(&trial)).bold());
                self.note(segs);
                self.trial = Some(trial);
                if self.course() == Course::Test {
                    self.show(Tab::Review);
                }
            }
            Event::TestFailed { error, .. } => {
                self.remark(format!("no report on the tests: {}", magi_text::one_line(&error, 200)), Ink::Accent);
                self.trial = None;
            }
            Event::Reviewed { by, round, review } => {
                let mut segs = who(Angel::Raguel, by);
                let verdict = format!(" {} {}", review.verdict.kanji(), review.verdict.label().to_lowercase());
                segs.push(Seg::new(verdict, verdict_ink(review.verdict)).bold());
                segs.push(Seg::new(format!(" · {}", count_issues(&review)), Ink::Soft));
                self.note(segs);
                self.reviews.push((round, by, review));
                self.show(Tab::Review);
            }
            Event::ReviewFailed { by, error, .. } => {
                let mut segs = who(Angel::Raguel, by);
                segs.push(Seg::new(format!(" gave no ruling: {}", magi_text::one_line(&error, 200)), Ink::Alert));
                self.note(segs);
            }
            Event::Audited(r) => {
                let mut segs = who(Angel::Raguel, r.by);
                let mut found = plural(r.issues.len(), "finding");
                if !r.known.is_empty() {
                    let gone = r.known.iter().filter(|w| w.gone).count();
                    found.push_str(&format!(", of those known {} still there, {gone} gone", r.known.len() - gone));
                }
                let said = magi_text::one_line(&r.covered, 200);
                segs.push(match r.extent {
                    Extent::Whole => Seg::new(format!(" examined {}: {found}", r.area), Ink::Soft),
                    Extent::Part => Seg::new(format!(" examined {} only in part: {found}", r.area), Ink::Accent),
                    Extent::Nothing => Seg::new(format!(" did not examine {}: {said}", r.area), Ink::Alert),
                });
                self.note(segs);
                self.audited.push(r);
                self.show(Tab::Review);
            }
            Event::Checked { by, findings, refuted } => {
                let mut segs = who(Angel::Raguel, by);
                let checked = plural(findings, "finding");
                segs.push(Seg::new(format!(" checked {checked} of the others: {refuted} refuted"), Ink::Soft));
                self.note(segs);
            }
            Event::Noted { notes, lost } => {
                for p in &notes {
                    let what = format!(": {}", magi_text::one_line(&p.text(), 160));
                    self.note(vec![
                        Seg::new(format!("{} note ", p.label()), Ink::Soft),
                        Seg::new(p.name.clone(), Ink::Accent),
                        Seg::new(what, Ink::Soft),
                    ]);
                }
                if let Some(why) = lost {
                    self.remark(format!("what this mission would remember is not kept: {why}"), Ink::Accent);
                }
            }
            Event::Alarms(alarms) => {
                // The usual look is nobody's business: SEELE is silent unless it objects.
                if !seele::routine(&alarms) {
                    self.note(vec![seele_name(), Seg::new(format!(" wakes: {}", seele::describe(&alarms)), Ink::Soft)]);
                }
                self.alarms = alarms;
            }
            Event::Ruled { ruling, place } => {
                if ruling.is_veto() || !seele::routine(&self.alarms) {
                    let ink = if ruling.is_veto() { Ink::Seele } else { Ink::Good };
                    self.note(vec![
                        seele_name(),
                        Seg::new(format!(" {} {}", ruling.kanji(), ruling.label().to_lowercase()), ink).bold(),
                        Seg::new(format!(": {}", ruling.reason()), Ink::Soft),
                    ]);
                }
                self.ruling = Some(ruling);
                return Some(place);
            }
            Event::Helping(round) => {
                (self.round, self.stage) = (round, stage(Phase::Fixing));
                self.rounds = self.rounds.max(round);
                // If no alarm is left, nobody rules again: the veto was about the work before.
                (self.alarms, self.ruling) = (Vec::new(), None);
                self.note(vec![seele_name(), Seg::new(" helps: its model corrects what it vetoed", Ink::Accent)]);
            }
            Event::Advised { advice, place } => {
                let text = match &advice {
                    Ok(said) => format!(" helps: {said}"),
                    Err(e) => format!(" could not help: {}", magi_text::one_line(e, 200)),
                };
                self.note(vec![seele_name(), Seg::new(text, Ink::Accent)]);
                let said = advice.ok()?;
                if let Some(ruling) = &mut self.ruling {
                    ruling.advise(&said);
                }
                return Some(place);
            }
            Event::HelpLeftOut { why, report } => {
                self.back_to(&report);
                self.note(vec![seele_name(), Seg::new(format!("'s correction was left out: {why}"), Ink::Accent)]);
            }
        }
        None
    }

    /// The crew is chosen: the page shows why.
    fn cast(&mut self, c: Casting) -> Option<Place> {
        let r = &c.reading;
        self.note(vec![
            Seg::new("METATRON", Ink::Text).bold(),
            Seg::new(format!(" reads it as {}", r.label()), Ink::Text),
            Seg::new(if r.reason.is_empty() { String::new() } else { format!(": {}", r.reason) }, Ink::Soft),
        ]);
        let mut seats = Vec::new();
        for a in c.crew.all() {
            if !seats.is_empty() {
                seats.push(Seg::new(" · ", Ink::Muted));
            }
            seats.push(Seg::new(a.angel.name(), Ink::Who(Responder::Node(a.id()))).bold());
            seats.push(Seg::new(format!(" {}", a.node.backend.label()), Ink::Soft));
        }
        self.note(seats);
        if c.crew.same_family() {
            let text =
                "whoever did the work and whoever reviews it are of the same family: the cross-check is worth less";
            self.remark(text, Ink::Accent);
        }
        let place = r.place;
        self.kind = Some(r.kind);
        self.casting = Some(c);
        self.show(Tab::Angels);
        place
    }

    /// An agent starts, ends, or is replaced.
    fn agent(&mut self, e: AgentEvent) -> Option<Place> {
        match e {
            AgentEvent::Started { id, angel, node, model, task } => {
                self.agents.push(AgentRun {
                    id,
                    angel,
                    node,
                    model,
                    task,
                    started: Instant::now(),
                    took: None,
                    error: None,
                    tokens: Tokens::default(),
                });
                None
            }
            AgentEvent::Ended { id, place, error, tokens, .. } => {
                self.tokens += tokens;
                // Taken up again, the work counts its agents anew: the last one is meant.
                if let Some(a) = self.agents.iter_mut().rfind(|a| a.id == id) {
                    a.took = Some(a.started.elapsed());
                    a.error = error.map(|e| magi_text::one_line(&e, 300));
                    a.tokens = tokens;
                }
                Some(place)
            }
            AgentEvent::StoodIn { angel, node, model, why } => {
                let (angel, node, why) = (angel.name(), node.name(), magi_text::one_line(&why, 200));
                let text = format!(" stands in for {angel} of {node} ({model}): {why}");
                self.note(vec![seele_name(), Seg::new(text, Ink::Accent)]);
                Some(Place::Local)
            }
        }
    }

    /// The work is back: from here on the clock is still.
    pub fn finish(&mut self, report: Report) {
        (self.stage, self.again) = (Stage::Ready, false);
        (self.question, self.answers) = (None, None);
        self.ended = Some(self.started.elapsed());
        self.diff = diff::lines(&report.snapshot.text(), DIFF_BYTES);
        self.report = Some(report);
    }

    /// One more round went nowhere: what it said no longer counts.
    pub fn restore(&mut self, report: Report) {
        self.back_to(&report);
        (self.settled, self.findings, self.round) = (report.settled.clone(), report.findings.clone(), report.rounds);
        if let Some(c) = &mut self.casting {
            c.crew = report.crew.clone();
        }
        self.cancel = Arc::default();
        self.finish(report);
    }

    /// What was said after `report` was about work that is no longer there.
    fn back_to(&mut self, report: &Report) {
        self.reviews.retain(|(round, ..)| *round <= report.rounds);
        (self.trial, self.alarms, self.ruling) = (report.trial.clone(), report.alarms.clone(), report.ruling.clone());
        self.round = report.rounds;
    }

    /// The work is taken up again: the clock goes on from where it was.
    pub fn resume(&mut self, left: Left) {
        self.remark(format!("you: {}", left.label()), Ink::Accent);
        self.started = Instant::now().checked_sub(self.elapsed()).unwrap_or_else(Instant::now);
        let stage = if left == Left::Judge { Stage::Reviewing } else { Stage::Writing };
        (self.stage, self.again, self.ended) = (stage, true, None);
        self.rounds = self.rounds.max(self.round + 1);
        // SEELE says it again, if it still objects.
        (self.alarms, self.ruling) = (Vec::new(), None);
        (self.confirm, self.refused, self.tab_chosen) = (false, false, false);
        self.show(Tab::Activity);
    }

    /// Takes its id in the archive, now that its kind is known.
    pub fn christen(&mut self, a: &Archive) {
        if self.name.is_some() {
            return;
        }
        let kind = self.sort();
        match a.reserve(kind, self.started_at) {
            Ok(id) => {
                self.note(vec![
                    Seg::new(format!("named {id}"), Ink::Accent).bold(),
                    Seg::new(format!(" · {}", kind.about()), Ink::Soft),
                ]);
                self.name = Some(id);
            }
            Err(e) => self.remark(format!("no id in the archive: {e}"), Ink::Accent),
        }
    }

    /// It is over: `outcome` says how. The archive keeps it, if there is one.
    pub fn close(&mut self, outcome: String, archive: Option<&Archive>) -> Result<(), String> {
        self.closed = Some(outcome);
        self.ended.get_or_insert_with(|| self.started.elapsed());
        (self.open, self.confirm, self.refused) = (false, false, false);
        (self.question, self.answers) = (None, None);
        let Some(a) = archive else { return Ok(()) };
        if self.name.is_none() {
            self.name = Some(a.reserve(self.sort(), self.started_at)?);
        }
        let id = self.name.clone().unwrap_or_default();
        self.told(&id, |r| a.write(r)).map(|_| ())
    }
}
