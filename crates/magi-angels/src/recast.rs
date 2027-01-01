//! The crew looked at again while the mission goes on. A plan may run out halfway, or start
//! again; the work may turn out to need a shell, or the web. No model is asked. Whoever has
//! started goes on unless it cannot; a seat not taken yet moves only for a clear advantage.

use crate::advantage::Scales;
use crate::casting::plans;
use crate::{Agent, Angel, Casting, Choir, Crew, Reading};
use magi_backends::quota::Quota;
use magi_config::{Config, Seat};
use magi_council::{Node, NodeId};
use std::sync::atomic::AtomicBool;
use std::time::{Duration, Instant};

/// How old the figures of the plans may get. Reading them starts the three CLIs, for a few seconds.
const OLD: Duration = Duration::from_secs(300);

/// How far ahead somebody must be to get a seat that was given to another.
const CLEAR: f32 = 2.0;
/// The same when who did the work is no longer who it was: the choice is made anew.
const ANY: f32 = 0.05;
/// Whoever has started keeps the seat, whatever the others are worth.
const NEVER: f32 = f32::INFINITY;

/// A seat that passes to another node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub angel: Angel,
    pub from: NodeId,
    pub to: NodeId,
    pub why: String,
}

/// What the seats are weighed with after the start: the same request, the plans as they are now.
pub struct Outlook<'a> {
    nodes: &'a [Node; 3],
    cfg: &'a Config,
    choir: &'a Choir,
    reading: Reading,
    quotas: [Option<Quota>; 3],
    read: Instant,
    /// It turned out that whoever writes must run commands.
    shell: bool,
}

impl<'a> Outlook<'a> {
    pub fn new(casting: &Casting, nodes: &'a [Node; 3], cfg: &'a Config, choir: &'a Choir) -> Outlook<'a> {
        let quota = |id: NodeId| casting.analysis.standing.iter().find(|s| s.node == id).and_then(|s| s.quota);
        Outlook {
            nodes,
            cfg,
            choir,
            reading: casting.reading.clone(),
            quotas: NodeId::ALL.map(quota),
            read: Instant::now(),
            shell: false,
        }
    }

    /// Reads the plans again when the figures are old, or at once if somebody has just failed
    /// (`doubt`). Tells whether it did.
    pub fn refresh(&mut self, doubt: bool, cancel: &AtomicBool) -> bool {
        if !self.cfg.metatron.quota || !(doubt || self.read.elapsed() >= OLD) {
            return false;
        }
        // A CLI that does not answer now leaves what it said before.
        let old = self.quotas;
        let new = plans(self.nodes, cancel);
        self.quotas = std::array::from_fn(|i| new[i].or(old[i]));
        self.read = Instant::now();
        true
    }

    fn scales(&self) -> Scales<'_> {
        Scales {
            nodes: self.nodes,
            course: self.reading.course,
            quotas: self.quotas,
            kind: Some(self.reading.trade),
            web: self.reading.web,
            shell: self.shell,
            difficulty: self.reading.difficulty,
            cfg: self.cfg,
            choir: self.choir,
        }
    }

    /// Who still has to work (`ahead`), weighed again. `begun`: who has worked already, and
    /// knows the job.
    pub fn recast(&self, crew: &mut Crew, ahead: &[Angel], begun: &[Angel]) -> Vec<Move> {
        let lead = |a: Angel, anew: bool| match (begun.contains(&a), anew) {
            (true, _) => NEVER,
            (false, true) => ANY,
            (false, false) => CLEAR,
        };
        let mut moves = Vec::new();
        if ahead.contains(&Angel::Gabriel) {
            moves.extend(self.look(crew.gabriel.as_mut_slice(), &[], lead(Angel::Gabriel, false)));
        }
        let mut anew = false;
        if ahead.contains(&Angel::Michael) {
            let moved = self.look(crew.michael.as_mut_slice(), &[], lead(Angel::Michael, false));
            anew = !moved.is_empty();
            moves.extend(moved);
            // Whoever writes fixes, as at the start.
            if let Some(m) = crew.michael.as_ref().filter(|_| anew && self.cfg.angels.raphael == Seat::Auto) {
                crew.raphael = Some(self.scales().agent(Angel::Raphael, false, m.id()));
            }
        }
        if ahead.contains(&Angel::Raphael) {
            let moved = self.look(crew.raphael.as_mut_slice(), &[], NEVER);
            anew |= !moved.is_empty();
            moves.extend(moved);
        }
        if ahead.contains(&Angel::Remiel) {
            let wrote: Vec<Agent> = crew.michael.iter().cloned().collect();
            moves.extend(self.look(crew.remiel.as_mut_slice(), &wrote, lead(Angel::Remiel, anew)));
        }
        if ahead.contains(&Angel::Raguel) {
            let lead = lead(Angel::Raguel, anew);
            moves.extend(self.judges(crew, lead));
        }
        moves
    }

