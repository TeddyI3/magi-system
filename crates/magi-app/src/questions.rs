//! The `?` questions: the plan (who answers, what is redacted) comes from
//! [`engine::plan_question`]; the answer is cleaned, shown and, if an alarm fires,
//! its suggestion is held until SEELE has ruled.

use super::view::{self, Ink, Row, Seg};
use super::{App, Lamp, Msg, NodeState, Suggestion};
use magi_backends::{Place, Reply};
use magi_council::engine::{self, Question, QuestionPlan, Responder};
use magi_council::seele;
use magi_mission::memory;

/// Terminal lines sent as context together with the question.
const CONTEXT_LINES: usize = 40;

impl App {
    pub(super) fn ask(&mut self, question: String) {
        if question.is_empty() {
            return;
        }
        if magi_router::looks_like_work(&question) {
            let tip = "  tip: to have code written and reviewed by different nodes, use :m <request>";
            self.screen.push(Row::one(tip, Ink::Muted).note());
        }
        let context = self.context();
        let (known, wishes) = memory::for_question(&question, &self.session.cwd, &self.cfg.memory);
        if !known.names.is_empty() {
            let names = magi_text::one_line(&known.names.join(", "), 120);
            self.screen.log(vec![Seg::new("notes ", Ink::Soft), Seg::new(names, Ink::Muted)]);
        }
        let asked = Question { text: &question, context: &context, facts: &known.facts, wishes: &wishes };
        let plan = engine::plan_question(&asked, &self.nodes, &self.supervisor.seele, self.cfg.complexity_threshold);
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

    /// Folder, branch, last exit code and last lines of the terminal.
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

    /// Says, in the transcript and in the log, where the question goes and why.
    fn announce(&mut self, plan: &QuestionPlan) {
        match plan.responder {
            Responder::Seele => {
                let why = plan.local_reason.clone().unwrap_or_default();
                let label = self.supervisor.seele.label();
                self.screen.push(
                    Row::new(vec![
                        Seg::new("◆ ROUTER ", Ink::Muted),
                        Seg::new(format!("{why} → "), Ink::Muted),
                        Seg::new("SEELE", Ink::Seele).bold(),
                        Seg::new(format!(" ({label} · local, nothing leaves this machine)"), Ink::Muted),
                    ])
                    .note(),
                );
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
                    .note()
                    .right(Seg::new(format!("complexity {:.2}", plan.complexity), Ink::Muted)),
                );
            }
        }
        let who = plan.responder;
        self.screen.log(vec![Seg::new("? → ", Ink::Soft), Seg::new(who.name(), Ink::Who(who))]);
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
        self.render_answer(by, &body, magi_text::plain(&reply.text));
        if reply.output_tokens > 0 {
            self.screen.push(Row::one(reply.tokens().label(), Ink::Muted).gutter(Ink::Who(by)).note());
        }
        let found = engine::suggestion(&body);
        // The council's answers go through SEELE's rules; its own do not.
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

    /// The answer line by line, with the speaker's colour on the left edge. The first row
    /// keeps the text as it was written, to copy it.
    fn render_answer(&mut self, by: Responder, body: &str, source: String) {
        let mut in_code = false;
        let mut source = Some(source.trim().to_string());
        for raw in body.lines() {
            if raw.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let row =
                if in_code { Row::new(vec![Seg::new(format!(" {raw} "), Ink::Code)]) } else { view::markdown(raw) };
            let row = row.gutter(Ink::Who(by));
            self.screen.push(match source.take() {
                Some(text) => row.source(text),
                None => row,
            });
        }
    }
}
