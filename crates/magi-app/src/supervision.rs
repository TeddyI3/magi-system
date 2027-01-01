//! SEELE in the app: it wakes on alarms, rules in a thread, and its ruling can
//! only stop things (a veto hands the decision back to the user). On an alarm it also looks
//! for a safer way. Only the original command can run automatically.

use super::view::{Ink, Row, Seg};
use super::{App, Lamp, Msg, Suggestion, Target, Watch};
use magi_backends::{Place, Reply};
use magi_council::engine::{self, Responder};
use magi_council::seele::{self, Alarm, Help, Review, Ruling, Seele, Subject};
use magi_council::{NodeId, Outcome, Vote};
use magi_router::Risk;
use std::sync::mpsc::Sender;

/// SEELE rules and, if there is reason to, helps: two messages, so that the ruling does not wait.
fn rule(s: &Seele, r: &Review, target: Target, tx: &Sender<Msg>) {
    let place = s.backend.place();
    let ruled = seele::review(s, r).map_err(|e| format!("{e:#}"));
    let helps = seele::helps(s, r, &ruled);
    let why = ruled.as_ref().map(|(ruling, _)| ruling.reason().to_string()).unwrap_or_default();
    let _ = tx.send(Msg::Ruling { target, alarms: r.alarms.to_vec(), result: ruled, place, helps });
    if helps {
        let result = seele::help(s, r, &why).map_err(|e| format!("{e:#}"));
        let _ = tx.send(Msg::Help { target, result, place });
    }
}

impl App {
    fn alarm_log(&mut self, alarms: &[Alarm]) {
        let names = alarms.iter().map(|a| a.trigger.label()).collect::<Vec<_>>().join(", ");
        self.screen.log(vec![Seg::new("SEELE ", Ink::Seele).bold(), Seg::new(format!("wakes · {names}"), Ink::Soft)]);
    }

    pub(super) fn wake_for_case(
        &mut self,
        id: u32,
        cmd: String,
        risk: Risk,
        votes: Vec<(NodeId, Vote)>,
        outcome: Outcome,
        alarms: Vec<Alarm>,
    ) {
        self.alarm_log(&alarms);
        self.supervisor.lamp = Lamp::Reviewing;
        let s = self.supervisor.seele.clone();
        let tx = self.tx.clone();
        let cwd = self.session.cwd.display().to_string();
        let git = magi_git::status(&self.session.cwd);
        std::thread::spawn(move || {
            let r = Review {
                subject: Subject::Council { cmd: &cmd, risk: &risk, votes: &votes, outcome },
                alarms: &alarms,
                cwd: &cwd,
                git_status: &git,
            };
            rule(&s, &r, Target::Case(id), &tx);
        });
    }

    pub(super) fn wake_for_answer(
        &mut self,
        by: Responder,
        question: String,
        answer: String,
        suggestion: Option<String>,
        alarms: Vec<Alarm>,
    ) -> u32 {
        let id = self.supervisor.next_review;
        self.supervisor.next_review += 1;
        self.supervisor.helping = Some((id, suggestion.is_some()));
        let epoch = self.screen.epoch;
        self.alarm_log(&alarms);
        self.supervisor.lamp = Lamp::Reviewing;
        let s = self.supervisor.seele.clone();
        let tx = self.tx.clone();
        let cwd = self.session.cwd.display().to_string();
        let git = magi_git::status(&self.session.cwd);
        std::thread::spawn(move || {
            let r = Review {
                subject: Subject::Answer {
                    by: by.name(),
                    question: &question,
                    answer: &answer,
                    suggestion: suggestion.as_deref(),
                },
                alarms: &alarms,
                cwd: &cwd,
                git_status: &git,
            };
            rule(&s, &r, Target::Answer { id, epoch }, &tx);
        });
        id
    }

    pub(super) fn on_ruling(
        &mut self,
        target: Target,
        alarms: Vec<Alarm>,
        result: Result<(Ruling, Reply), String>,
        place: Place,
        helps: bool,
    ) {
        let ruling = result.map(|(ruling, _)| {
            self.usage.count(place);
            ruling
        });
        if matches!(target, Target::Answer { epoch, .. } if epoch != self.screen.epoch) {
            return;
        }
        let mute = ruling.is_err();
        let ruling = seele::settle(&self.supervisor.seele, ruling);
        if mute && !ruling.is_veto() {
            // Let through by the settings, not by SEELE: the user must know.
            self.screen.push(Row::one(format!("◆ {}", ruling.reason()), Ink::Accent).note());
        }
        self.supervisor.lamp = if ruling.is_veto() { Lamp::Vetoed } else { Lamp::Passed };
        if ruling.is_veto() {
            self.supervisor.vetoes += 1;
        }
        let ink = if ruling.is_veto() { Ink::Seele } else { Ink::Good };
        self.screen.log(vec![
            Seg::new("SEELE ", Ink::Seele).bold(),
            Seg::new(format!("{} {}", ruling.kanji(), ruling.label()), ink),
        ]);
        if helps {
            self.screen.log(vec![Seg::new("SEELE ", Ink::Seele).bold(), Seg::new("looks for a safer way", Ink::Soft)]);
        }
        match target {
            Target::Case(id) => self.ruling_on_case(id, alarms, ruling),
            Target::Answer { id, .. } => self.ruling_on_answer(id, &alarms, ruling),
        }
    }

