//! Il consiglio dei tre nodi: identità, voti e quorum.
//!
//! - [`calls`]: le richieste ai modelli (voto su un comando, domanda libera)
//! - [`mock`]: le risposte deterministiche quando un nodo non ha una CLI

mod calls;
pub mod engine;
mod mock;
pub mod seele;

pub use calls::{ask, deliberate};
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
    /// Il nodo che la configurazione chiama per nome.
    pub fn named(name: magi_config::NodeName) -> NodeId {
        match name {
            magi_config::NodeName::Melchior => NodeId::Melchior,
            magi_config::NodeName::Balthasar => NodeId::Balthasar,
            magi_config::NodeName::Casper => NodeId::Casper,
        }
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
            NodeId::Melchior => "stratega",
            NodeId::Balthasar => "custode",
            NodeId::Casper => "esecutore",
        }
    }
    /// Chi è il nodo, in una frase: l'inizio di ogni suo prompt di sistema.
    pub fn persona(self) -> &'static str {
        match self {
            NodeId::Melchior => {
                "Sei MELCHIOR-1, lo scienziato del sistema MAGI: ragioni in modo rigoroso, pianifichi, \
                 valuti costi e benefici e guardi all'obiettivo dell'utente."
            }
            NodeId::Balthasar => {
                "Sei BALTHASAR-2, la madre e custode del sistema MAGI: proteggi l'utente, i suoi dati, \
                 il lavoro dei suoi collaboratori e la sua privacy. Sei prudente ma non paranoica."
            }
            NodeId::Casper => {
                "Sei CASPER-3, l'intuito pratico del sistema MAGI: conosci bene la shell e cerchi \
                 sempre il modo più semplice e sicuro per ottenere lo stesso risultato."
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
    /// Le CLI girano in una cartella vuota invece che nel progetto.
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
            Verdict::Approve => "APPROVA",
            Verdict::Deny => "NEGA",
            Verdict::Conditional => "CONDIZIONATO",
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

impl Vote {
    /// Il voto di un nodo che non ha risposto: non approva mai.
    pub fn unreachable(error: &str) -> Vote {
        Vote {
            verdict: Verdict::Conditional,
            reason: format!("nodo non raggiungibile: {}", magi_text::one_line(error, 200)),
            safer: None,
            confidence: 0.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Approved,
    Blocked,
    Conditional,
}

pub fn decide(votes: &[Vote], class: RiskClass) -> Outcome {
    let n = votes.len();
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

/// Il contesto che ogni nodo riceve quando delibera su un comando.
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
        assert_eq!(
            decide(&[v(Verdict::Approve), v(Verdict::Approve), u], RiskClass::Irreversible),
            Outcome::Conditional
        );
    }
}
