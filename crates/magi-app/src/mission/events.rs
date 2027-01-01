//! How a mission starts and how it comes back. The events arrive from its thread: the
//! mission tells them itself (`story`), here goes what concerns the rest of the shell.

use super::{Mission, MissionMsg, Stage, seele_name};
use crate::view::{Ink, Row, Seg};
use crate::{App, Lamp, Msg};
use magi_council::seele;
use magi_mission::errand::{self, Errand};
use magi_mission::{self as mission, Brief, CANCELLED, Course, Event, Question, Report, Team, Worktree, base};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};

impl App {
    /// It is work for sure. `asked` is the course the user named (`:test`, `:audit`), if any.
    pub(crate) fn start_mission(&mut self, brief: String, asked: Option<Course>) {
        if self.already_open(&brief) {
            return;
        }
        if brief.is_empty() {
            self.screen.say(
                "usage: :m <request> — the archangels explore, plan, write, test and review it in a copy; you decide",
                Ink::Muted,
            );
            return;
        }
        let cwd = self.session.cwd.clone();
        let magi = brief.split(|c: char| !c.is_alphanumeric()).any(|w| w.eq_ignore_ascii_case("magi"));
        if magi && !magi_git::toplevel(&cwd).is_some_and(|r| base::is_magi(&r)) {
            self.screen.say("◆ about magi itself? :b <request> works on its own source", Ink::Muted);
        }
        let Some(task) = self.brief_for(&brief, &cwd) else { return };
        self.launch(brief, task.on(asked), asked, cwd);
    }

    /// `:base [request]`: a mission on magi's own source, wherever the shell is; without a
    /// request, on what went wrong in the missions so far.
    pub(crate) fn start_base(&mut self, request: String) {
        if self.already_open(&request) {
            return;
        }
        let request = if request.is_empty() { base::IMPROVE.to_string() } else { request };
        let Some(cwd) = base::source(&self.session.cwd) else {
            return self.screen.say(format!("◆ {}", base::NO_SOURCE), Ink::Alert);
        };
        if self.git_errand(&request, &cwd) {
            return;
        }
        let Some(task) = self.brief_for(&request, &cwd) else { return };
        match task.learning(self.archive().as_ref()) {
            Some(task) => {
                if request == base::IMPROVE {
                    let known = self.archive().map(|a| base::lessons(&a)).unwrap_or_default();
                    self.screen.say("what went wrong so far, as the models will read it:", Ink::Soft);
                    known.iter().for_each(|l| self.screen.say(format!("  {}", l.line()), Ink::Muted));
                }
                self.launch(request, task, None, cwd);
            }
            None => self.screen.say(format!("◆ {}", base::NO_LESSONS), Ink::Muted),
        }
    }

    /// Commit, push, create a remote: no mission can. Shows the commands, and puts the first
    /// on the command line: the user runs it.
    pub(crate) fn git_errand(&mut self, request: &str, project: &Path) -> bool {
        let Some(e) = errand::errand(request, project, &self.session.cwd) else { return false };
        if !e.steps.is_empty() {
            self.screen.say(format!("◆ {}", errand::WHY), Ink::Accent);
        }
        self.propose(&e);
        true
    }

    /// The commands of an errand, and the first of them on the command line.
    pub(super) fn propose(&mut self, e: &Errand) {
        for s in &e.steps {
            self.screen.say(format!("  {}", s.what), Ink::Muted);
            self.screen.say(format!("    {}", s.cmd), Ink::Text);
        }
        e.notes.iter().for_each(|n| self.screen.say(format!("◆ {n}"), Ink::Soft));
        if let Some(first) = e.steps.first() {
            self.offer(first.cmd.clone());
        }
    }

    /// One mission at a time: the open one comes back in sight.
    pub(crate) fn already_open(&mut self, brief: &str) -> bool {
        let Some(m) = &mut self.mission else { return false };
        m.open = true;
        if !brief.is_empty() {
            self.screen.say("◆ a mission is already open: F3 to follow it", Ink::Accent);
        }
        true
    }

