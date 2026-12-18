//! Which node supplies which archangel: the best at each trade, for this request.
//!
//! Metatron (meant to be the local model) reads the request, says how large it is
//! and proposes a node for each archangel, knowing what every model is good at
//! (`[skills]`). Its pick is a proposal: the rules here have the last word, and without
//! Metatron the highest skill wins.
//!
//! - only a CLI that stays inside the working copy may write (Michael, Raphael, Remiel);
//! - Remiel goes to a CLI that can run the tests, when there is one;
//! - Raguel comes from another family than whoever wrote, when there is one: a model is
//!   too lenient with code of its own kind;
//! - a seat fixed by the user in `[angels]` is never reassigned;
//! - the size decides how many agents are worth their quota.

use crate::choir::{Choir, Metatron, seat};
use crate::{Angel, Crew, Kind};
use anyhow::Result;
use magi_backends::{Call, Place, Tools, Workdir};
use magi_config::{Config, Skill};
use magi_council::{Node, NodeId};
use magi_router as router;
use magi_text as text;
use magi_text::fence::{self, Fence};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;

/// How much work a request is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// A small, obvious change: Michael writes, one Raguel reviews.
    Small,
    /// One Uriel, a plan in one piece, tests, one Raguel.
    Normal,
    /// As many as `[angels]` allows, and a plan that can be split.
    Large,
}

impl Size {
    const ALL: [Size; 3] = [Size::Small, Size::Normal, Size::Large];

    pub fn label(self) -> &'static str {
        match self {
            Size::Small => "small",
            Size::Normal => "normal",
            Size::Large => "large",
        }
    }
}

/// A crew and how it was chosen.
#[derive(Debug, Clone)]
pub struct Casting {
    pub crew: Crew,
    pub size: Size,
    /// What the mission is about: it begins the mission's id.
    pub kind: Kind,
    /// Who chose: Metatron's model, or the skill table.
    pub by: String,
    pub reason: String,
    /// Where Metatron was called, to count the call.
    pub place: Option<Place>,
}

/// What Metatron proposed, not yet checked.
#[derive(Debug, Clone, Default, PartialEq)]
struct Proposal {
    seats: BTreeMap<Angel, NodeId>,
    size: Option<Size>,
    kind: Option<Kind>,
    reason: String,
}

fn may_write(n: &Node) -> bool {
    n.backend.can_edit() || n.backend.is_mock()
}

fn skill(cfg: &Config, n: &Node) -> Skill {
    if n.backend.is_mock() { Skill::default() } else { cfg.skill(&n.backend.key(), n.backend.family()) }
}

/// The nodes that pass `keep`, best at the trade first. Ties keep the council's order.
fn ranked<'a>(cfg: &Config, nodes: &'a [Node; 3], angel: Angel, keep: impl Fn(&Node) -> bool) -> Vec<&'a Node> {
    let mut out: Vec<&Node> = nodes.iter().filter(|n| keep(n)).collect();
    out.sort_by_key(|n| std::cmp::Reverse(skill(cfg, n).at(angel)));
    out
}

/// Chooses the crew for a request. `project` describes the files (by extension).
pub fn cast(
    request: &str,
    project: &str,
    nodes: &[Node; 3],
    cfg: &Config,
    choir: &Choir,
    cancel: &AtomicBool,
) -> Result<Casting, String> {
    if !nodes.iter().any(may_write) {
        return Err(
            "no node can write: at least one needs claude or codex, the CLIs that stay in the working copy".into()
        );
    }
    let metatron = &choir.metatron;
    let skills = |reason: String| (Proposal { reason, ..Default::default() }, "skill table".to_string(), None);
    let (proposal, by, place) = if metatron.backend.is_mock() {
        skills("the highest skill for each archangel".into())
    } else {
        match propose(request, project, nodes, cfg, metatron, cancel) {
            Ok(p) => (p, metatron.label(), Some(metatron.backend.place())),
            Err(e) => {
                let why = text::one_line(&format!("{e:#}"), 160);
                skills(format!("Metatron did not answer ({why}): the highest skill for each archangel"))
            }
        }
    };
    let size = proposal.size.unwrap_or(Size::Normal);
    let kind = proposal.kind.unwrap_or_else(|| Kind::guess(request));
    let (crew, changes) = settle(&proposal, size, nodes, cfg, choir)?;
    let mut reason = proposal.reason;
    for c in changes {
        reason.push_str(&format!(" · {c}"));
    }
    Ok(Casting { crew, size, kind, by, reason, place })
}

