//! The analysis of advantage: for each archangel, how well each node fits it for this
//! request, who gets the seat, by how much and why.
//!
//! The score starts from the skill (0–10, `[skills]`) of the model the node would use, then:
//! - one point more when the kind of the request is among its strengths (not for Uriel:
//!   reading a project is the same whatever the request);
//! - less when its plan is running out, more so for the trades that use a lot of it;
//! - for Remiel, less for testing its own code, and a little less without a shell.
//!
//! Some seats are closed whatever the score:
//! - only a CLI that stays inside the working copy may write (Michael, Raphael, Remiel);
//! - only one that can search may go on the web, and not on a plan already used up;
//! - when it turned out that the work needs commands, whoever writes has a shell;
//! - Raguel comes from another family than whoever did the work, when there is one: a model
//!   is too lenient with work of its own kind;
//! - a node without a CLI never takes a seat that a real one can fill;
//! - a plan already used up is left alone, if somebody else can do the job.
//!
//! A seat fixed by the user in `[angels]` is never reassigned.

use crate::choir::{Choir, seat};
use crate::{Agent, Angel, Difficulty, Kind, Web};
use magi_backends::quota::Quota;
use magi_config::Config;
use magi_council::{Node, NodeId};
use magi_router::Course;
use std::time::{SystemTime, UNIX_EPOCH};

/// Below this much of a plan left, the score starts to drop: a mission takes a good part
/// of a five-hour window, and must not stop halfway.
const TIGHT: u8 = 40;
/// At or below this a plan counts as used up.
const EMPTY: u8 = 2;
/// At or below this it is worth knowing when a plan starts again.
const LOW: u8 = 25;

/// Testing one's own code, repeating one's own blind spots.
const OWN_CODE: f32 = -3.0;
/// Reviewing one's own work: only when there is nobody else at all.
const OWN_WORK: f32 = -10.0;
/// Writing tests without a shell to try them (magi runs them anyway, once).
const NO_SHELL: f32 = -0.5;
/// The kind of the request is among the model's strengths.
const STRENGTH: f32 = 1.0;

/// How one node fits one archangel.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    pub node: NodeId,
    pub score: f32,
    /// What moved the score away from the skill: `+1 good at dev`.
    pub notes: Vec<String>,
    /// The note that took most points away, and how many.
    worst: Option<(f32, String)>,
    /// Why it does not get this seat, whatever its score.
    pub barred: Option<Bar>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Bar {
    /// It cannot do the job at all.
    Never(String),
    /// It gets the seat only if nobody else can.
    LastResort(String),
}

impl Bar {
    pub fn why(&self) -> &str {
        match self {
            Bar::Never(why) | Bar::LastResort(why) => why,
        }
    }
}

/// The job of a Uriel who goes on the web, in the table.
pub const SEARCHES: &str = "searches";

/// The analysis of one archangel.
#[derive(Debug, Clone, PartialEq)]
pub struct Choice {
    pub angel: Angel,
    /// What it does here: `writes`, `audits` for the Raguels of an audit, [`SEARCHES`] for a
    /// Uriel on the web.
    pub job: &'static str,
    /// Who got it: several for the scouts and the reviewers, best first.
    pub seats: Vec<NodeId>,
    /// The three nodes, in the council's order.
    pub fits: Vec<Fit>,
    /// The advantage in words, and the effort: `+2 over CASPER · good at dev · high effort`.
    pub why: String,
}

/// A node as it enters the analysis.
#[derive(Debug, Clone, PartialEq)]
pub struct Standing {
    pub node: NodeId,
    /// Its usual model, e.g. `claude opus`.
    pub model: String,
    pub quota: Option<Quota>,
}

/// Everything the user can check about who does what.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Analysis {
    pub standing: Vec<Standing>,
    pub choices: Vec<Choice>,
}

/// The columns of the table: the archangel with its job, then one for each node.
pub const HEAD: usize = 15;
pub const CELL: usize = 12;

/// `2`, `6.5`, `+1`: no needless decimals.
fn number(x: f32) -> String {
    let x = (x * 10.0).round() / 10.0;
    if x.fract() == 0.0 { format!("{x:.0}") } else { format!("{x:.1}") }
}

fn signed(x: f32) -> String {
    format!("{}{}", if x < 0.0 { "−" } else { "+" }, number(x.abs()))
}

