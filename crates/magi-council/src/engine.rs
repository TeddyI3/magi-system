//! Le decisioni condivise fra la TUI e i comandi senza TUI (`--ask`, `--vote`):
//! come si assembla il consiglio, a chi va una domanda, cosa si oscura, come si
//! conclude una votazione e quando un comando può partire da solo.
//! Niente terminale e niente thread: solo logica, facile da provare.

use crate::seele::{self, Alarm, Ruling, Seele};
use crate::{Node, NodeId, Outcome, Vote};
use anyhow::Result;
use magi_backends::{Place, Probe, Reply, resolve};
use magi_config::{Config, NodeConfig, Trigger};
use magi_router::{self as router, Risk};
use std::path::Path;
use std::time::Duration;

/// I tre nodi e SEELE, come li descrive la configurazione su questa macchina.
pub fn assemble(cfg: &Config, probe: &Probe) -> ([Node; 3], Seele) {
    let timeout = Duration::from_secs(cfg.timeout_secs);
    let isolate = cfg.security.isolate_cli;
    let make = |id: NodeId, nc: &NodeConfig| Node {
        id,
        backend: resolve(&nc.backends, &cfg.commands, probe),
        effort: nc.effort.clone(),
        timeout,
        isolate,
    };
    let nodes = [
        make(NodeId::Melchior, &cfg.nodes.melchior),
        make(NodeId::Balthasar, &cfg.nodes.balthasar),
        make(NodeId::Casper, &cfg.nodes.casper),
    ];
    let seele_backend = resolve(&cfg.seele.backends, &cfg.commands, probe);
    (nodes, Seele::new(&cfg.seele, seele_backend, timeout, isolate))
}

// ── domande ───────────────────────────────────────────────────────────────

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

/// Come trattare una domanda: chi risponde e che cosa gli si manda.
#[derive(Debug, Clone)]
pub struct QuestionPlan {
    pub responder: Responder,
    pub complexity: f32,
    pub question: String,
    pub context: String,
    /// Segreti oscurati prima di mandare la domanda al cloud.
    pub redacted: usize,
    /// Perché risponde SEELE in locale (segreti o budget), se è così.
    pub local_reason: Option<String>,
    /// Budget superato e nessun modello locale: la domanda va comunque al cloud.
    pub over_budget: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub spent_usd: f64,
    pub limit_usd: f64,
}

pub fn plan_question(
    question: &str,
    context: &str,
    nodes: &[Node; 3],
    seele: &Seele,
    threshold: f32,
    budget: Budget,
) -> QuestionPlan {
    let complexity = router::complexity(question);
    let target = if complexity >= threshold { NodeId::Melchior } else { NodeId::Casper };
    let cloud = nodes[target.index()].backend.place() == Place::Cloud;
    let secrets = router::redact(&format!("{question}\n{context}")).1;
    let over_budget = cloud && budget.spent_usd >= budget.limit_usd;
    let local_reason = if secrets > 0 && seele.armed(Trigger::Secrets) {
        Some(format!("{secrets} segreti nella domanda"))
    } else if over_budget {
        Some("budget esaurito".to_string())
    } else {
        None
    };
    if local_reason.is_some() && seele.is_local() {
        // Dati che non devono uscire: risponde SEELE, sulla macchina, senza oscurare nulla.
        return QuestionPlan {
            responder: Responder::Seele,
            complexity,
            question: question.into(),
            context: context.into(),
            redacted: 0,
            local_reason,
            over_budget: false,
        };
    }
    let (question, context, redacted) = if cloud {
        let (q, a) = router::redact(question);
        let (c, b) = router::redact(context);
        (q, c, a + b)
    } else {
        (question.to_string(), context.to_string(), 0)
    };
    QuestionPlan {
        responder: Responder::Node(target),
        complexity,
        question,
        context,
        redacted,
        local_reason: None,
        over_budget,
    }
}

/// Esegue la domanda pianificata. Bloccante: la TUI la chiama da un thread.
pub fn answer(plan: &QuestionPlan, nodes: &[Node; 3], seele: &Seele, cwd: &Path) -> Result<Reply> {
    match plan.responder {
        Responder::Node(id) => crate::ask(&nodes[id.index()], &plan.question, &plan.context, cwd),
        Responder::Seele => seele::answer(seele, &plan.question, &plan.context, cwd),
    }
}

/// Il primo blocco di codice non vuoto di una risposta: il comando che Tab inserisce.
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

// ── votazioni ─────────────────────────────────────────────────────────────

