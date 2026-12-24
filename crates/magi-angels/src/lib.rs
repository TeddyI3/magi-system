//! The archangels: the agents that carry out a mission. Each one is a trade, the same
//! for every model; a node of the council supplies the model behind it.
//!
//! - [`entrance`]: METATRON reads what a request wants at all: an answer, a program run, earlier
//!   work taken up again, or a mission;
//! - [`reading`]: METATRON reads the request of a mission: which unit it is for, how large, of which kind,
//!   how hard;
//! - [`effort`]: how long each archangel reasons, from how hard the request is;
//! - [`unit`] and [`kind`]: the units of the base, and the kinds of work of each;
//! - [`advantage`]: how well each node fits each archangel, and by how much the best wins;
//! - [`casting`]: the crew that comes out of the two, and how many agents are needed;
//! - [`recast`]: the same crew looked at again on the way, when a plan runs out or the work
//!   turns out to need a shell;
//! - [`choir`]: what is decided at startup: Metatron, and the models that a node
//!   uses for some of its archangels;
//! - [`host`]: the agents at work: several at once up to a cap, one writer at a time.
//!
//! What they are asked to do belongs to the mission (`magi-mission`).

pub mod advantage;
pub mod casting;
pub mod choir;
pub mod effort;
pub mod entrance;
pub mod host;
pub mod kind;
pub mod reading;
pub mod recast;
pub mod stand_in;
pub mod unit;

pub use advantage::{Analysis, Choice, Fit, Standing};
pub use casting::{Casting, answerer, cast, plans};
pub use choir::{Choir, Metatron};
pub use effort::Difficulty;
pub use entrance::{Entry, at_once, enter, sure};
pub use host::{AgentEvent, Desk, Host, Order};
pub use kind::{Kind, Web};
pub use magi_config::Angel;
pub use magi_router::{Course, Want};
pub use reading::{Reading, Request, Size};
pub use recast::{Move, Outlook};
pub use stand_in::StandIn;
pub use unit::Unit;

use magi_backends::Tools;
use magi_council::{Node, NodeId};

/// An archangel with the node that supplies its model.
#[derive(Debug, Clone)]
pub struct Agent {
    pub angel: Angel,
    /// The node, with the model, effort and time limit of this job.
    pub node: Node,
    /// A Uriel who goes on the web instead of into the project.
    pub abroad: bool,
}

impl Agent {
    pub fn id(&self) -> NodeId {
        self.node.id
    }

    /// `MICHAEL of MELCHIOR-1`
    pub fn name(&self) -> String {
        format!("{} of {}", self.angel.name(), self.node.id.name())
    }

    /// `MICHAEL of MELCHIOR-1 (claude opus)`
    pub fn full_name(&self) -> String {
        format!("{} ({})", self.name(), self.node.backend.label())
    }

    pub fn is_mock(&self) -> bool {
        self.node.backend.is_mock()
    }

    /// What it may do with the files of the copy; whoever goes on the web does not see them.
    pub fn tools(&self) -> Tools {
        match self.angel.writes() {
            true => Tools::Edit,
            false if self.abroad => Tools::Web,
            false => Tools::Read,
        }
    }
}

/// Who an archangel is, in one sentence: the start of its system prompt.
pub fn persona(angel: Angel) -> &'static str {
    match angel {
        Angel::Uriel => {
            "You are URIEL, the archangel of MAGI who brings light: you read a project and report what matters, \
             precisely and without opinions."
        }
        Angel::Gabriel => {
            "You are GABRIEL, the messenger archangel of MAGI: you turn a request into a clear plan that others \
             can carry out."
        }
        Angel::Michael => {
            "You are MICHAEL, the archangel of MAGI who leads the work: you write focused, correct code in the \
             style of the project."
        }
        Angel::Raphael => {
            "You are RAPHAEL, the healing archangel of MAGI: you repair what is broken with the smallest change \
             that truly solves it."
        }
        Angel::Remiel => {
            "You are REMIEL, the archangel of MAGI who watches over what comes back to life: you prove with tests \
             whether the code works."
        }
        Angel::Raguel => {
            "You are RAGUEL, the archangel of MAGI who keeps the others just: you judge their work independently \
             and fairly."
        }
    }
}

/// The agents of a mission.
#[derive(Debug, Clone)]
pub struct Crew {
    /// The scouts. Empty when the request needs no exploration.
    pub uriel: Vec<Agent>,
    /// The Uriels who look things up on the web, for a request whose answer is out there.
    pub abroad: Vec<Agent>,
    /// `None` when the request is small enough to go straight to the code.
    pub gabriel: Option<Agent>,
    /// `None` when nothing is written: a test, an audit.
    pub michael: Option<Agent>,
    pub raphael: Option<Agent>,
    /// `None` when the request is small, or tests are switched off. Leads a test.
    pub remiel: Option<Agent>,
    /// The reviewers, or the auditors. Empty only for a small test.
    pub raguel: Vec<Agent>,
    pub rounds: u8,
    /// Parts into which the plan may be split, at most.
    pub parts: u8,
}

impl Crew {
    pub(crate) fn empty() -> Crew {
        Crew {
            uriel: Vec::new(),
            abroad: Vec::new(),
            gabriel: None,
            michael: None,
            raphael: None,
            remiel: None,
            raguel: Vec::new(),
            rounds: 1,
            parts: 1,
        }
    }

    /// Everybody, in the order in which they work.
    pub fn all(&self) -> impl Iterator<Item = &Agent> {
        self.uriel
            .iter()
            .chain(&self.abroad)
            .chain(&self.gabriel)
            .chain(&self.michael)
            .chain(&self.raphael)
            .chain(&self.remiel)
            .chain(&self.raguel)
    }

    /// Who does the work the others judge: Michael, or Remiel when nothing is written.
    pub fn lead(&self) -> Option<&Agent> {
        self.michael.as_ref().or(self.remiel.as_ref())
    }

    /// The archangels that a node supplies.
    pub fn angels_of(&self, id: NodeId) -> Vec<Angel> {
        let mut out: Vec<Angel> = self.all().filter(|a| a.id() == id).map(|a| a.angel).collect();
        out.dedup();
        out
    }

    /// Every reviewer is of the family of whoever did the work: the cross-check is worth less.
    pub fn same_family(&self) -> bool {
        let Some(lead) = self.lead().filter(|l| !l.is_mock() && !self.raguel.is_empty()) else { return false };
        let family = lead.node.backend.family();
        self.raguel.iter().all(|r| r.node.backend.family() == family)
    }
}
