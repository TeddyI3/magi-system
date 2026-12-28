//! The decisions shared by the TUI and the commands without a TUI (`--ask`,
//! `--vote`): how the council is assembled, who gets a question, what is redacted,
//! how a vote is concluded and when a command may run by itself.
//! No terminal and no threads: only logic, easy to test.

use crate::seele::{self, Alarm, Ruling, Seele};
use crate::{Node, NodeId, Outcome, Vote};
use anyhow::Result;
use magi_backends::{Place, Probe, Reply, resolve};
use magi_config::{Config, NodeConfig, Trigger};
use magi_router::{self as router, Risk};
use std::path::Path;
use std::time::Duration;

/// The three nodes and SEELE, as the configuration describes them on this machine.
pub fn assemble(cfg: &Config, probe: &Probe) -> ([Node; 3], Seele) {
    let timeout = Duration::from_secs(cfg.timeout_secs);
    let isolate = cfg.security.isolate_cli;
    let make = |id: NodeId, nc: &NodeConfig| Node {
        id,
        backend: resolve(&cfg.expand(&nc.backends), &cfg.commands, probe),
        effort: nc.effort.clone(),
        timeout,
        isolate,
    };
    let nodes = [
        make(NodeId::Melchior, &cfg.nodes.melchior),
        make(NodeId::Balthasar, &cfg.nodes.balthasar),
        make(NodeId::Casper, &cfg.nodes.casper),
    ];
    let seele_backend = resolve(&cfg.seele_backends(), &cfg.commands, probe);
    let effort = cfg.watch_effort(&seele_backend, &cfg.seele.effort);
    (nodes, Seele { effort, ..Seele::new(&cfg.seele, seele_backend, timeout, isolate) })
}

// ── questions ───────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Responder {
    Node(NodeId),
    Seele,
}

impl Responder {
    pub fn name(self) -> &'static str {
        match self {
            Responder::Node(id) => id.name(),
            Responder::Seele => "SEELE",
        }
    }
}

/// A question, and what goes along with it.
#[derive(Debug, Clone, Copy, Default)]
pub struct Question<'a> {
    pub text: &'a str,
    /// The terminal: untrusted, and it may hold secrets.
    pub context: &'a str,
    /// What is remembered of the project: untrusted too, but its secrets are gone already.
    pub facts: &'a str,
    /// What the user wants from every answer, in their own words. Its secrets are gone already.
    pub wishes: &'a str,
}

/// How to treat a question: who answers and what they are sent.
#[derive(Debug, Clone)]
pub struct QuestionPlan {
    pub responder: Responder,
    pub complexity: f32,
    pub question: String,
    /// The terminal, and what is remembered.
    pub context: String,
    pub wishes: String,
    /// Secrets redacted before sending the question to the cloud.
    pub redacted: usize,
    /// Why SEELE answers locally (secrets), if that is the case.
    pub local_reason: Option<String>,
}

pub fn plan_question(q: &Question, nodes: &[Node; 3], seele: &Seele, threshold: f32) -> QuestionPlan {
    let complexity = router::complexity(q.text);
    let along = |context: String| if q.facts.is_empty() { context } else { format!("{context}\n{}", q.facts) };
    let target = if complexity >= threshold { NodeId::Melchior } else { NodeId::Casper };
    let cloud = nodes[target.index()].backend.place() == Place::Cloud;
    let secrets = router::redact(&format!("{}\n{}", q.text, q.context)).1;
    let local_reason = if secrets > 0 && seele.armed(Trigger::Secrets) {
        Some(format!("{secrets} secrets in the question"))
    } else {
        None
    };
    if local_reason.is_some() && seele.is_local() {
        // Data that must not leave: SEELE answers, on this machine, with nothing redacted.
        return QuestionPlan {
            responder: Responder::Seele,
            complexity,
            question: q.text.into(),
            context: along(q.context.into()),
            wishes: q.wishes.into(),
            redacted: 0,
            local_reason,
        };
    }
    let hide = |s: &str| if cloud { router::redact(s) } else { (s.to_string(), 0) };
    let ((question, a), (context, b)) = (hide(q.text), hide(q.context));
    QuestionPlan {
        responder: Responder::Node(target),
        complexity,
        question,
        context: along(context),
        wishes: q.wishes.into(),
        redacted: a + b,
        local_reason: None,
    }
}

/// Carries out the planned question. Blocking: the TUI calls it from a thread.
pub fn answer(plan: &QuestionPlan, nodes: &[Node; 3], seele: &Seele, cwd: &Path) -> Result<Reply> {
    match plan.responder {
        Responder::Node(id) => crate::ask(&nodes[id.index()], &plan.question, &plan.context, &plan.wishes, cwd),
        Responder::Seele => seele::answer(seele, &plan.question, &plan.context, &plan.wishes, cwd),
    }
}

/// The first non-empty code block of an answer: the command that Tab inserts.
pub fn suggestion(text: &str) -> Option<String> {
    let mut in_code = false;
    let mut code = String::new();
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            if in_code && !code.trim().is_empty() {
                return Some(code.trim().to_string());
            }
            in_code = !in_code;
            code.clear();
            continue;
        }
        if in_code {
            if !code.is_empty() {
                code.push('\n');
            }
            code.push_str(line);
        }
    }
    None
}

// ── votes ─────────────────────────────────────────────────────────────

/// How a vote ends, before SEELE has its say.
#[derive(Debug, Clone)]
pub struct Conclusion {
    pub outcome: Outcome,
    /// The safer proposal: among the nodes' ones, preferably one the router does not judge risky.
    pub safer: Option<String>,
    pub alarms: Vec<Alarm>,
}

