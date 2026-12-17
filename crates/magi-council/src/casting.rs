//! Who does what in a mission: the best planner plans, the best coder writes,
//! the best reviewer supervises.
//!
//! The dispatcher (meant to be the local model) reads the request and picks a
//! node for each role, knowing what every model is good at (`[skills]`). Its
//! pick is a proposal: the rules here have the last word, and without a
//! dispatcher the highest skill wins.
//!
//! - only a CLI that stays inside the working copy may write;
//! - the reviewer comes from another family than the writer, when there is one:
//!   a model is too lenient with code of its own kind;
//! - a seat fixed by the user in `[mission]` is never reassigned.

use crate::{Node, NodeId};
use anyhow::Result;
use magi_backends::{Backend, Call, Place, Tools, Workdir};
use magi_config::{Config, Seat, Skill};
use magi_router as router;
use magi_text as text;
use magi_text::fence::{self, Fence};
use serde_json::{Value, json};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Plan,
    Write,
    Review,
}

impl Role {
    pub const ALL: [Role; 3] = [Role::Plan, Role::Write, Role::Review];

    pub fn name(self) -> &'static str {
        match self {
            Role::Plan => "planner",
            Role::Write => "writer",
            Role::Review => "reviewer",
        }
    }

    fn score(self, s: &Skill) -> u8 {
        match self {
            Role::Plan => s.plan,
            Role::Write => s.code,
            Role::Review => s.review,
        }
    }
}

/// The model that assigns the roles. `mock` means: no model, highest skill wins.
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

/// The people of a mission.
#[derive(Debug, Clone)]
pub struct Crew {
    /// `None` when the request is small enough to go straight to the code.
    pub planner: Option<Node>,
    pub writer: Node,
    pub reviewer: Node,
    pub rounds: u8,
}

impl Crew {
    /// Writer and reviewer of the same family: the cross-check is worth less.
    pub fn same_family(&self) -> bool {
        !self.writer.backend.is_mock() && self.writer.backend.family() == self.reviewer.backend.family()
    }
}

/// A crew and how it was chosen.
#[derive(Debug, Clone)]
pub struct Casting {
    pub crew: Crew,
    /// Who chose: the dispatcher's model, or the skill table.
    pub by: String,
    pub reason: String,
    /// Where the dispatcher was called, to count the call.
    pub place: Option<Place>,
}

/// What the dispatcher proposed, not yet checked.
#[derive(Debug, Clone, Default, PartialEq)]
struct Proposal {
    planner: Option<NodeId>,
    writer: Option<NodeId>,
    reviewer: Option<NodeId>,
    needs_plan: Option<bool>,
    reason: String,
}

fn may_write(n: &Node) -> bool {
    n.backend.can_edit() || n.backend.is_mock()
}

fn seat(s: Seat) -> Option<NodeId> {
    match s {
        Seat::Auto => None,
        Seat::Melchior => Some(NodeId::Melchior),
        Seat::Balthasar => Some(NodeId::Balthasar),
        Seat::Casper => Some(NodeId::Casper),
    }
}

fn skill(cfg: &Config, n: &Node) -> Skill {
    if n.backend.is_mock() { Skill::default() } else { cfg.skill(&n.backend.key(), n.backend.family()) }
}

/// The best node for a role among those that pass `keep`. Ties go to the first node.
fn best<'a>(cfg: &Config, nodes: &'a [Node; 3], role: Role, keep: impl Fn(&Node) -> bool) -> Option<&'a Node> {
    let mut top: Option<(&Node, u8)> = None;
    for n in nodes.iter().filter(|n| keep(n)) {
        let score = role.score(&skill(cfg, n));
        if top.is_none_or(|(_, s)| score > s) {
            top = Some((n, score));
        }
    }
    top.map(|(n, _)| n)
}