    /// From here on whoever writes must run commands. Nobody has begun: the pen passes to
    /// somebody with a shell, if there is one, and the others are chosen around it.
    pub fn needs_shell(&mut self, crew: &mut Crew) -> Vec<Move> {
        self.shell = true;
        self.recast(crew, &[Angel::Michael, Angel::Raphael, Angel::Remiel, Angel::Raguel], &[])
    }

    /// What `last` did not solve goes to somebody of another family, if one can write here,
    /// and its work to whoever did not take part in it. A seat the user fixed stays.
    pub fn other_hand(&self, crew: &mut Crew, last: NodeId) -> Vec<Move> {
        let mut moves = Vec::new();
        if let (Some(raphael), Seat::Auto) = (&mut crew.raphael, self.cfg.angels.raphael) {
            let family = self.nodes[last.index()].backend.family();
            let other = |n: &Node| n.backend.family() != family;
            let to = self.scales().another(Angel::Raphael, other).unwrap_or(raphael.id());
            if to != raphael.id() {
                let why = format!("another family than {}, which left something", last.name());
                moves.push(Move { angel: Angel::Raphael, from: raphael.id(), to, why });
                *raphael = self.scales().agent(Angel::Raphael, false, to);
            }
        }
        moves.extend(self.judges(crew, NEVER));
        moves
    }

    /// Somebody of another family to examine what `left` did not. In the demo they are all
    /// alike: another node will do.
    pub fn auditor(&self, left: NodeId) -> Option<Agent> {
        let family = self.nodes[left.index()].backend.family();
        let other = |n: &Node| match n.backend.is_mock() {
            true => n.id != left,
            false => n.backend.reads_files() && n.backend.family() != family,
        };
        let s = self.scales();
        s.another(Angel::Raguel, other).map(|id| s.agent(Angel::Raguel, false, id))
    }

    /// Somebody to look things up on the web, when it turns out that the answer is out there.
    pub fn searcher(&self) -> Result<Agent, String> {
        let s = self.scales();
        let to = s.choose(Angel::Uriel, true, 1, &[]).seats.first().copied();
        to.map(|id| s.agent(Angel::Uriel, true, id)).ok_or_else(|| s.nobody_searches())
    }

    /// Whoever judges did not take part in the work, if somebody else can.
    fn judges(&self, crew: &mut Crew, lead: f32) -> Vec<Move> {
        let doers: Vec<Agent> = match &crew.michael {
            Some(m) => crew.raphael.iter().chain([m]).cloned().collect(),
            None => crew.remiel.iter().cloned().collect(),
        };
        self.look(&mut crew.raguel, &doers, lead)
    }