/// The full crew when only the skills and the fixed seats decide.
pub(crate) fn by_skill(nodes: &[Node; 3], cfg: &Config, choir: &Choir) -> Result<Crew, String> {
    settle(&Proposal::default(), Size::Large, nodes, cfg, choir).map(|(crew, _)| crew)
}

/// Applies the rules to a proposal. Returns the crew and what had to be changed.
fn settle(
    p: &Proposal,
    size: Size,
    nodes: &[Node; 3],
    cfg: &Config,
    choir: &Choir,
) -> Result<(Crew, Vec<String>), String> {
    let a = cfg.angels.bounded();
    let node = |id: NodeId| &nodes[id.index()];
    let real = nodes.iter().any(|n| !n.backend.is_mock());
    // A node without a CLI never takes a seat that a real one can fill.
    let alive = |n: &Node| !real || !n.backend.is_mock();
    let fixed = |angel: Angel| seat(a.seat(angel)).map(node);
    let proposed = |angel: Angel| p.seats.get(&angel).map(|id| node(*id)).filter(|n| alive(n));
    let mut changes = Vec::new();
    for angel in Angel::ALL.into_iter().filter(|x| x.writes()) {
        if let Some(n) = fixed(angel).filter(|n| !may_write(n)) {
            return Err(format!(
                "[angels] {} is {}, but {} cannot be kept inside the working copy: use \"auto\" or a node with claude or codex",
                angel.key(),
                n.id.name(),
                n.backend.label()
            ));
        }
    }

    let michael = match fixed(Angel::Michael).or_else(|| proposed(Angel::Michael).filter(|n| may_write(n))) {
        Some(n) => n,
        None => {
            let best = ranked(cfg, nodes, Angel::Michael, |n| may_write(n) && alive(n));
            let n = best.first().copied().or_else(|| nodes.iter().find(|n| may_write(n))).ok_or("no node can write")?;
            if let Some(id) = p.seats.get(&Angel::Michael) {
                changes.push(format!("{} cannot write, {} does", id.name(), n.id.name()));
            }
            n
        }
    };

    // Whoever fixes is Michael's own model, unless somebody else is wanted and a reviewer
    // from a third family is still left to judge both.
    let family = |n: &Node| n.backend.family().to_string();
    let third =
        |other: &Node| nodes.iter().any(|n| alive(n) && family(n) != family(michael) && family(n) != family(other));
    let raphael = fixed(Angel::Raphael)
        .or_else(|| proposed(Angel::Raphael).filter(|n| may_write(n) && third(n)))
        .unwrap_or(michael);

    let wrote = |n: &Node| n.id == michael.id || n.id == raphael.id;
    let independent = |n: &Node| alive(n) && !wrote(n) && family(n) != family(michael) && family(n) != family(raphael);
    let raguel = match fixed(Angel::Raguel) {
        Some(n) => vec![n],
        None => {
            let wanted = if size == Size::Large { a.reviewers as usize } else { 1 };
            let mut out: Vec<&Node> = proposed(Angel::Raguel).filter(|n| independent(n)).into_iter().collect();
            for n in ranked(cfg, nodes, Angel::Raguel, independent) {
                if !out.iter().any(|o| o.id == n.id) {
                    out.push(n);
                }
            }
            out.truncate(wanted);
            if out.is_empty() {
                // Nobody is independent of both: at least not the one who wrote.
                let tries: [&dyn Fn(&Node) -> bool; 4] = [
                    &|n| alive(n) && n.id != michael.id && family(n) != family(michael),
                    &|n| alive(n) && n.id != michael.id,
                    &|n| n.id != michael.id,
                    &|_| true,
                ];
                out.extend(tries.iter().find_map(|keep| ranked(cfg, nodes, Angel::Raguel, keep).first().copied()));
            }
            if let (Some(id), Some(n)) = (p.seats.get(&Angel::Raguel), out.first())
                && *id != n.id
            {
                changes.push(format!(
                    "{} reviews instead of {}: another family than the writer",
                    n.id.name(),
                    id.name()
                ));
            }
            out
        }
    };

    // Tests that nobody ran prove little: a CLI that can run them comes first.
    let runs = |n: &Node| n.backend.runs_commands() || n.backend.is_mock();
    let remiel = (a.tests && size != Size::Small)
        .then(|| {
            fixed(Angel::Remiel)
                .or_else(|| proposed(Angel::Remiel).filter(|n| may_write(n) && runs(n)))
                .or_else(|| ranked(cfg, nodes, Angel::Remiel, |n| alive(n) && may_write(n) && runs(n)).first().copied())
                .or_else(|| proposed(Angel::Remiel).filter(|n| may_write(n)))
                .or_else(|| ranked(cfg, nodes, Angel::Remiel, |n| alive(n) && may_write(n)).first().copied())
        })
        .flatten();

    let reads = |n: &Node| alive(n) && (n.backend.reads_files() || n.backend.is_mock());
    let scouts = match size {
        Size::Small => 0,
        Size::Normal => a.scouts.min(1),
        Size::Large => a.scouts,
    } as usize;
    let uriel: Vec<&Node> = match fixed(Angel::Uriel) {
        Some(n) => vec![n; scouts],
        None => {
            let mut out: Vec<&Node> = proposed(Angel::Uriel).filter(|n| reads(n)).into_iter().collect();
            for n in ranked(cfg, nodes, Angel::Uriel, reads) {
                if !out.iter().any(|o| o.id == n.id) {
                    out.push(n);
                }
            }
            out.truncate(scouts);
            out
        }
    };

    let gabriel = cfg
        .mission
        .plan
        .unwrap_or(size != Size::Small)
        .then(|| {
            fixed(Angel::Gabriel)
                .or_else(|| proposed(Angel::Gabriel))
                .or_else(|| ranked(cfg, nodes, Angel::Gabriel, alive).first().copied())
        })
        .flatten();

    let agent = |angel: Angel, n: &Node| choir.agent(angel, n, cfg);
    let crew = Crew {
        uriel: uriel.into_iter().map(|n| agent(Angel::Uriel, n)).collect(),
        gabriel: gabriel.map(|n| agent(Angel::Gabriel, n)),
        michael: agent(Angel::Michael, michael),
        raphael: agent(Angel::Raphael, raphael),
        remiel: remiel.map(|n| agent(Angel::Remiel, n)),
        raguel: raguel.into_iter().map(|n| agent(Angel::Raguel, n)).collect(),
        rounds: cfg.mission.rounds(),
        parts: if size == Size::Large { a.parts } else { 1 },
    };
    Ok((crew, changes))
}