    pub(crate) fn launch(&mut self, brief: String, task: Brief, asked: Option<Course>, cwd: PathBuf) {
        let Some(parent) = self.cfg.mission.dir() else {
            self.screen.say("◆ mission: nowhere to create the copy (HOME is not set)", Ink::Alert);
            return;
        };
        let id = self.next_mission;
        self.next_mission += 1;
        self.reading = None;
        self.screen.push(
            Row::new(vec![
                Seg::new("任務 ", Ink::Accent).bold(),
                Seg::new("mission started", Ink::Text),
                Seg::new(" · F3 opens it", Ink::Muted),
            ])
            .gutter(Ink::Accent)
            .note(),
        );
        self.screen.log(vec![Seg::new("任務 ", Ink::Accent), Seg::new("mission started", Ink::Soft)]);

        let known = task.known.clone();
        let project = magi_git::toplevel(&cwd).unwrap_or_else(|| cwd.clone());
        let (rounds, open) = (self.cfg.mission.rounds(), true);
        let mut m = Mission { rounds, open, ..Mission::new(id, brief, project, asked) };
        let (recalled, team, wire) = (task.recalled.clone(), self.team(), Wire::new(&mut m, &self.tx));
        m.task = Some(task.clone());
        std::thread::spawn(move || {
            let prepared = match mission::prepare(&cwd, &parent) {
                Ok(p) => p,
                Err(e) => return wire.send(MissionMsg::Done(Err(e))),
            };
            wire.send(MissionMsg::Prepared {
                copy: prepared.worktree.path().to_path_buf(),
                carried: prepared.carried,
                created: prepared.created,
            });
            let (emit, ask) = (|e| wire.send(MissionMsg::Event(e)), |_: &Question| wire.hear());
            let result = mission::run(&task, prepared.worktree, &team, &wire.cancel, &emit, &ask);
            wire.send(MissionMsg::Done(result.map(Box::new)));
        });
        m.note(vec![Seg::new("copying the project at its last commit", Ink::Soft)]);
        m.recalled(&recalled);
        m.remembered(&known);
        self.mission = Some(m);
    }

    /// One more round on a work that is ready, for what still stands in its way. The copy
    /// goes back to the mission's thread; if the round fails, it returns as it was.
    pub(super) fn resume_mission(&mut self) {
        let (team, tx) = (self.team(), self.tx.clone());
        let Some(m) = self.mission.as_mut().filter(|m| m.stage == Stage::Ready) else { return };
        let Some((report, left)) = m.report.clone().and_then(|r| r.left().map(|l| (r, l))) else { return };
        let Some(task) = m.task.clone() else { return };
        let Some(worktree) = m.worktree.take() else { return };
        let wire = Wire::new(m, &tx);
        m.resume(left);
        std::thread::spawn(move || {
            let (emit, ask) = (|e| wire.send(MissionMsg::Event(e)), |_: &Question| wire.hear());
            let (report, worktree, done) = mission::again(&task, (report, worktree), &team, &wire.cancel, &emit, &ask);
            wire.send(MissionMsg::Again(Box::new((report, worktree)), done));
        });
    }

    /// Who can take part in a mission, and by which rules.
    pub(crate) fn team(&self) -> Team {
        Team {
            nodes: self.nodes.clone(),
            choir: self.choir.clone(),
            seele: self.supervisor.seele.clone(),
            cfg: self.cfg.clone(),
        }
    }

    pub(crate) fn on_mission(&mut self, id: u32, msg: MissionMsg) {
        if self.mission.as_ref().is_none_or(|m| m.id != id) {
            // A mission already closed: only its result matters, so no copy is left behind.
            if let MissionMsg::Done(Ok(done)) | MissionMsg::Again(done, _) = msg {
                let _ = done.1.remove();
            }
            return;
        }
        match msg {
            MissionMsg::Prepared { copy, carried, created } => {
                if let Some(m) = self.mission.as_mut() {
                    m.prepared(copy, &carried, created);
                }
                if created {
                    self.session.branch = magi_git::branch(&self.session.cwd);
                }
            }
            MissionMsg::Event(e) => self.mission_event(e),
            MissionMsg::Done(result) => self.mission_done(result),
            MissionMsg::Again(done, Ok(())) => self.mission_done(Ok(done)),
            MissionMsg::Again(done, Err(e)) => self.mission_restored(*done, &e),
        }
    }

    /// Nothing else has the user's attention: the view of a mission may open by itself.
    fn idle(&self) -> bool {
        self.editor.is_empty() && self.running.is_none() && self.deliberation.is_none()
    }

