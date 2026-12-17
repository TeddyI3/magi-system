//! What is known about the archangels before any mission: who assigns them, and which
//! nodes play some of them with another model of the same CLI (a quick one to explore,
//! for example). Decided once, when the CLIs on this machine have been found.

use crate::casting;
use crate::{Agent, Angel};
use magi_backends::{Backend, Probe, resolve};
use magi_config::{AngelModel, Config, Seat};
use magi_council::{Node, NodeId};
use std::collections::BTreeMap;
use std::time::Duration;

/// The longest wait for a scout: a mission can do without one, it must not hang on it.
const SCOUT_SECS: u64 = 240;

/// The model that assigns the archangels. `mock` means: no model, highest skill wins.
#[derive(Debug, Clone)]
pub struct Dispatcher {
    pub backend: Backend,
    pub effort: String,
    pub timeout: Duration,
}

impl Dispatcher {
    pub fn label(&self) -> String {
        if self.backend.is_mock() { "skill table".into() } else { self.backend.label() }
    }
}

/// How a node plays one archangel.
#[derive(Debug, Clone, Default)]
struct Tuning {
    backend: Option<Backend>,
    effort: Option<String>,
}

#[derive(Debug, Clone)]
pub struct Choir {
    pub dispatcher: Dispatcher,
    tunings: [BTreeMap<Angel, Tuning>; 3],
}

impl Choir {
    /// Without models: the highest skill wins. For the demo and the tests.
    pub fn demo() -> Choir {
        let dispatcher = Dispatcher { backend: Backend::Mock, effort: "low".into(), timeout: Duration::from_secs(5) };
        Choir { dispatcher, tunings: Default::default() }
    }

    pub fn assemble(cfg: &Config, probe: &Probe, nodes: &[Node; 3]) -> Choir {
        let d = &cfg.dispatcher;
        let backend = if d.enabled { resolve(&cfg.expand(&d.backends), &cfg.commands, probe) } else { Backend::Mock };
        let dispatcher = Dispatcher {
            effort: cfg.watch_effort(&backend, &d.effort),
            backend,
            timeout: Duration::from_secs(d.timeout_secs),
        };
        let tune = |node: &Node, models: &BTreeMap<Angel, AngelModel>| {
            let one = |m: &AngelModel| Tuning {
                // Another CLI would be another node: here only the model changes.
                backend: m
                    .backend
                    .as_ref()
                    .map(|b| resolve(&cfg.expand(std::slice::from_ref(b)), &cfg.commands, probe))
                    .filter(|b| b.family() == node.backend.family()),
                effort: m.effort.clone(),
            };
            models.iter().map(|(angel, m)| (*angel, one(m))).collect()
        };
        let [melchior, balthasar, casper] = nodes;
        let tunings = [
            tune(melchior, &cfg.nodes.melchior.angels),
            tune(balthasar, &cfg.nodes.balthasar.angels),
            tune(casper, &cfg.nodes.casper.angels),
        ];
        Choir { dispatcher, tunings }
    }

    /// An archangel played by `node`, with the model, effort and time of a mission.
    pub fn agent(&self, angel: Angel, node: &Node, cfg: &Config) -> Agent {
        let tuning = self.tunings[node.id.index()].get(&angel).cloned().unwrap_or_default();
        // Exploring is reading: a low effort is enough unless the user wants otherwise.
        let usual = if angel == Angel::Uriel { "low" } else { &cfg.mission.effort };
        let secs = cfg.mission.timeout_secs;
        let secs = if angel == Angel::Uriel { secs.min(SCOUT_SECS) } else { secs };
        let node = Node {
            backend: tuning.backend.unwrap_or_else(|| node.backend.clone()),
            effort: tuning.effort.unwrap_or_else(|| usual.to_string()),
            timeout: Duration::from_secs(secs),
            ..node.clone()
        };
        Agent { angel, node }
    }

    /// Who would supply each archangel on a large request if the skills alone decided,
    /// and whether the seat is fixed. The error says why no mission is possible.
    pub fn roster(&self, nodes: &[Node; 3], cfg: &Config) -> Result<Vec<(Agent, bool)>, String> {
        let crew = casting::by_skill(nodes, cfg, self)?;
        Ok(crew.all().map(|a| (a.clone(), cfg.angels.seat(a.angel) != Seat::Auto)).collect())
    }
}

/// The node a fixed seat names.
pub(crate) fn seat(s: Seat) -> Option<NodeId> {
    match s {
        Seat::Auto => None,
        Seat::Melchior => Some(NodeId::Melchior),
        Seat::Balthasar => Some(NodeId::Balthasar),
        Seat::Casper => Some(NodeId::Casper),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: NodeId, backend: Backend) -> Node {
        Node { id, backend, effort: "medium".into(), timeout: Duration::from_secs(1), isolate: true }
    }

    fn nodes(melchior: Backend) -> [Node; 3] {
        [
            node(NodeId::Melchior, melchior),
            node(NodeId::Balthasar, Backend::Codex { model: None }),
            node(NodeId::Casper, Backend::Mock),
        ]
    }

    #[test]
    fn a_node_can_play_an_archangel_with_another_model_of_its_cli() {
        let cfg = Config::default();
        let probe = Probe { programs: ["claude", "codex"].map(String::from).to_vec(), ollama_models: None, cage: true };
        let usual = nodes(Backend::Claude { model: Some("opus".into()) });
        let choir = Choir::assemble(&cfg, &probe, &usual);
        let uriel = choir.agent(Angel::Uriel, &usual[0], &cfg);
        assert_eq!((uriel.node.backend.label().as_str(), uriel.node.effort.as_str()), ("claude haiku", "low"));
        assert_eq!(uriel.node.timeout, Duration::from_secs(240), "a mission does not hang on a scout");
        let michael = choir.agent(Angel::Michael, &usual[0], &cfg);
        assert_eq!(michael.node.backend.label(), "claude opus");
        assert_eq!(michael.node.timeout, Duration::from_secs(900), "mission time, not council time");

        // MELCHIOR fell back on codex: the claude model set for Uriel no longer applies.
        let fallen = nodes(Backend::Codex { model: None });
        let choir = Choir::assemble(&cfg, &probe, &fallen);
        assert_eq!(choir.agent(Angel::Uriel, &fallen[0], &cfg).node.backend.label(), "codex");
    }
}