    /// The seats of one archangel. One moves when who has it cannot go on, or when somebody
    /// else is ahead by `lead` points; never to a node that could not go on either.
    fn look(&self, seats: &mut [Agent], doers: &[Agent], lead: f32) -> Vec<Move> {
        let Some(angel) = seats.first().map(|a| a.angel) else { return Vec::new() };
        let (s, doers) = (self.scales(), doers.iter().collect::<Vec<_>>());
        let choice = s.choose(angel, false, seats.len(), &doers);
        let fit = |id: NodeId| choice.fits.iter().find(|f| f.node == id);
        let taken: Vec<NodeId> = seats.iter().map(Agent::id).collect();
        let free = |id: &NodeId| !taken.contains(id) && fit(*id).is_some_and(|f| f.barred.is_none());
        let mut coming: Vec<NodeId> = choice.seats.iter().copied().filter(free).collect();
        let mut moves = Vec::new();
        for seat in seats.iter_mut().filter(|a| !choice.seats.contains(&a.id())) {
            let Some(&to) = coming.first() else { break };
            let from = seat.id();
            let ahead = fit(to).map_or(0.0, |f| f.score) - fit(from).map_or(0.0, |f| f.score);
            let why = match s.cannot_go_on(seat, &doers) {
                Some(why) => format!("{} {why}", from.name()),
                None if ahead >= lead => choice.why.clone(),
                None => continue,
            };
            coming.remove(0);
            *seat = s.agent(angel, false, to);
            moves.push(Move { angel, from, to, why });
        }
        moves
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::casting::tests::{Case, left};
    use crate::{Analysis, Course, Difficulty, Kind, Size};
    use NodeId::*;

    fn reading(kind: Kind) -> Reading {
        Reading {
            course: Course::Create,
            size: Size::Normal,
            kind,
            trade: kind,
            web: kind.web(),
            difficulty: Difficulty::Medium,
            by: String::new(),
            reason: String::new(),
            place: None,
        }
    }

    /// The outlook of a mission that started with those plans.
    fn outlook<'a>(case: &'a Case, choir: &'a Choir) -> (Crew, Outlook<'a>) {
        let scales = case.scales(choir);
        let (crew, choices) = case.settle(Course::Create, Size::Normal).unwrap();
        let analysis = Analysis { standing: scales.standing(), choices };
        let casting = Casting { crew: crew.clone(), reading: reading(case.kind), analysis };
        (crew, Outlook::new(&casting, &case.nodes, &case.cfg, choir))
    }

    fn seats(c: &Crew) -> [Option<NodeId>; 5] {
        let id = |a: &Option<Agent>| a.as_ref().map(Agent::id);
        [id(&c.gabriel), id(&c.michael), id(&c.raphael), id(&c.remiel), c.raguel.first().map(Agent::id)]
    }

    const ALL: [Angel; 5] = [Angel::Gabriel, Angel::Michael, Angel::Raphael, Angel::Remiel, Angel::Raguel];

    #[test]
    fn a_plan_that_runs_out_passes_the_pen_and_the_rest_follows() {
        let (mut case, choir) = (Case::new(Kind::Dev), Choir::demo());
        case.cfg.mission.plan = Some(true);
        case.quotas = left([60, 90, 90]);
        let (mut crew, mut o) = outlook(&case, &choir);
        assert_eq!(seats(&crew), [Melchior, Melchior, Melchior, Balthasar, Balthasar].map(Some));
        assert!(o.recast(&mut crew, &ALL, &[]).is_empty(), "nothing has changed");

        o.quotas = left([1, 88, 88]);
        let moves = o.recast(&mut crew, &ALL, &[]);
        let [_, michael, raphael, remiel, raguel] = seats(&crew);
        assert_eq!((michael, raphael), (Some(Balthasar), Some(Balthasar)), "whoever writes fixes");
        assert_eq!(raguel, Some(Casper), "not codex on codex, nor a plan used up");
        assert_eq!(remiel, Some(Balthasar), "the only one who can still write here");
        let pen = moves.iter().find(|m| m.angel == Angel::Michael).unwrap();
        assert_eq!((pen.from, pen.to, pen.why.as_str()), (Melchior, Balthasar, "MELCHIOR-1 has used up its plan"));
    }

    #[test]
    fn a_plan_that_starts_again_comes_back() {
        let (mut case, choir) = (Case::new(Kind::Dev), Choir::demo());
        case.quotas = left([90, 1, 90]);
        let (mut crew, mut o) = outlook(&case, &choir);
        assert_eq!(seats(&crew)[4], Some(Casper), "codex has nothing left");
        o.quotas = left([80, 100, 88]);
        let ahead = [Angel::Raphael, Angel::Remiel, Angel::Raguel];
        let moves = o.recast(&mut crew, &ahead, &[Angel::Michael]);
        assert_eq!(seats(&crew)[3..], [Some(Balthasar), Some(Balthasar)], "{moves:?}");
        assert_eq!(seats(&crew)[1], Some(Melchior), "what is written is written");

        o.quotas = left([80, 60, 88]);
        assert!(o.recast(&mut crew, &ahead, &ahead).is_empty(), "whoever has begun goes on");
        o.quotas = left([80, 2, 88]);
        let moves = o.recast(&mut crew, &ahead, &ahead);
        assert_eq!(moves.iter().map(|m| m.angel).collect::<Vec<_>>(), [Angel::Remiel, Angel::Raguel], "{moves:?}");
    }