fn schema() -> Value {
    let node = json!({"type": "string", "enum": ["MELCHIOR", "BALTHASAR", "CASPER"]});
    let mut properties: Map<String, Value> =
        Angel::ALL.into_iter().map(|a| (a.key().to_string(), node.clone())).collect();
    properties.insert("size".into(), json!({"type": "string", "enum": Size::ALL.map(Size::label)}));
    properties.insert("kind".into(), json!({"type": "string", "enum": Kind::ALL.map(Kind::code)}));
    properties.insert("reason".into(), json!({"type": "string"}));
    let required: Vec<String> = properties.keys().cloned().collect();
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// The candidates as Metatron sees them.
fn candidates(nodes: &[Node; 3], cfg: &Config) -> String {
    nodes
        .iter()
        .filter(|n| !n.backend.is_mock())
        .map(|n| {
            let s = skill(cfg, n);
            let hands = match (may_write(n), n.backend.runs_commands()) {
                (true, true) => "may write and run tests",
                (true, false) => "may write, cannot run tests",
                _ => "CANNOT write",
            };
            format!(
                "- {}: {} · exploring {}/10, planning {}/10, coding {}/10, testing {}/10, reviewing {}/10 · {hands} · good at: {}",
                short(n.id),
                n.backend.label(),
                s.at(Angel::Uriel),
                s.at(Angel::Gabriel),
                s.at(Angel::Michael),
                s.at(Angel::Remiel),
                s.at(Angel::Raguel),
                if s.good_at.is_empty() { "(not described)" } else { &s.good_at }
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// `- dev: development: new features, new code`, one kind a line.
fn kinds() -> String {
    Kind::ALL.map(|k| format!("- {}: {}", k.code(), k.about())).join("\n")
}

fn short(id: NodeId) -> &'static str {
    id.name().split('-').next().unwrap_or_default()
}

fn propose(
    request: &str,
    project: &str,
    nodes: &[Node; 3],
    cfg: &Config,
    d: &Metatron,
    cancel: &AtomicBool,
) -> Result<Proposal> {
    let system = format!(
        "You are METATRON, the dispatcher of MAGI, a shell that gives coding work to several models. The work is done by \
         six agents, the archangels. Read the request and give each one to the most competent candidate FOR THIS \
         REQUEST:\n\
         - uriel explores the project before anything else;\n\
         - gabriel designs the solution;\n\
         - michael writes the code (only candidates marked \"may write\");\n\
         - raphael fixes what tests and reviews find (only \"may write\"; normally the same as michael);\n\
         - remiel writes and runs the tests (only \"may write\", better if it can run them);\n\
         - raguel reviews: it must belong to a different model family than michael.\n\
         The scores are a general guide: what a candidate is good at counts more when it matches the request. The \
         same candidate may be several archangels.\n\
         Say also the size of the request: small (an obvious change in one or two places), normal, large (several \
         parts of the project, or a design with real choices). The size decides who is called: on a small request \
         only michael and raguel (and raphael if something is wrong). Say the kind of the request too, the code \
         that fits best:\n{}\nDo not carry out the request. {}\n\
         Reply only with JSON: uriel, gabriel, michael, raphael, remiel, raguel (each MELCHIOR | BALTHASAR | \
         CASPER), size (small | normal | large), kind (one of the codes above), reason (one short sentence in English, at most 25 words: why this size, and why \
         michael and raguel).",
        kinds(),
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
    let node = |angel: Angel| {
        let name = v[angel.key()].as_str().unwrap_or("").to_uppercase();
        let id = NodeId::ALL.into_iter().find(|id| !name.is_empty() && name.starts_with(short(*id)))?;
        Some((angel, id))
    };
    Ok(Proposal {
        seats: Angel::ALL.into_iter().filter_map(node).collect(),
        size: v["size"].as_str().and_then(|s| Size::ALL.into_iter().find(|x| s.eq_ignore_ascii_case(x.label()))),
        kind: v["kind"].as_str().and_then(Kind::from_code),
        reason: text::one_line(v["reason"].as_str().unwrap_or(""), 240),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeId::*;
    use magi_backends::Backend;
    use magi_config::Seat;
    use std::time::Duration;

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

    fn proposal(seats: &[(Angel, NodeId)]) -> Proposal {
        Proposal { seats: seats.iter().copied().collect(), ..Default::default() }
    }

    fn settled(p: &Proposal, size: Size, nodes: &[Node; 3], cfg: &Config) -> (Crew, Vec<String>) {
        settle(p, size, nodes, cfg, &Choir::demo()).unwrap()
    }

    fn ids(agents: &[crate::Agent]) -> Vec<NodeId> {
        agents.iter().map(crate::Agent::id).collect()
    }

    #[test]
    fn metatron_is_followed_when_the_rules_allow_it() {
        let p = proposal(&[
            (Angel::Uriel, Balthasar),
            (Angel::Gabriel, Casper),
            (Angel::Michael, Balthasar),
            (Angel::Remiel, Balthasar),
            (Angel::Raguel, Casper),
        ]);
        let (crew, changes) = settled(&p, Size::Large, &usual(), &Config::default());
        assert_eq!(ids(&crew.uriel), [Balthasar, Casper], "the proposed one first, then the best of the others");
        assert_eq!(crew.gabriel.as_ref().unwrap().id(), Casper);
        assert_eq!((crew.michael.id(), crew.raphael.id()), (Balthasar, Balthasar), "whoever wrote fixes");
        assert_eq!(ids(&crew.raguel), [Casper, Melchior]);
        assert!(changes.is_empty(), "{changes:?}");
    }

    #[test]
    fn rules_beat_metatron() {
        // agy cannot write; a claude reviewer for claude code is not a cross-check; claude cannot run tests.
        let p = proposal(&[(Angel::Michael, Casper), (Angel::Raguel, Melchior), (Angel::Remiel, Melchior)]);
        let (crew, changes) = settled(&p, Size::Normal, &usual(), &Config::default());
        assert!(may_write(&crew.michael.node) && !crew.same_family());
        assert_eq!(crew.remiel.unwrap().id(), Balthasar);
        assert_eq!(changes.len(), 2, "{changes:?}");
    }

    #[test]
    fn the_size_decides_how_many_agents_work() {
        let count = |size, cfg: &Config| {
            let (c, _) = settled(&Proposal::default(), size, &usual(), cfg);
            (c.uriel.len(), c.gabriel.is_some(), c.remiel.is_some(), c.raguel.len(), c.parts)
        };
        let mut cfg = Config::default();
        assert_eq!(count(Size::Small, &cfg), (0, false, false, 1, 1));
        assert_eq!(count(Size::Normal, &cfg), (1, true, true, 1, 1));
        assert_eq!(count(Size::Large, &cfg), (2, true, true, 2, 3));
        cfg.angels.scouts = 0;
        cfg.angels.tests = false;
        cfg.angels.reviewers = 1;
        cfg.mission.plan = Some(false);
        assert_eq!(count(Size::Large, &cfg), (0, false, false, 1, 3));
    }

    #[test]
    fn someone_else_may_fix_only_if_a_third_family_can_still_judge() {
        let p = proposal(&[(Angel::Michael, Melchior), (Angel::Raphael, Balthasar)]);
        let (crew, _) = settled(&p, Size::Large, &usual(), &Config::default());
        assert_eq!((crew.raphael.id(), ids(&crew.raguel)), (Balthasar, vec![Casper]));
        let two =
            nodes([Backend::Claude { model: None }, Backend::Codex { model: None }, Backend::Codex { model: None }]);
        let (crew, _) = settled(&p, Size::Large, &two, &Config::default());
        assert_eq!(crew.raphael.id(), Melchior, "codex must stay free to review");
        assert_eq!(ids(&crew.raguel), [Balthasar, Casper]);
    }

    #[test]
    fn without_metatron_the_highest_skill_wins() {
        let mut cfg = Config::default();
        let none = Proposal::default();
        let (crew, _) = settled(&none, Size::Normal, &usual(), &cfg);
        assert_eq!(
            (crew.gabriel.unwrap().id(), crew.michael.id(), crew.raguel[0].id()),
            (Melchior, Melchior, Balthasar)
        );
        assert_eq!(ids(&crew.uriel), [Casper]);
        let skill = |plan, code, review| Skill { plan, code, review, ..Default::default() };
        cfg.skills.insert("codex".into(), skill(1, 10, 1));
        cfg.skills.insert("agy".into(), skill(10, 10, 2));
        let (crew, _) = settled(&none, Size::Normal, &usual(), &cfg);
        let ids = (crew.gabriel.unwrap().id(), crew.michael.id(), crew.raguel[0].id());
        assert_eq!(ids, (Casper, Balthasar, Melchior), "agy plans but never writes");
    }

    #[test]
    fn fixed_seats_stay_and_missing_clis_never_sit() {
        let mut cfg = Config::default();
        cfg.angels.michael = Seat::Balthasar;
        cfg.angels.uriel = Seat::Casper;
        let p = proposal(&[(Angel::Michael, Melchior), (Angel::Raguel, Balthasar)]);
        let (crew, _) = settled(&p, Size::Large, &usual(), &cfg);
        assert_eq!((crew.michael.id(), ids(&crew.uriel)), (Balthasar, vec![Casper, Casper]));
        cfg.angels.remiel = Seat::Casper;
        let err = settle(&p, Size::Small, &usual(), &cfg, &Choir::demo()).unwrap_err();
        assert!(err.contains("remiel") && err.contains("cannot be kept inside"), "{err}");

        let only_claude = nodes([
            Backend::Claude { model: Some("opus".into()) },
            Backend::Claude { model: Some("haiku".into()) },
            Backend::Mock,
        ]);
        let (crew, _) = settled(&Proposal::default(), Size::Large, &only_claude, &Config::default());
        assert_eq!(ids(&crew.raguel), [Balthasar], "a real reviewer beats an empty seat");
        assert!(crew.same_family());
        assert_eq!(crew.angels_of(Casper), [], "nobody is played by a missing CLI");
    }

    #[test]
    fn proposals_parse_and_unknown_names_are_dropped() {
        let p = parse("sure: {\"gabriel\":\"casper-3\",\"michael\":\"GPT\",\"raguel\":\"BALTHASAR\",\"size\":\"Small\",\"kind\":\"FIX\",\"reason\":\"x\"}")
            .unwrap();
        assert_eq!(
            p,
            Proposal {
                size: Some(Size::Small),
                kind: Some(Kind::Fix),
                reason: "x".into(),
                ..proposal(&[(Angel::Gabriel, Casper), (Angel::Raguel, Balthasar)])
            }
        );
        assert!(parse("no idea").is_err());
        assert_eq!(parse("{\"kind\":\"r&d\"}").unwrap().kind, None, "an unknown kind is left to the guess");
        assert_eq!(schema()["required"].as_array().unwrap().len(), 9);
    }
}
