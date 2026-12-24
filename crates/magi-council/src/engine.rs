//! The decisions shared by the TUI and the commands without a TUI (`--vote`): how the
//! council is assembled, which command an answer suggests, how a vote is concluded and
//! when a command may run by itself.
//! No terminal and no threads: only logic, easy to test.

use crate::seele::{self, Alarm, Ruling, Seele};
use crate::{Node, NodeId, Outcome, Vote};
use magi_backends::{Probe, resolve};
use magi_config::{Config, NodeConfig};
use magi_router::{self as router, Risk};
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

/// Who answers a question.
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
    use magi_config::SeeleConfig;

    fn seele_with(backend: Backend) -> Seele {
        Seele::new(&SeeleConfig::default(), backend, Duration::from_secs(1), true)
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