/// Seconds since 1970, as the plans tell when they start again.
fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

fn short(id: NodeId) -> &'static str {
    id.name().split('-').next().unwrap_or_default()
}

impl Fit {
    /// The cell of the table: the score, or a dash for a closed seat.
    pub fn cell(&self) -> String {
        if self.barred.is_some() { "–".into() } else { number(self.score) }
    }
}

impl Analysis {
    /// What is left of each node's plan: `71% (5 h)`; empty when it is not known.
    pub fn plans(&self) -> Vec<String> {
        let left = |q: &Quota| format!("{}% ({})", q.left(), q.tighter());
        let quota = |s: &Standing| s.quota.as_ref().map(left).unwrap_or_default();
        self.standing.iter().map(quota).collect()
    }

    /// When a plan with little left starts again: `01:10`; empty when there is no hurry.
    pub fn starts(&self, now: i64) -> Vec<String> {
        let low = |s: &Standing| s.quota.filter(|q| q.left() <= LOW).and_then(|q| q.starts_again_label(now));
        self.standing.iter().map(|s| low(s).unwrap_or_default()).collect()
    }

    /// Why some seats were closed, once each: `CASPER may not write files here`.
    pub fn closed(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for f in self.choices.iter().flat_map(|c| &c.fits) {
            if let Some(bar) = &f.barred {
                let line = format!("{} {}", short(f.node), bar.why());
                if !out.contains(&line) {
                    out.push(line);
                }
            }
        }
        out
    }

    /// The table as plain text within `width` columns, for the terminal and the archive.
    /// The reasons that do not fit in the last column go on below.
    pub fn lines(&self, width: usize) -> Vec<String> {
        if self.choices.is_empty() {
            return Vec::new();
        }
        let row = |head: &str, cells: Vec<String>, tail: &str| {
            let cells: String = cells.iter().map(|c| format!("{c:<CELL$}")).collect();
            format!("{head:<HEAD$}{cells}{tail}").trim_end().to_string()
        };
        let model = |s: &Standing| magi_text::one_line(&s.model, CELL - 1);
        let mut out = vec![
            row("", self.standing.iter().map(|s| s.node.name().to_string()).collect(), ""),
            row("model", self.standing.iter().map(model).collect(), ""),
        ];
        for (head, cells) in [("plan left", self.plans()), ("starts again", self.starts(now()))] {
            if cells.iter().any(|c| !c.is_empty()) {
                out.push(row(head, cells, ""));
            }
        }
        let before = HEAD + CELL * self.standing.len();
        for c in &self.choices {
            let cell = |f: &Fit| format!("{}{}", if c.seats.contains(&f.node) { "● " } else { "  " }, f.cell());
            let mut why = wrap(&c.why, width.saturating_sub(before)).into_iter();
            let head = format!("{} {}", c.angel.name(), c.job);
            out.push(row(&head, c.fits.iter().map(cell).collect(), &why.next().unwrap_or_default()));
            out.extend(why.map(|w| format!("{:before$}{w}", "")));
        }
        out.extend(self.closed().into_iter().map(|c| format!("– {c}")));
        out
    }
}

/// Reasons on lines of at most `max` columns, broken only between one and the next.
fn wrap(why: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for reason in why.split(" · ") {
        match out.last_mut().filter(|l| l.chars().count() + 3 + reason.chars().count() <= max) {
            Some(line) => {
                line.push_str(" · ");
                line.push_str(reason);
            }
            None => out.push(reason.to_string()),
        }
    }
    out
}

/// The nodes on the scales, for one request.
pub(crate) struct Scales<'a> {
    pub nodes: &'a [Node; 3],
    pub quotas: [Option<Quota>; 3],
    pub course: Course,
    /// `None`: no request, only the skills (the usual roster).
    pub kind: Option<Kind>,
    pub web: Web,
    /// Whoever writes must be able to run commands.
    pub shell: bool,
    pub difficulty: Difficulty,
    pub cfg: &'a Config,
    pub choir: &'a Choir,
}

