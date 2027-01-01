//! The council of the three nodes: identity, votes and quorum.
//!
//! - `calls`: what the models are asked (their vote on a command)
//! - `mock`: the fixed replies when a node has no CLI

mod calls;
pub mod engine;
mod mock;
pub mod seele;

pub use calls::deliberate;
pub use mock::safer_version;

use magi_backends::{Backend, Workdir};
use magi_router::{Risk, RiskClass};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeId {
    Melchior,
    Balthasar,
    Casper,
}

impl NodeId {
    pub const ALL: [NodeId; 3] = [NodeId::Melchior, NodeId::Balthasar, NodeId::Casper];

    pub fn index(self) -> usize {
        self as usize
    }
    pub fn name(self) -> &'static str {
        match self {
            NodeId::Melchior => "MELCHIOR-1",
            NodeId::Balthasar => "BALTHASAR-2",
            NodeId::Casper => "CASPER-3",
        }
    }
    pub fn title(self) -> &'static str {
        match self {
            NodeId::Melchior => "MELCHIOR · 1",
            NodeId::Balthasar => "BALTHASAR · 2",
            NodeId::Casper => "CASPER · 3",
        }
    }
    pub fn role(self) -> &'static str {
        match self {
            NodeId::Melchior => "scientist",
            NodeId::Balthasar => "guardian",
            NodeId::Casper => "operator",
        }
    }
    /// Who the node is, in one sentence: the start of each of its system prompts.
    pub fn persona(self) -> &'static str {
        match self {
            NodeId::Melchior => {
                "You are MELCHIOR-1, the scientist of the MAGI system: you reason rigorously, plan, weigh costs and \
         benefits and keep the user's goal in sight."
            }
            NodeId::Balthasar => {
                "You are BALTHASAR-2, the mother and guardian of the MAGI system: you protect the user, their data, \
         their collaborators' work and their privacy. You are careful but not paranoid."
            }
            NodeId::Casper => {
                "You are CASPER-3, the practical intuition of the MAGI system: you know the shell well and always \
         look for the simplest, safest way to get the same result."
            }
        }
    }
}

#[derive(Clone, Debug)]
pub struct Node {
    pub id: NodeId,
    pub backend: Backend,
    pub effort: String,
    pub timeout: Duration,
    /// The CLIs run in an empty folder instead of the project.
    pub isolate: bool,
}

impl Node {
    pub fn workdir<'a>(&self, cwd: &'a Path) -> Workdir<'a> {
        if self.isolate { Workdir::Isolated } else { Workdir::Project(cwd) }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Approve,
    Deny,
    Conditional,
}

impl Verdict {
    pub fn kanji(self) -> &'static str {
        match self {
            Verdict::Approve => "承認",
            Verdict::Deny => "否決",
            Verdict::Conditional => "条件",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Approve => "APPROVES",
            Verdict::Deny => "DENIES",
            Verdict::Conditional => "CONDITIONAL",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Vote {
    pub verdict: Verdict,
    pub reason: String,
    pub safer: Option<String>,
    pub confidence: f32,
}

/// How the reason of a vote begins when its node did not answer.
const UNREACHABLE: &str = "node unreachable: ";

impl Vote {
    /// The vote of a node that did not answer: it never approves.
    pub fn unreachable(error: &str) -> Vote {
        Vote {
            verdict: Verdict::Conditional,
            reason: format!("{UNREACHABLE}{}", magi_text::one_line(error, 200)),
            safer: None,
            confidence: 0.0,
        }
    }

    /// Did a model give this vote?
    pub fn answered(&self) -> bool {
        !self.reason.starts_with(UNREACHABLE)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Approved,
    Blocked,
    Conditional,
}

pub fn decide(votes: &[Vote], class: RiskClass) -> Outcome {
    // Missing votes never lower the quorum.
    let n = NodeId::ALL.len();
    let yes = votes.iter().filter(|v| v.verdict == Verdict::Approve).count();
    let no = votes.iter().filter(|v| v.verdict == Verdict::Deny).count();
    match class {
        RiskClass::Irreversible if yes == n => Outcome::Approved,
        RiskClass::Irreversible if no > 0 => Outcome::Blocked,
        RiskClass::Destructive if yes * 2 > n => Outcome::Approved,
        RiskClass::Destructive if no * 2 > n => Outcome::Blocked,
        _ => Outcome::Conditional,
    }
}

/// The context every node receives when it votes on a command.
pub struct Case<'a> {
    pub cmd: &'a str,
    pub risk: &'a Risk,
    pub cwd: &'a str,
    pub git_status: &'a str,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(verdict: Verdict) -> Vote {
        Vote { verdict, reason: String::new(), safer: None, confidence: 1.0 }
    }

    #[test]
    fn quorum_rules() {
        use Verdict::*;
        let irr = RiskClass::Irreversible;
        let des = RiskClass::Destructive;
        assert_eq!(decide(&[], irr), Outcome::Conditional);
        assert_eq!(decide(&[v(Approve)], des), Outcome::Conditional);
        assert_eq!(decide(&[v(Approve), v(Approve)], irr), Outcome::Conditional);
        assert_eq!(decide(&[v(Approve), v(Approve), v(Approve)], irr), Outcome::Approved);
        assert_eq!(decide(&[v(Approve), v(Approve), v(Conditional)], irr), Outcome::Conditional);
        assert_eq!(decide(&[v(Approve), v(Deny), v(Approve)], irr), Outcome::Blocked);
        assert_eq!(decide(&[v(Approve), v(Approve), v(Deny)], des), Outcome::Approved);
        assert_eq!(decide(&[v(Deny), v(Deny), v(Approve)], des), Outcome::Blocked);
    }

    #[test]
    fn unreachable_nodes_never_approve() {
        let u = Vote::unreachable("timeout");
        assert_eq!(u.verdict, Verdict::Conditional);
        assert!(!u.answered() && v(Verdict::Approve).answered());
        assert_eq!(
            decide(&[v(Verdict::Approve), v(Verdict::Approve), u], RiskClass::Irreversible),
            Outcome::Conditional
        );
    }
}