    fn mission_event(&mut self, e: Event) {
        let archive = if matches!(e, Event::Cast(_)) { self.archive() } else { None };
        match &e {
            Event::Asked(q) => self.mission_asks(q),
            Event::Cast(c) => self.entrance.plans_read(c),
            _ => {}
        }
        let Some(m) = self.mission.as_mut() else { return };
        match &e {
            Event::Alarms(alarms) => {
                self.supervisor.lamp = Lamp::Reviewing;
                if !seele::routine(alarms) {
                    let names = alarms.iter().map(|a| a.trigger.label()).collect::<Vec<_>>().join(", ");
                    self.screen.log(vec![seele_name(), Seg::new(format!(" wakes · {names}"), Ink::Soft)]);
                }
            }
            Event::Ruled { ruling, .. } => {
                self.supervisor.lamp = if ruling.is_veto() { Lamp::Vetoed } else { Lamp::Passed };
                self.supervisor.vetoes += u32::from(ruling.is_veto());
            }
            Event::Helping(_) => self.supervisor.lamp = Lamp::Asleep,
            Event::HelpLeftOut { .. } => self.supervisor.lamp = Lamp::Vetoed,
            _ => {}
        }
        if let Some(place) = m.take(e) {
            self.usage.count(place);
        }
        // The kind is known: the mission takes its id.
        if let Some(a) = archive {
            m.christen(&a);
            if let (Some(id), Some(kind)) = (&m.name, m.kind) {
                self.screen.log(vec![Seg::new(format!("任務 {id} · {}", kind.about()), Ink::Soft)]);
            }
        }
    }

    /// The mission waits: the question stays in the transcript too, for whoever answers from
    /// there.
    fn mission_asks(&mut self, q: &Question) {
        let idle = self.idle();
        let Some(m) = self.mission.as_mut() else { return };
        m.open |= idle;
        let label = m.label();
        let mut rows = vec![Row::new(vec![
            Seg::new("任務 ", Ink::Accent).bold(),
            Seg::new(format!("{label} waits · {} asks: ", q.angel.name()), Ink::Accent),
            Seg::new(q.text.clone(), Ink::Text).bold(),
        ])];
        rows.extend(q.options.iter().enumerate().map(|(i, o)| Row::one(format!("  {} {o}", i + 1), Ink::Text).hang(4)));
        rows.push(Row::one("  :answer with a number or your own words · F3 to read what led here", Ink::Muted));
        rows.into_iter().for_each(|r| self.screen.push(r.gutter(Ink::Accent).note()));
        self.screen.log(vec![Seg::new(format!("任務 {label} waits for an answer"), Ink::Accent)]);
    }

    /// `:answer …`, or a key of the view: the number of an answer, or other words.
    pub(crate) fn answer_mission(&mut self, said: &str) {
        let Some(q) = self.mission.as_ref().and_then(|m| m.question.as_ref()) else {
            return self.screen.say("◆ nobody has asked anything", Ink::Muted);
        };
        let Some(answer) = q.read(said) else {
            let text = format!("◆ answer with a number from 1 to {}, or with your own words", q.options.len());
            return self.screen.say(text, Ink::Accent);
        };
        self.screen.push(Row::one(format!("{}: {answer}", q.text), Ink::Muted).gutter(Ink::Accent).note());
        if let Some(m) = self.mission.as_mut() {
            m.answer(answer);
        }
    }

    /// One more round did not get to its end: the work is there as it was before.
    fn mission_restored(&mut self, (report, worktree): (Report, Worktree), e: &str) {
        let idle = self.idle();
        let Some(m) = self.mission.as_mut() else { return };
        let (stopped, advice) = (m.cancelling(), magi_backends::refused(e).then(|| advice(m)));
        let why = if stopped { "stopped".to_string() } else { format!("failed: {}", magi_text::one_line(e, 400)) };
        let text = format!("one more round {why}. The work is as it was before it");
        m.restore(report);
        m.worktree = Some(worktree);
        m.open |= idle;
        let ink = if stopped { Ink::Soft } else { Ink::Alert };
        let label = m.label();
        for (text, ink) in std::iter::once((text, ink)).chain(advice.map(|a| (a, Ink::Accent))) {
            m.note(vec![Seg::new(text.clone(), ink)]);
            self.screen.push(Row::one(format!("mission {label}: {text}"), ink).gutter(ink).note());
        }
        self.screen.log(vec![Seg::new(format!("任務 {label} ready, as before"), ink)]);
    }

    fn mission_done(&mut self, result: Result<Box<(Report, Worktree)>, String>) {
        // It opens by itself only if the user is not doing something else.
        let idle = self.idle();
        let Some(m) = self.mission.as_mut() else { return };
        match result {
            Ok(done) => {
                let (report, worktree) = *done;
                let (stat, clean, work) = (report.stat(), report.clean_approval(), report.has_work());
                m.finish(report);
                if work {
                    m.worktree = Some(worktree);
                    m.open |= idle;
                    self.mission_ready(&stat, clean);
                } else {
                    // Nothing to apply: the report is all there is.
                    std::thread::spawn(move || worktree.remove());
                    let open = m.open || idle;
                    self.mission_reported(&stat, open);
                }
            }
            Err(e) => {
                let Some(m) = self.mission.take() else { return };
                let outcome = self.mission_failed(&m, &e);
                self.shelve(m, outcome);
            }
        }
    }

