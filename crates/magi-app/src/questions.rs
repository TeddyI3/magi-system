//! Le domande `??`: il piano (chi risponde, cosa si oscura) viene da
//! [`engine::plan_question`]; la risposta viene ripulita, mostrata e, se
//! scatta un allarme, il suo suggerimento resta trattenuto finché SEELE non giudica.

use super::view::{self, Ink, Row, Seg};
use super::{App, Lamp, Msg, NodeState, Suggestion};
use magi_backends::{Place, Reply};
use magi_council::engine::{self, QuestionPlan, Responder};
use magi_council::seele;

/// Righe del terminale mandate come contesto insieme alla domanda.
const CONTEXT_LINES: usize = 40;

impl App {
    pub(super) fn ask(&mut self, question: String) {
        if question.is_empty() {
            return;
        }
        if magi_router::looks_like_work(&question) {
            self.screen
                .say("  tip: to have code written and reviewed by different nodes, use :mission <request>", Ink::Muted);
        }
        let context = self.context();
        let plan = engine::plan_question(
            &question,
            &context,
            &self.nodes,
            &self.supervisor.seele,
            self.cfg.complexity_threshold,
        );
        self.announce(&plan);
        let place = match plan.responder {
            Responder::Node(id) => {
                self.node_state[id.index()] = NodeState::Thinking;
                self.node(id).backend.place()
            }
            Responder::Seele => {
                self.supervisor.lamp = Lamp::Answering;
                self.supervisor.seele.backend.place()
            }
        };
        let (nodes, seele, cwd, tx) =
            (self.nodes.clone(), self.supervisor.seele.clone(), self.session.cwd.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let result = engine::answer(&plan, &nodes, &seele, &cwd).map_err(|e| format!("{e:#}"));
            let _ = tx.send(Msg::Answer {
                by: plan.responder,
                question: plan.question,
                context: plan.context,
                result,
                place,
            });
        });
    }

    /// Cartella, ramo, ultimo codice d'uscita e ultime righe del terminale.
    fn context(&self) -> String {
        let rows = &self.screen.rows;
        let recent: Vec<String> = rows[rows.len().saturating_sub(CONTEXT_LINES)..].iter().map(Row::text).collect();
        format!(
            "directory: {}\ngit branch: {}\nlast exit code: {}\nlast terminal lines:\n{}",
            self.session.short_cwd(),
            self.session.branch.as_deref().unwrap_or("-"),
            self.session.last_exit,
            recent.join("\n")
        )
    }

    /// Dice nel terminale e nel registro dove va la domanda e perché.
    fn announce(&mut self, plan: &QuestionPlan) {
        match plan.responder {
            Responder::Seele => {
                let why = plan.local_reason.clone().unwrap_or_default();
                let label = self.supervisor.seele.label();
                self.screen.push(Row::new(vec![
                    Seg::new("◆ ROUTER ", Ink::Muted),
                    Seg::new(format!("{why} → "), Ink::Muted),
                    Seg::new("SEELE", Ink::Seele).bold(),
                    Seg::new(format!(" ({label} · local, nothing leaves this machine)"), Ink::Muted),
                ]));
            }
            Responder::Node(id) => {
                let node = self.node(id).clone();
                if plan.redacted > 0 {
                    self.screen.log(vec![
                        Seg::new("BALTHASAR ", Ink::Privacy),
                        Seg::new(format!("{} secrets redacted before the cloud", plan.redacted), Ink::Soft),
                    ]);
                }
                self.screen.push(
                    Row::new(vec![
                        Seg::new(id.name(), Ink::Who(plan.responder)).bold(),
                        Seg::new(format!(" · {} · {}", node.backend.label(), node.backend.place_label()), Ink::Muted),
                    ])
                    .gutter(Ink::Who(plan.responder))
                    .right(Seg::new(format!("complexity {:.2}", plan.complexity), Ink::Muted)),
                );
            }
        }
        let who = plan.responder;
        self.screen.log(vec![Seg::new("?? → ", Ink::Soft), Seg::new(who.name(), Ink::Who(who))]);
    }

    pub(super) fn on_answer(
        &mut self,
        by: Responder,
        question: String,
        context: String,
        result: Result<Reply, String>,
        place: Place,
    ) {
        match by {
            Responder::Node(id) => self.node_state[id.index()] = NodeState::Idle,
            Responder::Seele => self.supervisor.lamp = Lamp::Asleep,
        }
        let reply = match result {
            Ok(reply) => reply,
            Err(e) => {
                if let Responder::Node(id) = by {
                    self.node_state[id.index()] = NodeState::Error;
                }
                self.screen.push(Row::one(magi_text::one_line(&e, 300), Ink::Alert).gutter(Ink::Alert));
                if magi_backends::refused(&e) {
                    self.screen.say(
                        "  often a false positive (cybersecurity, biology): ↑ recalls the question so you can rephrase it",
                        Ink::Accent,
                    );
                }
                return;
            }
        };
        self.usage.count(place);
        let body = magi_text::clean(&reply.text);
        self.render_answer(by, &body);
        if reply.output_tokens > 0 {
            let usage = format!("{} tokens in · {} out", reply.input_tokens, reply.output_tokens);
            self.screen.push(Row::one(usage, Ink::Muted).gutter(Ink::Who(by)));
        }
        let found = engine::suggestion(&body);
        // Le risposte del consiglio passano dalle regole di SEELE; le sue no.
        let alarms = match by {
            Responder::Node(_) => seele::answer_alarms(&self.supervisor.seele, &context, &body, found.as_deref()),
            Responder::Seele => Vec::new(),
        };
        let held =
            (!alarms.is_empty()).then(|| self.wake_for_answer(by, question, body.clone(), found.clone(), alarms));
        if let Some(cmd) = found {
            self.suggestion = Some(Suggestion { by, cmd, held });
        }
    }

    /// The answer line by line, with the speaker's colour on the left edge.
    fn render_answer(&mut self, by: Responder, body: &str) {
        let mut in_code = false;
        for raw in body.lines() {
            if raw.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let row =
                if in_code { Row::new(vec![Seg::new(format!(" {raw} "), Ink::Code)]) } else { view::markdown(raw) };
            self.screen.push(row.gutter(Ink::Who(by)));
        }
    }
}
