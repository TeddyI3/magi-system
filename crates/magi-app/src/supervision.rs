//! SEELE nell'app: si sveglia sugli allarmi, giudica in un thread, e il suo
//! giudizio può solo fermare (un veto riporta la decisione all'utente).

use super::view::{Ink, Row, Seg};
use super::{App, Lamp, Msg, Target, Watch};
use magi_backends::{Place, Reply};
use magi_council::engine::{self, Responder};
use magi_council::seele::{self, Alarm, Review, Ruling, Subject};
use magi_council::{NodeId, Outcome, Vote};
use magi_router::Risk;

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
            let result = seele::review(&s, &r).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Ruling { target: Target::Case(id), result, place: s.backend.place() });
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
        self.alarm_log(&alarms);
        self.screen.push(Row::one(format!("SEELE wakes: {}", seele::describe(&alarms)), Ink::Seele).gutter(Ink::Seele));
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
            let result = seele::review(&s, &r).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Ruling { target: Target::Answer(id), result, place: s.backend.place() });
        });
        id
    }

    pub(super) fn on_ruling(&mut self, target: Target, result: Result<(Ruling, Reply), String>, place: Place) {
        let ruling = result.map(|(ruling, _)| {
            self.usage.count(place);
            ruling
        });
        let ruling = seele::settle(&self.supervisor.seele, ruling);
        self.supervisor.lamp = if ruling.is_veto() { Lamp::Vetoed } else { Lamp::Passed };
        if ruling.is_veto() {
            self.supervisor.vetoes += 1;
        }
        let ink = if ruling.is_veto() { Ink::Seele } else { Ink::Good };
        self.screen.log(vec![
            Seg::new("SEELE ", Ink::Seele).bold(),
            Seg::new(format!("{} {}", ruling.kanji(), ruling.label()), ink),
        ]);
        match target {
            Target::Case(id) => self.ruling_on_case(id, ruling),
            Target::Answer(id) => self.ruling_on_answer(id, ruling),
        }
    }

    fn ruling_on_case(&mut self, id: u32, ruling: Ruling) {
        let Some(d) = self.deliberation.as_mut().filter(|d| d.id == id) else { return };
        let alarms = match &d.seele {
            Watch::Reviewing(a) | Watch::Ruled(a, _) => a.clone(),
            Watch::Quiet => Vec::new(),
        };
        d.seele = Watch::Ruled(alarms, ruling.clone());
        let outcome = d.outcome.unwrap_or(Outcome::Conditional);
        // SEELE non approva mai: al massimo lascia passare ciò che il consiglio ha approvato.
        if engine::runs_automatically(outcome, Some(&ruling)) {
            let (cmd, quorum) = (d.cmd.clone(), d.risk.class.quorum());
            self.deliberation = None;
            self.screen
                .say(format!("◆ council: 承認 approved ({quorum}) · SEELE 異議なし: {}", ruling.reason()), Ink::Good);
            self.execute(cmd);
        }
    }

    fn ruling_on_answer(&mut self, id: u32, ruling: Ruling) {
        let held = self.suggestion.as_ref().is_some_and(|s| s.held == Some(id));
        if ruling.is_veto() {
            if held {
                self.suggestion = None;
            }
            let tail = if held { " · suggestion withdrawn" } else { "" };
            self.screen
                .push(Row::one(format!("SEELE 拒否 veto: {}{tail}", ruling.reason()), Ink::Seele).gutter(Ink::Seele));
        } else {
            if held && let Some(s) = self.suggestion.as_mut() {
                s.held = None;
            }
            self.screen.push(
                Row::one(format!("SEELE 異議なし no objection: {}", ruling.reason()), Ink::Muted).gutter(Ink::Seele),
            );
        }
    }
}