impl Scales<'_> {
    pub fn standing(&self) -> Vec<Standing> {
        let one = |n: &Node| Standing { node: n.id, model: n.backend.label(), quota: self.quotas[n.id.index()] };
        self.nodes.iter().map(one).collect()
    }

    /// `angel` played by the node; `abroad`: the Uriel who goes on the web.
    pub fn agent(&self, angel: Angel, abroad: bool, id: NodeId) -> Agent {
        let node = &self.nodes[id.index()];
        if abroad {
            self.choir.abroad(node, self.cfg, self.difficulty)
        } else {
            let slow = angel == Angel::Raguel && self.course != Course::Audit && node.backend.family() == "agy";
            self.choir.agent(angel, node, self.cfg, if slow { Difficulty::Medium } else { self.difficulty })
        }
    }

    /// Why this agent cannot go on with its job, if it cannot: its plan is used up, or the
    /// work needs what it does not have. `doers` did the work it tests or reviews.
    pub fn cannot_go_on(&self, a: &Agent, doers: &[&Agent]) -> Option<String> {
        let fits = self.weigh(a.angel, a.abroad, doers);
        fits.into_iter().find(|f| f.node == a.id()).and_then(|f| f.barred).map(|b| b.why().to_string())
    }

    /// Why nobody can go on the web, and when somebody can again.
    pub fn nobody_searches(&self) -> String {
        let now = now();
        let why = |f: &Fit| {
            let bar = f.barred.as_ref()?;
            let again = self.quotas[f.node.index()].filter(|_| bar.why() == USED_UP);
            let again = again.and_then(|q| q.starts_again_label(now)).map(|at| format!(" (it starts again at {at})"));
            Some(format!("{} {}{}", short(f.node), bar.why(), again.unwrap_or_default()))
        };
        let why: Vec<String> = self.weigh(Angel::Uriel, true, &[]).iter().filter_map(why).collect();
        format!("this request needs the web, and nobody can search it now: {}", why.join("; "))
    }

    /// The best for `angel` among the nodes that `suit`, if it can take the seat.
    pub fn another(&self, angel: Angel, suit: impl Fn(&Node) -> bool) -> Option<NodeId> {
        let other = |f: &Fit| f.barred.is_none() && suit(&self.nodes[f.node.index()]);
        let fits = self.weigh(angel, false, &[]).into_iter().filter(other);
        fits.max_by(|a, b| a.score.total_cmp(&b.score)).map(|f| f.node)
    }

    /// Every node on the scales for `angel`. `doers` did the work it will test or review.
    fn weigh(&self, angel: Angel, abroad: bool, doers: &[&Agent]) -> Vec<Fit> {
        let real = self.nodes.iter().any(|n| !n.backend.is_mock());
        let one = |n: &Node| {
            // The model it would use for this trade, which may not be its usual one.
            let agent = self.agent(angel, abroad, n.id);
            let backend = &agent.node.backend;
            let mut fit = Fit { node: n.id, score: 0.0, notes: Vec::new(), worst: None, barred: None };
            if backend.is_mock() {
                fit.barred = real.then(|| Bar::Never("has no CLI here".into()));
                return fit;
            }
            let skill = self.cfg.skill(&backend.key(), backend.family());
            let level = if self.course == Course::Audit { skill.at_audits() } else { skill.at(angel) };
            fit.score = level.into();
            let mut add = |points: f32, why: String| {
                if points != 0.0 {
                    let note = format!("{} {why}", signed(points));
                    fit.score += points;
                    if points < fit.worst.as_ref().map_or(0.0, |(p, _)| *p) {
                        fit.worst = Some((points, note.clone()));
                    }
                    fit.notes.push(note);
                }
            };
            let strong = |k: &Kind| (abroad || angel != Angel::Uriel) && skill.kinds.iter().any(|c| c == k.code());
            if let Some(kind) = self.kind.filter(strong) {
                add(STRENGTH, format!("good at {}", kind.code()));
            }
            let quota = self.quotas[n.id.index()];
            if let Some(q) = quota {
                add(-strain(q.left(), angel), format!("plan at {}%", q.left()));
            }
            let same_node = doers.iter().any(|d| d.id() == n.id);
            let kin = doers.iter().find(|d| d.node.backend.family() == backend.family());
            if angel == Angel::Remiel {
                if kin.is_some() {
                    add(OWN_CODE, "own code".into());
                }
                if !backend.runs_commands() {
                    add(NO_SHELL, "no shell".into());
                }
            }
            if angel == Angel::Raguel && same_node {
                add(OWN_WORK, "own work".into());
            }
            let used_up = quota.is_some_and(|q| q.left() <= EMPTY);
            let makes = matches!(angel, Angel::Michael | Angel::Raphael);
            fit.barred = if angel.writes() && !backend.can_edit() && !backend.writes_through_magi() {
                Some(Bar::Never("may not write files here".into()))
            } else if abroad && !backend.searches_web() {
                Some(Bar::Never("cannot search the web".into()))
            } else if abroad && used_up {
                // Nobody stands in on the web: the call would only fail.
                Some(Bar::Never(USED_UP.into()))
            } else if angel == Angel::Uriel && !abroad && !backend.reads_files() {
                Some(Bar::Never("cannot read files by itself".into()))
            } else if used_up {
                Some(Bar::LastResort(USED_UP.into()))
            } else if self.shell && makes && !backend.runs_commands() {
                Some(Bar::LastResort("has no shell".into()))
            } else {
                kin.filter(|_| angel == Angel::Raguel)
                    .map(|d| Bar::LastResort(format!("is of the same family as {}", d.angel.name())))
            };
            fit
        };
        self.nodes.iter().map(one).collect()
    }

    /// Gives `angel` to the best `wanted` nodes, all different.
    pub fn choose(&self, angel: Angel, abroad: bool, wanted: usize, doers: &[&Agent]) -> Choice {
        let fits = self.weigh(angel, abroad, doers);
        let job = if abroad { SEARCHES } else { angel.trade() };
        // The seat fixed for Uriel is about the project: on the web goes whoever can search.
        if let Some(id) = seat(self.cfg.angels.seat(angel)).filter(|_| !abroad) {
            // Several scouts may be the same node, each looking at something else.
            let times = if angel == Angel::Uriel { wanted } else { wanted.min(1) };
            return Choice { angel, job, seats: vec![id; times], fits, why: "fixed in [angels]".into() };
        }
        let mut open: Vec<&Fit> = fits.iter().filter(|f| f.barred.is_none()).collect();
        let mut wanted = wanted;
        if open.is_empty() {
            // A last resort is worth one seat, not a whole row of them.
            open = fits.iter().filter(|f| matches!(f.barred, Some(Bar::LastResort(_)))).collect();
            wanted = wanted.min(1);
        }
        // On equal scores, whoever has more of its plan left; then the council's order.
        let plan = |f: &Fit| self.quotas[f.node.index()].map_or(100, |q| q.left()) / 10;
        open.sort_by(|a, b| b.score.total_cmp(&a.score).then(plan(b).cmp(&plan(a))));
        let seats: Vec<NodeId> = open.iter().take(wanted).map(|f| f.node).collect();
        let why = explain(&open, wanted);
        Choice { angel, job, seats, fits, why }
    }
}

