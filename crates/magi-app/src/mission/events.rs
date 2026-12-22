//! How a mission starts and how it comes back. The events arrive from its thread: the
//! mission tells them itself (`story`), here goes what concerns the rest of the shell.

use super::{Mission, MissionMsg, seele_name};
use crate::view::{Ink, Row, Seg};
use crate::{App, Lamp, Msg};
use magi_council::seele;
use magi_mission::{self as mission, CANCELLED, Course, Event, Report, Team, Worktree};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

impl App {
    /// `asked` is the course the user named (`:test`, `:audit`), if any.
    pub(crate) fn start_mission(&mut self, brief: String, asked: Option<Course>) {
        if let Some(m) = &mut self.mission {
            m.open = true;
            if !brief.is_empty() {
                self.screen.say("◆ a mission is already open: F3 to follow it", Ink::Accent);
            }
            return;
        }
        if brief.is_empty() {
            self.screen.say(
                "usage: :mission <request> — the archangels explore, plan, write, test and review it in a copy; you decide",
                Ink::Muted,
            );
            return;
        }
        let Some(parent) = self.cfg.mission.dir() else {
            self.screen.say("◆ mission: nowhere to create the copy (HOME is not set)", Ink::Alert);
            return;
        };
        let Some(task) = self.brief_for(&brief) else { return };
        let task = task.on(asked);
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

        let cancel = Arc::new(AtomicBool::new(false));
        let recalled = task.recalled.clone();
        let team = self.team();
        let (tx, cwd, flag) = (self.tx.clone(), self.session.cwd.clone(), cancel.clone());
        std::thread::spawn(move || {
            let send = |msg: MissionMsg| {
                let _ = tx.send(Msg::Mission { id, msg });
            };
            let prepared = match mission::prepare(&cwd, &parent) {
                Ok(p) => p,
                Err(e) => return send(MissionMsg::Done(Err(e))),
            };
            send(MissionMsg::Prepared {
                copy: prepared.worktree.path().to_path_buf(),
                carried: prepared.carried,
                created: prepared.created,
            });
            let tx_events = std::sync::Mutex::new(tx.clone());
            let emit = move |e: Event| {
                if let Ok(t) = tx_events.lock() {
                    let _ = t.send(Msg::Mission { id, msg: MissionMsg::Event(e) });
                }
            };
            let result = mission::run(&task, prepared.worktree, &team, &flag, &emit);
            send(MissionMsg::Done(result.map(Box::new)));
        });
        let project = magi_git::toplevel(&self.session.cwd).unwrap_or_else(|| self.session.cwd.clone());
        let (rounds, open) = (self.cfg.mission.rounds(), true);
        let mut m = Mission { rounds, open, cancel, ..Mission::new(id, brief, project, asked) };
        m.note(vec![Seg::new("copying the project at its last commit", Ink::Soft)]);
        m.recalled(&recalled);
        self.mission = Some(m);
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
            if let MissionMsg::Done(Ok(done)) = msg {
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
        }
    }

    fn mission_event(&mut self, e: Event) {
        let archive = if matches!(e, Event::Cast(_)) { self.archive() } else { None };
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

    fn mission_done(&mut self, result: Result<Box<(Report, Worktree)>, String>) {
        let Some(m) = self.mission.as_mut() else { return };
        match result {
            Ok(done) => {
                let (report, worktree) = *done;
                let (stat, clean, work) = (report.stat(), report.clean_approval(), report.has_work());
                m.finish(report);
                // It opens by itself only if the user is not doing something else.
                let idle = self.editor.is_empty() && self.running.is_none() && self.deliberation.is_none();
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
            // Another node is the user's choice: magi never goes around a refusal by itself.
            let text = match m.agents.iter().rev().find(|a| a.error.is_some()) {
                Some(a) => format!(
                    "Rephrase the request, or give {} to another node than {} in [angels].",
                    a.angel.key(),
                    a.node.name()
                ),
                None => "Rephrase the request.".into(),
            };
            say(self, text, Ink::Accent, Ink::Alert);
        }
        self.screen.log(vec![Seg::new(format!("任務 {label} {what}"), Ink::Alert)]);
        // The request goes back to the command line, unless the user is typing something else.
        if self.editor.is_empty() {
            self.editor.set(m.command());
        }
        format!("{what}: {}", magi_text::one_line(e, 400))
    }
}
