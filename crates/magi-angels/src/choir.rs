//! What is known about the archangels before any mission: who assigns them, and which
//! nodes play some of them with another model of the same CLI (a quick one to explore,
//! for example). Decided once, when the CLIs on this machine have been found.

use crate::casting;
use crate::{Agent, Angel, Difficulty};
use magi_backends::{Backend, Probe, resolve};
use magi_config::{AngelModel, Config, Seat};
use magi_council::{Node, NodeId};
use std::collections::BTreeMap;
use std::time::Duration;

/// The longest wait for a scout: a mission can do without one, it must not hang on it.
const SCOUT_SECS: u64 = 240;

/// How many times longer the others wait for whoever writes. Cut halfway, all of its work is
/// lost; and a large one, at high effort, does not fit in the time of a review.
const WRITER_WAIT: u64 = 3;

/// The model that reads the requests. `mock` means: no model, their words alone.
#[derive(Debug, Clone)]
pub struct Metatron {
    pub backend: Backend,
    pub effort: String,
    pub timeout: Duration,
}

impl Metatron {
    pub fn label(&self) -> String {
        if self.backend.is_mock() { "words only".into() } else { self.backend.label() }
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
    pub metatron: Metatron,
    tunings: [BTreeMap<Angel, Tuning>; 3],
}

impl Choir {
    /// Without models: the highest skill wins. For the demo and the tests.
    pub fn demo() -> Choir {
        let metatron = Metatron { backend: Backend::Mock, effort: "low".into(), timeout: Duration::from_secs(5) };
        Choir { metatron, tunings: Default::default() }
    }

    pub fn assemble(cfg: &Config, probe: &Probe, nodes: &[Node; 3]) -> Choir {
        let d = &cfg.metatron;
        let backend = if d.enabled { resolve(&cfg.metatron_backends(), &cfg.commands, probe) } else { Backend::Mock };
        let metatron = Metatron {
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
        Choir { metatron, tunings }
    }

    /// An archangel played by `node`, with the model, effort and time of a mission. The
    /// effort: the one the user set for this seat, else for all missions, else what the
    /// difficulty of the request deserves.
    pub fn agent(&self, angel: Angel, node: &Node, cfg: &Config, difficulty: Difficulty) -> Agent {
        let tuning = self.tunings[node.id.index()].get(&angel).cloned().unwrap_or_default();
        // Exploring is reading: a low effort is enough unless the user wants otherwise.
        let usual = match cfg.mission.effort.as_str() {
            // Reasoning long, a local model fills its context before it answers.
            "auto" if node.backend.writes_through_magi() => "medium",
            "auto" => difficulty.effort(angel),
            _ if angel == Angel::Uriel => "low",
            fixed => fixed,
        };
        let secs = cfg.mission.timeout_secs;
        let secs = match angel {
            Angel::Uriel => secs.min(SCOUT_SECS),
            a if a.writes() => secs.saturating_mul(WRITER_WAIT),
            _ => secs,
        };
        let node = Node {
            backend: tuning.backend.unwrap_or_else(|| node.backend.clone()),
            effort: tuning.effort.unwrap_or_else(|| usual.to_string()),
            timeout: Duration::from_secs(secs),
            ..node.clone()
        };
        Agent { angel, node, abroad: false }
    }

    /// A Uriel who looks things up on the web. It uses the node's own model, not the quick
    /// one the node may have for reading a project, and has the time of a mission: the whole
    /// answer rests on what it brings.
    pub fn abroad(&self, node: &Node, cfg: &Config, difficulty: Difficulty) -> Agent {
        let effort = match cfg.mission.effort.as_str() {
            "auto" => difficulty.effort(Angel::Gabriel),
            fixed => fixed,
        };
        let timeout = Duration::from_secs(cfg.mission.timeout_secs);
        let node = Node { effort: effort.to_string(), timeout, ..node.clone() };
        Agent { angel: Angel::Uriel, node, abroad: true }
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

    #[test]
    fn a_local_model_never_reasons_long_by_itself() {
        let (choir, mut cfg) = (Choir::demo(), Config::default());
        let local = node(NodeId::Casper, Backend::Ollama { model: "x".into() });
        let effort = |cfg: &Config| choir.agent(Angel::Michael, &local, cfg, Difficulty::Hard).node.effort;
        assert_eq!(effort(&cfg), "medium");
        cfg.mission.effort = "high".into();
        assert_eq!(effort(&cfg), "high", "unless the user wants it");
    }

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
        let probe =
            Probe { programs: ["claude", "codex"].map(String::from).to_vec(), cage: true, ..Default::default() };
        let usual = nodes(Backend::Claude { model: Some("opus".into()), caged: false });
        let choir = Choir::assemble(&cfg, &probe, &usual);
        let uriel = choir.agent(Angel::Uriel, &usual[0], &cfg, Difficulty::Easy);
        assert_eq!((uriel.node.backend.label().as_str(), uriel.node.effort.as_str()), ("claude haiku", "low"));
        assert_eq!(uriel.node.timeout, Duration::from_secs(240), "a mission does not hang on a scout");
        let michael = choir.agent(Angel::Michael, &usual[0], &cfg, Difficulty::Hard);
        assert_eq!((michael.node.backend.label().as_str(), michael.node.effort.as_str()), ("claude opus", "high"));
        let mut fixed = cfg.clone();
        fixed.mission.effort = "medium".into();
        let effort = |angel| choir.agent(angel, &usual[0], &fixed, Difficulty::Hard).node.effort;
        assert_eq!((effort(Angel::Michael).as_str(), effort(Angel::Uriel).as_str()), ("medium", "low"), "the user's");
        assert_eq!(michael.node.timeout, Duration::from_secs(2_700), "mission time, not council time");

        // MELCHIOR fell back on codex: the claude model set for Uriel no longer applies.
        let fallen = nodes(Backend::Codex { model: None });
        let choir = Choir::assemble(&cfg, &probe, &fallen);
        assert_eq!(choir.agent(Angel::Uriel, &fallen[0], &cfg, Difficulty::Medium).node.backend.label(), "codex");
    }
}