    #[test]
    fn a_work_that_must_be_run_goes_to_who_has_a_shell() {
        let (mut case, choir) = (Case::new(Kind::Dev), Choir::demo());
        if let magi_backends::Backend::Claude { caged, .. } = &mut case.nodes[0].backend {
            *caged = true;
        }
        let (mut crew, mut o) = outlook(&case, &choir);
        let moves = o.needs_shell(&mut crew);
        assert_eq!(moves[0].why, "MELCHIOR-1 has no shell");
        let [_, michael, raphael, remiel, raguel] = seats(&crew);
        assert_eq!((michael, raphael), (Some(Balthasar), Some(Balthasar)));
        assert_eq!(remiel, Some(Melchior), "nobody tests its own code");
        assert_ne!(raguel, Some(Balthasar));
        assert!(o.recast(&mut crew, &ALL, &[]).is_empty(), "and it stays so");

        case.quotas = left([90, 1, 90]);
        let (mut crew, mut o) = outlook(&case, &choir);
        assert!(o.needs_shell(&mut crew).is_empty(), "the only shell is on a plan used up");
    }

    #[test]
    fn what_one_family_left_goes_to_another() {
        let (mut case, choir) = (Case::new(Kind::Dev), Choir::demo());
        let (mut crew, o) = outlook(&case, &choir);
        let moves = o.other_hand(&mut crew, Melchior);
        assert_eq!((moves[0].angel, moves[0].to), (Angel::Raphael, Balthasar));
        assert_eq!(seats(&crew)[4], Some(Casper), "claude wrote and codex fixes: a third one judges");
        o.other_hand(&mut crew, Balthasar);
        assert_eq!(seats(&crew)[2], Some(Melchior), "and back, if that did not do either");

        case.cfg.angels.raphael = Seat::Melchior;
        let (mut crew, o) = outlook(&case, &choir);
        assert!(o.other_hand(&mut crew, Melchior).is_empty(), "the user fixed the seat");
    }

    #[test]
    fn what_an_auditor_left_can_be_examined_by_another_family() {
        let (mut case, choir) = (Case::new(Kind::Sec), Choir::demo());
        let auditor = |case: &Case, left| outlook(case, &choir).1.auditor(left).map(|a| (a.angel, a.id()));
        assert_eq!(auditor(&case, Casper), Some((Angel::Raguel, Balthasar)));
        let other = auditor(&case, Balthasar).unwrap().1;
        assert!(other != Balthasar);
        case.quotas = left([1, 90, 1]);
        assert_eq!(auditor(&case, Balthasar), None, "nobody else has a plan to spend");
        case.nodes[0].backend = magi_backends::Backend::Codex { model: None };
        case.quotas = left([90, 90, 1]);
        assert_eq!(auditor(&case, Balthasar), None, "another codex would say the same");
    }

    #[test]
    fn the_plans_are_read_again_only_when_it_is_time() {
        let (mut case, choir, no) = (Case::new(Kind::Dev), Choir::demo(), AtomicBool::new(false));
        case.nodes.iter_mut().for_each(|n| n.backend = magi_backends::Backend::Mock);
        case.cfg.mission.plan = Some(true);
        case.quotas = left([60, 90, 90]);
        let (_, mut o) = outlook(&case, &choir);
        assert!(!o.refresh(false, &no), "they were read a moment ago");
        assert!(o.refresh(true, &no), "somebody failed: it may be the plan");
        assert_eq!(o.quotas, left([60, 90, 90]), "without an answer the last figures stay");
        case.cfg.metatron.quota = false;
        let (_, mut o) = outlook(&case, &choir);
        assert!(!o.refresh(true, &no));
    }
}