const USED_UP: &str = "has used up its plan";

/// How many points a node loses because its plan is running out.
fn strain(left: u8, angel: Angel) -> f32 {
    let short = f32::from(TIGHT.saturating_sub(left)) / 10.0;
    // Whoever writes or tests goes through many turns; the others need fewer.
    let weight = if angel.writes() { 1.0 } else { 0.75 };
    (short * weight * 2.0).round() / 2.0
}

/// By how much the first ones win over the next, and thanks to what.
fn explain(ranked: &[&Fit], wanted: usize) -> String {
    let Some(first) = ranked.first() else { return "nobody can".into() };
    let alone = || match &first.barred {
        Some(bar) => format!("nobody else can, although it {}", bar.why()),
        None => "nobody else can".to_string(),
    };
    let mut parts = Vec::new();
    match ranked.get(1) {
        None => parts.push(alone()),
        Some(second) if wanted > 1 => parts.push(format!("{}, then {}", short(first.node), short(second.node))),
        Some(second) => {
            let lead = first.score - second.score;
            parts.push(if lead >= 0.05 {
                format!("+{} over {}", number(lead), short(second.node))
            } else {
                format!("even with {}", short(second.node))
            });
            // What weighed most against the other one; its score already counts the rest.
            parts.extend(second.worst.as_ref().map(|(_, note)| format!("{} {note}", short(second.node))));
        }
    }
    parts.extend(first.notes.iter().cloned());
    parts.join(" · ")
}