    fn ruling_on_case(&mut self, id: u32, alarms: Vec<Alarm>, ruling: Ruling) {
        let Some(d) = self.deliberation.as_mut().filter(|d| d.id == id) else { return };
        d.seele = Watch::Ruled(alarms, ruling.clone());
        let outcome = d.outcome.unwrap_or(Outcome::Conditional);
        // SEELE never approves: at most it lets pass what the council approved.
        if engine::runs_automatically(outcome, Some(&ruling)) {
            let (cmd, quorum) = (d.cmd.clone(), d.risk.class.quorum());
            self.deliberation = None;
            let text = format!("◆ council: 承認 approved ({quorum}) · SEELE 異議なし: {}", ruling.reason());
            self.screen.push(Row::one(text, Ink::Good).note());
            self.supervisor.ran = Some((id, self.screen.epoch));
            self.execute(cmd);
        }
    }

    fn ruling_on_answer(&mut self, id: u32, alarms: &[Alarm], ruling: Ruling) {
        let held = self.suggestion.as_ref().is_some_and(|s| s.held == Some(id));
        if !ruling.is_veto() {
            if held && let Some(s) = self.suggestion.as_mut() {
                s.held = None;
            }
            return;
        }
        if held {
            self.suggestion = None;
        }
        let tail = if held { " · suggestion withdrawn" } else { "" };
        let text = format!("SEELE 拒否 veto: {}{tail} ({})", ruling.reason(), seele::describe(alarms));
        self.screen.push(Row::one(text, Ink::Seele).gutter(Ink::Seele).note());
    }

    /// The safer way that SEELE found. Its command is offered, never run.
    pub(super) fn on_help(&mut self, target: Target, result: Result<(Help, Reply), String>, place: Place) {
        let help = result.map(|(help, _)| {
            self.usage.count(place);
            help
        });
        if matches!(target, Target::Answer { epoch, .. } if epoch != self.screen.epoch) {
            return;
        }
        let help = match help {
            Ok(help) => help,
            Err(e) => {
                let text = format!("could not help: {}", magi_text::one_line(&e, 200));
                self.screen.log(vec![Seg::new("SEELE ", Ink::Seele).bold(), Seg::new(text, Ink::Soft)]);
                return;
            }
        };
        match target {
            Target::Case(id) => self.help_on_case(id, help),
            Target::Answer { id, .. } => self.help_on_answer(id, help),
        }
    }

    fn help_on_case(&mut self, id: u32, help: Help) {
        // The original command already ran. Show the advice without offering a second action.
        if self.supervisor.ran.take_if(|x| *x == (id, self.screen.epoch)).is_some() {
            self.screen.push(Row::one(format!("SEELE helps: {}", help.said), Ink::Soft).gutter(Ink::Seele).note());
            return;
        }
        // The user may have decided meanwhile.
        let Some(d) = self.deliberation.as_mut().filter(|d| d.id == id) else { return };
        if let Watch::Ruled(_, ruling) = &mut d.seele {
            ruling.advise(&help.said);
        }
        if help.command.is_some() {
            d.safer = help.command;
        }
        self.screen.push(Row::one(format!("SEELE helps: {}", help.said), Ink::Soft).gutter(Ink::Seele).note());
    }

    fn help_on_answer(&mut self, id: u32, help: Help) {
        self.screen.push(Row::one(format!("SEELE helps: {}", help.said), Ink::Soft).gutter(Ink::Seele).note());
        let Some(cmd) = help.command else { return };
        self.screen.push(Row::new(vec![Seg::new(format!(" {cmd} "), Ink::Code)]).gutter(Ink::Seele));
        // After another line the command belongs to an old request: it stays there to be read.
        let Some((_, led)) = self.supervisor.helping.take_if(|h| h.0 == id) else { return };
        if let Some(lead) = self.entrance.lead.as_mut().filter(|_| led) {
            (lead.cmd, lead.typing) = (cmd.clone(), false);
        }
        self.suggestion = Some(Suggestion { by: Responder::Seele, cmd, held: None });
    }
}