impl Conclusion {
    /// Must SEELE be woken? An outcome already blocked does not need it: it can only stop things.
    pub fn needs_review(&self) -> bool {
        !self.alarms.is_empty() && self.outcome != Outcome::Blocked
    }
}

pub fn conclude(votes: &[Vote], risk: &Risk, seele: &Seele) -> Conclusion {
    let outcome = crate::decide(votes, risk.class);
    let proposals: Vec<&String> = votes.iter().filter_map(|v| v.safer.as_ref()).collect();
    let safer = proposals.iter().find(|p| router::assess(p).is_none()).or(proposals.first()).map(|s| s.to_string());
    let alarms = seele::council_alarms(seele, risk, votes, outcome);
    Conclusion { outcome, safer, alarms }
}

/// A command runs by itself only if the council approves and SEELE, if asked, does not object.
pub fn runs_automatically(outcome: Outcome, ruling: Option<&Ruling>) -> bool {
    outcome == Outcome::Approved && ruling.is_none_or(|r| !r.is_veto())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Verdict;
    use magi_backends::Backend;
    use magi_backends::CommandSpec;
    use magi_config::SeeleConfig;

    fn node(id: NodeId, backend: Backend) -> Node {
        Node { id, backend, effort: "low".into(), timeout: Duration::from_secs(1), isolate: true }
    }

    fn cloud_council() -> [Node; 3] {
        NodeId::ALL.map(|id| node(id, Backend::Claude { model: None, caged: false }))
    }

    fn seele_with(backend: Backend) -> Seele {
        Seele::new(&SeeleConfig::default(), backend, Duration::from_secs(1), true)
    }

    fn local() -> Backend {
        Backend::Cmd {
            name: "llama".into(),
            spec: CommandSpec { argv: vec!["llama".into()], stdin: true, local: true },
        }
    }

    #[test]
    fn simple_and_hard_questions_go_to_different_nodes() {
        let s = seele_with(Backend::Mock);
        let plan = |text| plan_question(&Question { text, ..Default::default() }, &cloud_council(), &s, 0.6);
        let (easy, hard) = (plan("command to see the date"), plan("why does the build fail?"));
        assert_eq!(easy.responder, Responder::Node(NodeId::Casper));
        assert_eq!(hard.responder, Responder::Node(NodeId::Melchior));
    }

    #[test]
    fn secrets_stay_home_when_seele_is_local() {
        let q = "why does it fail? GITHUB_TOKEN=ghp_0123456789abcdefABCDEF";
        let ask = |text, facts| {
            let q = Question { text, context: "$ make", facts, wishes: "be short" };
            plan_question(&q, &cloud_council(), &seele_with(local()), 0.6)
        };
        let plan = ask(q, "");
        assert_eq!(plan.responder, Responder::Seele);
        assert!(plan.question.contains("ghp_0123"), "locally nothing is redacted");
        // A note that is about a token would keep every question here.
        let plan = ask("why does it fail?", "The token lasts an hour: refresh it.");
        assert!(matches!(plan.responder, Responder::Node(_)) && plan.redacted == 0);
        assert_eq!(plan.context, "$ make\nThe token lasts an hour: refresh it.");
        assert_eq!(plan.wishes, "be short");
    }

    #[test]
    fn secrets_are_redacted_when_only_the_cloud_is_there() {
        let q = "why does it fail? GITHUB_TOKEN=ghp_0123456789abcdefABCDEF";
        let ctx = "export AWS_SECRET_ACCESS_KEY=abc";
        let claude = Backend::Claude { model: None, caged: false };
        let q = Question { text: q, context: ctx, ..Default::default() };
        let plan = plan_question(&q, &cloud_council(), &seele_with(claude), 0.6);
        assert!(matches!(plan.responder, Responder::Node(_)));
        assert_eq!(plan.redacted, 2);
        assert!(!plan.question.contains("ghp_0123") && !plan.context.contains("abc"));
    }

    #[test]
    fn first_code_block_is_the_suggestion() {
        assert_eq!(suggestion("use:\n```sh\ndf -h\n```\nor\n```\ndu -sh\n```").as_deref(), Some("df -h"));
        assert_eq!(suggestion("```\n\n```\n```sh\nls\n```").as_deref(), Some("ls"), "empty blocks skipped");
        assert_eq!(suggestion("no code"), None);
    }

    #[test]
    fn safer_proposals_prefer_harmless_ones() {
        let s = seele_with(Backend::Mock);
        let risk = router::assess("rm -rf ./dist").unwrap();
        let v =
            |verdict, safer: &str| Vote { verdict, reason: String::new(), safer: Some(safer.into()), confidence: 1.0 };
        let votes =
            [v(Verdict::Approve, "rm -rf -- ./dist"), v(Verdict::Deny, "gio trash ./dist"), v(Verdict::Approve, "")];
        let c = conclude(&votes, &risk, &s);
        assert_eq!(c.outcome, Outcome::Approved);
        assert_eq!(c.safer.as_deref(), Some("gio trash ./dist"));
        assert!(c.needs_review(), "approved, with a split vote");
    }

    #[test]
    fn only_an_unvetoed_approval_runs_by_itself() {
        let pass = Ruling::Pass(String::new());
        let veto = Ruling::Veto(String::new());
        assert!(runs_automatically(Outcome::Approved, None));
        assert!(runs_automatically(Outcome::Approved, Some(&pass)));
        assert!(!runs_automatically(Outcome::Approved, Some(&veto)));
        assert!(!runs_automatically(Outcome::Conditional, Some(&pass)), "SEELE never approves");
    }
}