    /// There is something to apply: it waits for the user.
    fn mission_ready(&mut self, stat: &str, clean: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        let (label, ink) = (m.label(), if clean { Ink::Good } else { Ink::Accent });
        m.note(vec![Seg::new(format!("ready · {stat}"), ink).bold()]);
        self.screen.push(
            Row::new(vec![
                Seg::new("任務 ", Ink::Accent).bold(),
                Seg::new(format!("mission {label} ready"), ink).bold(),
                Seg::new(format!(" · {stat} · F3 to decide"), Ink::Soft),
            ])
            .gutter(ink)
            .note(),
        );
        self.screen.log(vec![Seg::new(format!("任務 {label} ready"), ink)]);
    }

    /// No file changed: the mission closes by itself, and stays open to be read if `open`.
    fn mission_reported(&mut self, stat: &str, open: bool) {
        let Some(mut m) = self.mission.take() else { return };
        let (label, made) = (m.label(), m.course() == Course::Create);
        let outcome = if made { "ended without changing a file" } else { "report" };
        m.note(vec![Seg::new(format!("{outcome} · {stat}"), Ink::Accent).bold()]);
        self.screen.push(
            Row::new(vec![
                Seg::new("任務 ", Ink::Accent).bold(),
                Seg::new(format!("mission {label}: {outcome}"), Ink::Accent).bold(),
                Seg::new(format!(" · {stat} · F3 to read it"), Ink::Soft),
            ])
            .gutter(Ink::Accent)
            .note(),
        );
        self.shelve(m, outcome.into());
        if open {
            self.reading = self.shelf.len().checked_sub(1);
        }
    }

    /// Says why a mission did not get to the end, and returns it in a few words. The
    /// project is untouched and the copy is gone.
    fn mission_failed(&mut self, m: &Mission, e: &str) -> String {
        let label = m.label();
        let say = |app: &mut App, text: String, ink: Ink, gutter: Ink| {
            app.screen.push(Row::one(text, ink).gutter(gutter).note());
        };
        if m.cancelling() {
            let detail = if e == CANCELLED { String::new() } else { format!(" ({})", magi_text::one_line(e, 200)) };
            let text = format!("mission {label} cancelled: copy removed, project untouched{detail}");
            say(self, text, Ink::Muted, Ink::Muted);
            self.screen.log(vec![Seg::new(format!("任務 {label} cancelled"), Ink::Soft)]);
            return format!("cancelled{detail}");
        }
        let refused = magi_backends::refused(e);
        let what = if refused { "stopped" } else { "failed" };
        say(self, format!("mission {label} {what}: {}", magi_text::one_line(e, 400)), Ink::Alert, Ink::Alert);
        if refused {
            let text = "Often a false positive (cybersecurity, biology). Project untouched, copy removed.";
            say(self, text.into(), Ink::Soft, Ink::Alert);
            say(self, advice(m), Ink::Accent, Ink::Alert);
        }
        self.screen.log(vec![Seg::new(format!("任務 {label} {what}"), Ink::Alert)]);
        // The request goes back to the command line, unless the user is typing something else.
        self.offer(m.command());
        format!("{what}: {}", magi_text::one_line(e, 400))
    }
}

/// Advice when a refusal remains unresolved after any local handoff.
fn advice(m: &Mission) -> String {
    match m.agents.iter().rev().find(|a| a.error.is_some()) {
        Some(a) => format!(
            "Rephrase the request, or give {} to another node than {} in [angels].",
            a.angel.key(),
            a.node.name()
        ),
        None => "Rephrase the request.".into(),
    }
}

/// The mission's thread, seen from inside: what it tells the shell, and what it hears back.
struct Wire {
    id: u32,
    tx: Sender<Msg>,
    answers: Mutex<Receiver<String>>,
    cancel: Arc<AtomicBool>,
}

impl Wire {
    /// The other ends stay with the mission.
    fn new(m: &mut Mission, tx: &Sender<Msg>) -> Wire {
        let (answers, heard) = channel();
        (m.answers, m.cancel) = (Some(answers), Arc::default());
        Wire { id: m.id, tx: tx.clone(), answers: Mutex::new(heard), cancel: m.cancel.clone() }
    }

    fn send(&self, msg: MissionMsg) {
        let _ = self.tx.send(Msg::Mission { id: self.id, msg });
    }

    /// Waits for the user, asleep; stopping the mission ends the wait.
    fn hear(&self) -> Option<String> {
        self.answers.lock().ok()?.recv().ok()
    }
}
