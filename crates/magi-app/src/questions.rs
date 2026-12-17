//! Le domande `??`: il piano (chi risponde, cosa si oscura) viene da
//! [`engine::plan_question`]; la risposta viene ripulita, mostrata e, se
//! scatta un allarme, il suo suggerimento resta trattenuto finché SEELE non giudica.

use super::view::{Ink, Row, Seg};
use super::{App, Lamp, Msg, NodeState, Suggestion};
use magi_backends::{Place, Reply};
use magi_council::engine::{self, Budget, QuestionPlan, Responder};
use magi_council::seele;

/// Righe del terminale mandate come contesto insieme alla domanda.
const CONTEXT_LINES: usize = 40;

impl App {
    pub(super) fn ask(&mut self, question: String) {
        if question.is_empty() {
            return;
        }
        if magi_router::looks_like_work(&question) {
            self.screen.say(
                "  suggerimento: per far scrivere il codice e farlo rivedere da un altro nodo usa :missione <richiesta>",
                Ink::Muted,
            );
        }
        let context = self.context();
        let budget = Budget { spent_usd: self.usage.spent_usd, limit_usd: self.cfg.budget_usd };
        let plan = engine::plan_question(
            &question,
            &context,
            &self.nodes,
            &self.supervisor.seele,
            self.cfg.complexity_threshold,
            budget,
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
            "directory: {}\nramo git: {}\nultimo codice di uscita: {}\nultime righe del terminale:\n{}",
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
                    Seg::new("⟐ ROUTER ", Ink::Muted),
                    Seg::new(format!("{why} → "), Ink::Muted),
                    Seg::new("SEELE", Ink::Seele).bold(),
                    Seg::new(format!(" ({label} · locale, nulla lascia la macchina)"), Ink::Muted),
                ]));
            }
            Responder::Node(id) => {
                let node = self.node(id).clone();
                if plan.redacted > 0 {
                    self.screen.log(vec![
                        Seg::new("BALTHASAR ", Ink::Privacy),
                        Seg::new(format!("oscurati {} segreti prima del cloud", plan.redacted), Ink::Soft),
                    ]);
                }
                if plan.over_budget {
                    self.screen.log(vec![Seg::new("budget superato · nessun modello locale", Ink::Alert)]);
                }
                self.screen.push(Row::new(vec![
                    Seg::new("⟐ ROUTER ", Ink::Muted),
                    Seg::new(format!("complessità {:.2} → ", plan.complexity), Ink::Muted),
                    Seg::new(id.name(), Ink::Who(plan.responder)).bold(),
                    Seg::new(format!(" ({} · {})", node.backend.label(), node.backend.place_label()), Ink::Muted),
                ]));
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
                self.screen.say(format!("{}: {}", by.name(), magi_text::one_line(&e, 300)), Ink::Alert);
                return;
            }
        };
        self.usage.account(&reply, place);
        let body = magi_text::clean(&reply.text);
        self.render_answer(by, &body);
        if reply.output_tokens > 0 {
            let cost = if place == Place::Cloud && reply.cost_usd > 0.0 {
                format!(" · ~${:.4}", reply.cost_usd)
            } else {
                String::new()
            };
            let usage = format!("{}{} tok in / {} out{cost}", " ".repeat(12), reply.input_tokens, reply.output_tokens);
            self.screen.push(Row::one(usage, Ink::Muted));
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

    /// La risposta riga per riga: nome di chi parla, testo, blocchi di codice in evidenza.
    fn render_answer(&mut self, by: Responder, body: &str) {
        let mut in_code = false;
        let mut first = true;
        for raw in body.lines() {
            if raw.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let prefix = if first { format!("{:<12}", by.name()) } else { " ".repeat(12) };
            first = false;
            let text = if in_code { Seg::new(format!("  {raw}"), Ink::Good) } else { Seg::new(raw, Ink::Soft) };
            self.screen.push(Row::new(vec![Seg::new(prefix, Ink::Who(by)).bold(), text]));
        }
    }
}