/// Come si chiude una votazione, prima dell'eventuale parere di SEELE.
#[derive(Debug, Clone)]
pub struct Conclusion {
    pub outcome: Outcome,
    /// La proposta più sicura: tra quelle dei nodi, preferita una che il router non giudica rischiosa.
    pub safer: Option<String>,
    pub alarms: Vec<Alarm>,
}

impl Conclusion {
    /// SEELE va svegliato? Un esito già bloccato non ne ha bisogno: può solo fermare.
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

/// Un comando parte da solo solo se il consiglio approva e SEELE, se interpellato, non obietta.
pub fn runs_automatically(outcome: Outcome, ruling: Option<&Ruling>) -> bool {
    outcome == Outcome::Approved && ruling.is_none_or(|r| !r.is_veto())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Verdict;
    use magi_backends::{Backend, CommandSpec};
    use magi_config::SeeleConfig;

    fn node(id: NodeId, backend: Backend) -> Node {
        Node { id, backend, effort: "low".into(), timeout: Duration::from_secs(1), isolate: true }
    }

    fn cloud_council() -> [Node; 3] {
        NodeId::ALL.map(|id| node(id, Backend::Claude { model: None }))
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

    const NO_BUDGET_ISSUE: Budget = Budget { spent_usd: 0.0, limit_usd: 2.0 };

    #[test]
    fn simple_and_hard_questions_go_to_different_nodes() {
        let s = seele_with(Backend::Mock);
        let easy = plan_question("comando per vedere la data", "", &cloud_council(), &s, 0.6, NO_BUDGET_ISSUE);
        let hard = plan_question("perché fallisce il build?", "", &cloud_council(), &s, 0.6, NO_BUDGET_ISSUE);
        assert_eq!(easy.responder, Responder::Node(NodeId::Casper));
        assert_eq!(hard.responder, Responder::Node(NodeId::Melchior));
    }

    #[test]
    fn secrets_stay_home_when_seele_is_local() {
        let q = "perché non funziona? GITHUB_TOKEN=ghp_0123456789abcdefABCDEF";
        let plan = plan_question(q, "", &cloud_council(), &seele_with(local()), 0.6, NO_BUDGET_ISSUE);
        assert_eq!(plan.responder, Responder::Seele);
        assert!(plan.question.contains("ghp_0123"), "in locale nulla viene oscurato");
    }

    #[test]
    fn secrets_are_redacted_when_only_the_cloud_is_there() {
        let q = "perché non funziona? GITHUB_TOKEN=ghp_0123456789abcdefABCDEF";
        let ctx = "export AWS_SECRET_ACCESS_KEY=abc";
        let plan =
            plan_question(q, ctx, &cloud_council(), &seele_with(Backend::Claude { model: None }), 0.6, NO_BUDGET_ISSUE);
        assert!(matches!(plan.responder, Responder::Node(_)));
        assert_eq!(plan.redacted, 2);
        assert!(!plan.question.contains("ghp_0123") && !plan.context.contains("abc"));
    }

    #[test]
    fn over_budget_goes_local_or_warns() {
        let spent = Budget { spent_usd: 3.0, limit_usd: 2.0 };
        let plan = plan_question("ciao", "", &cloud_council(), &seele_with(local()), 0.6, spent);
        assert_eq!(plan.responder, Responder::Seele);
        let plan = plan_question("ciao", "", &cloud_council(), &seele_with(Backend::Mock), 0.6, spent);
        assert!(plan.over_budget);
    }

    #[test]
    fn first_code_block_is_the_suggestion() {
        assert_eq!(suggestion("usa:\n```sh\ndf -h\n```\noppure\n```\ndu -sh\n```").as_deref(), Some("df -h"));
        assert_eq!(suggestion("```\n\n```\n```sh\nls\n```").as_deref(), Some("ls"), "blocchi vuoti saltati");
        assert_eq!(suggestion("niente codice"), None);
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
        assert!(c.needs_review(), "approvato e voto diviso");
    }

    #[test]
    fn only_an_unvetoed_approval_runs_by_itself() {
        let pass = Ruling::Pass(String::new());
        let veto = Ruling::Veto(String::new());
        assert!(runs_automatically(Outcome::Approved, None));
        assert!(runs_automatically(Outcome::Approved, Some(&pass)));
        assert!(!runs_automatically(Outcome::Approved, Some(&veto)));
        assert!(!runs_automatically(Outcome::Conditional, Some(&pass)), "SEELE non approva mai");
    }
}