/// Chooses the crew for a request. `project` describes the files (by extension).
pub fn cast(
    request: &str,
    project: &str,
    nodes: &[Node; 3],
    cfg: &Config,
    dispatcher: &Dispatcher,
    cancel: &AtomicBool,
) -> Result<Casting, String> {
    if !nodes.iter().any(may_write) {
        return Err(
            "no node can write: at least one needs claude or codex, the CLIs that stay in the working copy".into()
        );
    }
    let m = &cfg.mission;
    let all_fixed = [m.planner, m.writer, m.reviewer].iter().all(|s| *s != Seat::Auto);
    let (proposal, by, place) = if all_fixed {
        (Proposal { reason: "every seat is fixed in [mission]".into(), ..Default::default() }, "magi.toml".into(), None)
    } else if dispatcher.backend.is_mock() {
        (Proposal { reason: "highest skill for each role".into(), ..Default::default() }, dispatcher.label(), None)
    } else {
        match propose(request, project, nodes, cfg, dispatcher, cancel) {
            Ok(p) => (p, dispatcher.label(), Some(dispatcher.backend.place())),
            Err(e) => {
                let why = text::one_line(&format!("{e:#}"), 160);
                let reason = format!("the dispatcher did not answer ({why}): highest skill for each role");
                (Proposal { reason, ..Default::default() }, "skill table".into(), None)
            }
        }
    };
    let (crew, changes) = settle(&proposal, nodes, cfg)?;
    let mut reason = proposal.reason;
    for c in changes {
        reason.push_str(&format!(" · {c}"));
    }
    Ok(Casting { crew, by, reason, place })
}

/// Applies the rules to a proposal. Returns the crew and what had to be changed.
fn settle(p: &Proposal, nodes: &[Node; 3], cfg: &Config) -> Result<(Crew, Vec<String>), String> {
    let m = &cfg.mission;
    let node = |id: NodeId| &nodes[id.index()];
    let real = nodes.iter().any(|n| !n.backend.is_mock());
    // A node without a CLI never takes a seat that a real one can fill.
    let alive = |n: &Node| !real || !n.backend.is_mock();
    let mut changes = Vec::new();

    let writer = match seat(m.writer) {
        Some(id) if !may_write(node(id)) => {
            return Err(format!(
                "[mission] writer is {}, but {} cannot be kept inside the working copy: use \"auto\" or a node with claude or codex",
                id.name(),
                node(id).backend.label()
            ));
        }
        Some(id) => node(id),
        None => match p.writer.map(node).filter(|n| may_write(n) && alive(n)) {
            Some(n) => n,
            None => {
                let n = best(cfg, nodes, Role::Write, |n| may_write(n) && alive(n)).ok_or("no node can write")?;
                if let Some(id) = p.writer {
                    changes.push(format!("{} cannot write, {} does", id.name(), n.id.name()));
                }
                n
            }
        },
    };

    let other_family = |n: &Node| n.backend.family() != writer.backend.family();
    let reviewer = match seat(m.reviewer) {
        Some(id) => node(id),
        None => match p.reviewer.map(node).filter(|n| alive(n) && n.id != writer.id && other_family(n)) {
            Some(n) => n,
            None => {
                let n = best(cfg, nodes, Role::Review, |n| alive(n) && n.id != writer.id && other_family(n))
                    .or_else(|| best(cfg, nodes, Role::Review, |n| alive(n) && n.id != writer.id))
                    .or_else(|| best(cfg, nodes, Role::Review, |n| n.id != writer.id))
                    .ok_or("no node can review")?;
                if let Some(id) = p.reviewer.filter(|id| *id != n.id) {
                    changes.push(format!(
                        "{} reviews instead of {}: another family than the writer",
                        n.id.name(),
                        id.name()
                    ));
                }
                n
            }
        },
    };

    let wants_plan = m.plan.unwrap_or(p.needs_plan.unwrap_or(true));
    let planner = wants_plan
        .then(|| match seat(m.planner) {
            Some(id) => Some(node(id)),
            None => p.planner.map(node).filter(|n| alive(n)).or_else(|| best(cfg, nodes, Role::Plan, alive)),
        })
        .flatten();

    let on_mission =
        |n: &Node| Node { effort: m.effort.clone(), timeout: Duration::from_secs(m.timeout_secs), ..n.clone() };
    let crew = Crew {
        planner: planner.map(on_mission),
        writer: on_mission(writer),
        reviewer: on_mission(reviewer),
        rounds: m.rounds(),
    };
    Ok((crew, changes))
}

fn schema() -> Value {
    let node = json!({"type": "string", "enum": ["MELCHIOR", "BALTHASAR", "CASPER"]});
    json!({
        "type": "object",
        "properties": {
            "planner": node, "writer": node, "reviewer": node,
            "needs_plan": {"type": "boolean"},
            "reason": {"type": "string"}
        },
        "required": ["planner", "writer", "reviewer", "needs_plan", "reason"],
        "additionalProperties": false
    })
}

/// The candidates as the dispatcher sees them.
fn candidates(nodes: &[Node; 3], cfg: &Config) -> String {
    nodes
        .iter()
        .filter(|n| !n.backend.is_mock())
        .map(|n| {
            let s = skill(cfg, n);
            format!(
                "- {}: {} · planning {}/10, coding {}/10, reviewing {}/10 · {} · good at: {}",
                short(n.id),
                n.backend.label(),
                s.plan,
                s.code,
                s.review,
                if may_write(n) { "may write" } else { "CANNOT write" },
                if s.good_at.is_empty() { "(not described)" } else { &s.good_at }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn short(id: NodeId) -> &'static str {
    id.name().split('-').next().unwrap_or_default()
}

fn propose(
    request: &str,
    project: &str,
    nodes: &[Node; 3],
    cfg: &Config,
    d: &Dispatcher,
    cancel: &AtomicBool,
) -> Result<Proposal> {
    let system = format!(
        "You are the dispatcher of MAGI, a shell that gives coding work to several models. Read the request and \
         give each role to the most competent candidate FOR THIS REQUEST:\n\
         - planner: designs the solution before any code is written;\n\
         - writer: writes the code (only candidates marked \"may write\");\n\
         - reviewer: supervises the result; it must belong to a different model family than the writer.\n\
         The scores are a general guide: what a candidate is good at counts more when it matches the request. The \
         same candidate may plan and write. needs_plan is false only for a small, obvious change. Do not carry out \
         the request. {}\n\
         Reply only with JSON: planner, writer, reviewer (MELCHIOR | BALTHASAR | CASPER), needs_plan (true | false), \
         reason (one short sentence in English that explains the choice).",
        fence::RULE
    );
    let shown = if d.backend.place() == Place::Cloud { router::redact(request).0 } else { request.to_string() };
    let user = format!(
        "Candidates:\n{}\n\nProject files: {project}\n\nRequest to assign:\n{}",
        candidates(nodes, cfg),
        Fence::new().wrap("request", &shown)
    );
    let schema = schema();
    let reply = d.backend.complete(&Call {
        system: &system,
        user: &user,
        effort: &d.effort,
        schema: Some(&schema),
        workdir: Workdir::Isolated,
        timeout: d.timeout,
        tools: Tools::None,
        cancel: Some(cancel),
    })?;
    parse(&reply.text)
}

fn parse(raw: &str) -> Result<Proposal> {
    let json = text::json_object(raw).ok_or_else(|| anyhow::anyhow!("no JSON in the reply"))?;
    let v: Value = serde_json::from_str(json)?;
    let node = |key: &str| {
        let name = v[key].as_str().unwrap_or("").to_uppercase();
        NodeId::ALL.into_iter().find(|id| !name.is_empty() && name.starts_with(short(*id)))
    };
    Ok(Proposal {
        planner: node("planner"),
        writer: node("writer"),
        reviewer: node("reviewer"),
        needs_plan: v["needs_plan"].as_bool(),
        reason: text::one_line(v["reason"].as_str().unwrap_or(""), 240),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeId::*;

    fn nodes(backends: [Backend; 3]) -> [Node; 3] {
        let mut b = backends.into_iter();
        NodeId::ALL.map(|id| Node {
            id,
            backend: b.next().unwrap(),
            effort: "low".into(),
            timeout: Duration::from_secs(1),
            isolate: true,
        })
    }

    fn usual() -> [Node; 3] {
        nodes([
            Backend::Claude { model: Some("opus".into()) },
            Backend::Codex { model: None },
            Backend::Agy { model: None },
        ])
    }

    fn ids(c: &Crew) -> (Option<NodeId>, NodeId, NodeId) {
        (c.planner.as_ref().map(|n| n.id), c.writer.id, c.reviewer.id)
    }

    #[test]
    fn the_dispatcher_is_followed_when_the_rules_allow_it() {
        let p = Proposal {
            planner: Some(Casper),
            writer: Some(Balthasar),
            reviewer: Some(Melchior),
            needs_plan: Some(true),
            reason: String::new(),
        };
        let (crew, changes) = settle(&p, &usual(), &Config::default()).unwrap();
        assert_eq!(ids(&crew), (Some(Casper), Balthasar, Melchior));
        assert!(changes.is_empty());
        assert_eq!(crew.writer.timeout, Duration::from_secs(900), "mission time, not council time");
    }

    #[test]
    fn rules_beat_the_dispatcher() {
        // agy cannot write; a claude reviewer for claude code is not a cross-check.
        let p = Proposal { writer: Some(Casper), reviewer: Some(Melchior), ..Default::default() };
        let (crew, changes) = settle(&p, &usual(), &Config::default()).unwrap();
        assert!(may_write(&crew.writer) && !crew.same_family());
        assert_eq!(changes.len(), 2, "{changes:?}");
    }

    #[test]
    fn without_a_dispatcher_the_highest_skill_wins() {
        let mut cfg = Config::default();
        let none = Proposal::default();
        let (crew, _) = settle(&none, &usual(), &cfg).unwrap();
        assert_eq!(ids(&crew), (Some(Melchior), Melchior, Balthasar));
        cfg.skills.insert("codex".into(), Skill { plan: 1, code: 10, review: 1, good_at: String::new() });
        cfg.skills.insert("agy".into(), Skill { plan: 10, code: 10, review: 2, good_at: String::new() });
        let (crew, _) = settle(&none, &usual(), &cfg).unwrap();
        assert_eq!(ids(&crew), (Some(Casper), Balthasar, Melchior), "agy plans but never writes");
    }

    #[test]
    fn fixed_seats_stay_and_missing_clis_never_sit() {
        let mut cfg = Config::default();
        cfg.mission.writer = Seat::Balthasar;
        cfg.mission.plan = Some(false);
        let p = Proposal { writer: Some(Melchior), reviewer: Some(Balthasar), ..Default::default() };
        let (crew, _) = settle(&p, &usual(), &cfg).unwrap();
        assert_eq!(ids(&crew), (None, Balthasar, Melchior));
        cfg.mission.writer = Seat::Casper;
        assert!(settle(&p, &usual(), &cfg).unwrap_err().contains("cannot be kept inside"));

        let only_claude = nodes([
            Backend::Claude { model: Some("opus".into()) },
            Backend::Claude { model: Some("haiku".into()) },
            Backend::Mock,
        ]);
        let (crew, _) = settle(&Proposal::default(), &only_claude, &Config::default()).unwrap();
        assert_eq!(ids(&crew), (Some(Melchior), Melchior, Balthasar), "a real reviewer beats an empty seat");
        assert!(crew.same_family());
    }

    #[test]
    fn proposals_parse_and_unknown_names_are_dropped() {
        let p = parse("sure: {\"planner\":\"casper-3\",\"writer\":\"GPT\",\"reviewer\":\"BALTHASAR\",\"needs_plan\":false,\"reason\":\"x\"}")
            .unwrap();
        assert_eq!((p.planner, p.writer, p.reviewer, p.needs_plan), (Some(Casper), None, Some(Balthasar), Some(false)));
        assert!(parse("no idea").is_err());
    }
}
