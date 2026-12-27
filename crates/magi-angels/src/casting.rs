//! Who carries out a request: METATRON reads it ([`crate::reading`]), the analysis weighs
//! every node for every archangel ([`crate::advantage`]), and the size decides how many
//! agents are worth their quota.
//!
//! - to create: Uriel explores, Michael plans and writes, Remiel tests, Raguel reviews,
//!   Raphael (whoever wrote) fixes; a small request gets only Michael and Raguel, a large
//!   one also a Gabriel, who plans it and splits it into parts;
//! - to test: Remiel leads, and on more than a small request a Raguel checks the report;
//! - to audit: several Raguels of different families, who then check each other's findings.

use crate::advantage::{Analysis, Choice, Scales};
use crate::choir::Choir;
use crate::reading::{self, Reading, Request, Size};
use crate::{Agent, Angel, Crew, Difficulty};
use magi_backends::quota::{self, Quota};
use magi_config::{Config, Seat};
use magi_council::Node;
use magi_router::Course;
use std::collections::BTreeMap;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// How long the CLIs have to say what is left of the plans.
const QUOTA_TIME: Duration = Duration::from_secs(8);

/// A crew and how it was chosen.
#[derive(Debug, Clone)]
pub struct Casting {
    pub crew: Crew,
    pub reading: Reading,
    pub analysis: Analysis,
}

/// Chooses the crew for a request.
pub fn cast(
    request: &Request,
    nodes: &[Node; 3],
    cfg: &Config,
    choir: &Choir,
    cancel: &AtomicBool,
) -> Result<Casting, String> {
    // The plans are read while Metatron thinks: nobody waits for them.
    let (reading, quotas) = std::thread::scope(|s| {
        let quotas = s.spawn(|| if cfg.metatron.quota { plans(nodes, cancel) } else { [None; 3] });
        let reading = reading::read(request, &choir.metatron, cancel);
        (reading, quotas.join().unwrap_or([None; 3]))
    });
    let scales = Scales { nodes, quotas, kind: Some(reading.trade), difficulty: reading.difficulty, cfg, choir };
    let (mut crew, mut choices) = settle(&scales, reading.course, reading.size)?;
    if request.explored {
        crew.uriel.clear();
        choices.retain(|c| c.angel != Angel::Uriel);
    }
    Ok(Casting { crew, reading, analysis: Analysis { standing: scales.standing(), choices } })
}

/// What the plans behind the nodes have left, each CLI asked once, side by side.
fn plans(nodes: &[Node; 3], cancel: &AtomicBool) -> [Option<Quota>; 3] {
    let mut families: BTreeMap<String, &Node> = BTreeMap::new();
    for n in nodes {
        families.entry(plan_of(n)).or_insert(n);
    }
    let read: BTreeMap<String, Option<Quota>> = std::thread::scope(|s| {
        let asked: Vec<_> = families
            .into_iter()
            .map(|(plan, n)| (plan, s.spawn(|| quota::read(&n.backend, QUOTA_TIME, Some(cancel)))))
            .collect();
        asked.into_iter().map(|(plan, h)| (plan, h.join().unwrap_or(None))).collect()
    });
    nodes.each_ref().map(|n| read.get(&plan_of(n)).copied().flatten())
}

/// Two nodes on the same subscription share what is left of it. (agy counts its models apart.)
fn plan_of(n: &Node) -> String {
    if n.backend.family() == "agy" { n.backend.key() } else { n.backend.family().to_string() }
}

/// The full crew when only the skills and the fixed seats decide.
pub(crate) fn by_skill(nodes: &[Node; 3], cfg: &Config, choir: &Choir) -> Result<Crew, String> {
    let scales = Scales { nodes, quotas: [None; 3], kind: None, difficulty: Difficulty::Medium, cfg, choir };
    settle(&scales, Course::Create, Size::Large).map(|(crew, _)| crew)
}

/// Gives out the archangels a course needs, in the order in which one choice depends on
/// another: whoever tests and reviews is chosen knowing who wrote.
fn settle(s: &Scales, course: Course, size: Size) -> Result<(Crew, Vec<Choice>), String> {
    let a = s.cfg.angels.bounded();
    check_fixed_seats(s, course)?;
    let mut choices: Vec<Choice> = Vec::new();
    let mut give = |angel: Angel, wanted: usize, doers: &[&Agent]| -> Vec<Agent> {
        if wanted == 0 {
            return Vec::new();
        }
        let mut choice = s.choose(angel, wanted, doers);
        if course == Course::Audit {
            choice.job = "audits";
        }
        let agents: Vec<Agent> = choice.seats.iter().map(|id| s.agent(angel, *id)).collect();
        if let Some(a) = agents.first().filter(|a| !a.is_mock()) {
            choice.why.push_str(&format!(" · {} effort", a.node.effort));
        }
        choices.push(choice);
        agents
    };

    let (small, large) = (size == Size::Small, size == Size::Large);
    let mut crew = Crew { rounds: 1, parts: 1, ..Crew::empty() };
    match course {
        Course::Create => {
            let scouts = if large { a.scouts } else { a.scouts.min(1) };
            crew.uriel = give(Angel::Uriel, if small { 0 } else { scouts.into() }, &[]);
            // Work in one piece is planned by whoever writes it: a separate plan is one more
            // call, usually to the same model, which then reads the same files again.
            let plans = s.cfg.mission.plan.unwrap_or(large);
            crew.gabriel = give(Angel::Gabriel, plans.into(), &[]).pop();
            let michael = give(Angel::Michael, 1, &[]).pop().ok_or(NO_WRITER)?;
            let raphael = match s.cfg.angels.raphael {
                Seat::Auto => Agent { angel: Angel::Raphael, ..s.agent(Angel::Raphael, michael.id()) },
                _ => give(Angel::Raphael, 1, &[]).pop().ok_or(NO_WRITER)?,
            };
            crew.remiel = give(Angel::Remiel, (a.tests && !small).into(), &[&michael]).pop();
            let reviewers = if large { a.reviewers } else { 1 };
            crew.raguel = give(Angel::Raguel, reviewers.into(), &[&michael, &raphael]);
            crew.michael = Some(michael);
            crew.raphael = Some(raphael);
            crew.rounds = s.cfg.mission.rounds();
            crew.parts = if large { a.parts } else { 1 };
        }
        Course::Test => {
            crew.uriel = give(Angel::Uriel, if large { a.scouts.min(1).into() } else { 0 }, &[]);
            let remiel = give(Angel::Remiel, 1, &[]).pop().ok_or(NO_WRITER)?;
            crew.raguel = give(Angel::Raguel, (!small).into(), &[&remiel]);
            crew.remiel = Some(remiel);
        }
        Course::Audit => {
            let auditors = if large { a.auditors } else { a.auditors.min(2) };
            crew.raguel = give(Angel::Raguel, auditors.into(), &[]);
            // Whoever audits reads the project: a node that cannot is of no use here.
            crew.raguel.retain(|r| r.node.backend.reads_files() || r.is_mock());
            if crew.raguel.is_empty() {
                return Err("no node can read the project: an audit needs claude, codex or agy".into());
            }
        }
    }
    Ok((crew, choices))
}

const NO_WRITER: &str = "no node can write: at least one needs claude, codex or a local model, which stay in the working copy";

/// A seat fixed on a node that cannot do the job is an error to correct, not to work around.
fn check_fixed_seats(s: &Scales, course: Course) -> Result<(), String> {
    for angel in Angel::ALL {
        let Some(id) = crate::choir::seat(s.cfg.angels.seat(angel)) else { continue };
        let n = &s.nodes[id.index()];
        if !n.backend.joins_missions() {
            return Err(format!(
                "[angels] {} is {}, but {} takes no part in missions without its cage: use \"auto\", another node or agy_in_missions",
                angel.key(),
                n.id.name(),
                n.backend.label()
            ));
        }
    }
    if !course.writes() {
        return Ok(());
    }
    for angel in Angel::ALL.into_iter().filter(|x| x.writes()) {
        let Some(id) = crate::choir::seat(s.cfg.angels.seat(angel)) else { continue };
        let n = &s.nodes[id.index()];
        if !n.backend.can_edit() && !n.backend.writes_through_magi() && !n.backend.is_mock() {
            return Err(format!(
                "[angels] {} is {}, but {} cannot be kept inside the working copy: use \"auto\" or a node with claude or codex",
                angel.key(),
                n.id.name(),
                n.backend.label()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::Kind;
    use NodeId::*;
    use magi_backends::{Backend, Hold, Probe};
    use magi_config::Skill;
    use magi_council::NodeId;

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
            Backend::Agy { model: None, hold: Hold::Cage },
        ])
    }

    /// Percent left of each plan.
    fn left(percent: [u8; 3]) -> [Option<Quota>; 3] {
        percent.map(|p| Some(Quota { hours: Some(100 - p), week: Some(0) }))
    }

    struct Case {
        nodes: [Node; 3],
        quotas: [Option<Quota>; 3],
        kind: Kind,
        cfg: Config,
    }

    impl Case {
        fn new(kind: Kind) -> Case {
            Case { nodes: usual(), quotas: [None; 3], kind, cfg: Config::default() }
        }

        fn settle(&self, course: Course, size: Size) -> Result<(Crew, Vec<Choice>), String> {
            let choir = Choir::demo();
            let scales = Scales {
                nodes: &self.nodes,
                quotas: self.quotas,
                kind: Some(self.kind),
                difficulty: Difficulty::Medium,
                cfg: &self.cfg,
                choir: &choir,
            };
            settle(&scales, course, size)
        }

        fn crew(&self, course: Course, size: Size) -> Crew {
            self.settle(course, size).unwrap().0
        }
    }

    fn ids(agents: &[Agent]) -> Vec<NodeId> {
        agents.iter().map(Agent::id).collect()
    }

    fn who(a: &Option<Agent>) -> Option<NodeId> {
        a.as_ref().map(Agent::id)
    }

    #[test]
    fn each_trade_goes_to_whoever_has_the_advantage() {
        let c = Case::new(Kind::Dev).crew(Course::Create, Size::Normal);
        assert_eq!(ids(&c.uriel), [Casper]);
        assert_eq!((who(&c.gabriel), who(&c.michael), who(&c.raphael)), (None, Some(Melchior), Some(Melchior)));
        assert_eq!((who(&c.remiel), ids(&c.raguel)), (Some(Balthasar), vec![Balthasar]));
        assert!(!c.same_family());
        let large = Case::new(Kind::Dev).crew(Course::Create, Size::Large);
        assert_eq!(who(&large.gabriel), Some(Melchior), "work in several parts is planned first");
    }

    #[test]
    fn a_plan_running_out_moves_the_pen() {
        let mut case = Case::new(Kind::Dev);
        case.quotas = left([12, 90, 90]);
        let (crew, choices) = case.settle(Course::Create, Size::Normal).unwrap();
        assert_eq!(who(&crew.michael), Some(Balthasar), "claude would stop halfway");
        assert_eq!(ids(&crew.raguel), [Casper], "codex does not review itself, claude rests");
        let michael = choices.iter().find(|c| c.angel == Angel::Michael).unwrap();
        assert!(michael.why.contains("MELCHIOR −3 plan at 12%"), "{}", michael.why);

        case.quotas = left([1, 1, 90]);
        let crew = case.crew(Course::Create, Size::Normal);
        assert!(crew.michael.is_some(), "with every writer's plan used up, somebody still tries");
        assert_eq!(ids(&crew.uriel), [Casper]);
    }

    #[test]
    fn nobody_tests_its_own_code_if_another_can() {
        // A bug to fix, and codex is on its feet: it writes, so claude writes the tests.
        let mut case = Case::new(Kind::Fix);
        case.quotas = left([50, 95, 90]);
        let crew = case.crew(Course::Create, Size::Normal);
        assert_eq!(who(&crew.michael), Some(Balthasar), "even on a fix: the fuller plan");
        assert_eq!(who(&crew.remiel), Some(Melchior));
        assert_eq!(ids(&crew.raguel), [Melchior]);
    }

    #[test]
    fn closed_seats_stay_closed_whatever_the_score() {
        let mut case = Case::new(Kind::Trv);
        let skill = |n| Skill { plan: n, code: n, review: n, ..Default::default() };
        case.cfg.skills.insert("agy".into(), skill(10));
        case.cfg.skills.insert("codex".into(), skill(1));
        case.cfg.mission.plan = Some(true);
        let (crew, choices) = case.settle(Course::Create, Size::Normal).unwrap();
        assert_eq!((who(&crew.gabriel), who(&crew.michael)), (Some(Casper), Some(Melchior)), "agy plans, never writes");
        assert_eq!(ids(&crew.raguel), [Casper], "claude does not review claude");
        let analysis = Analysis { standing: Vec::new(), choices };
        let closed = analysis.closed();
        assert_eq!(closed, ["CASPER may not write files here", "MELCHIOR is of the same family as MICHAEL"]);
    }

    #[test]
    fn the_size_decides_how_many_agents_work() {
        let count = |size, case: &Case| {
            let c = case.crew(Course::Create, size);
            (c.uriel.len(), c.gabriel.is_some(), c.remiel.is_some(), c.raguel.len(), c.parts)
        };
        let mut case = Case::new(Kind::Dev);
        assert_eq!(count(Size::Small, &case), (0, false, false, 1, 1));
        assert_eq!(count(Size::Normal, &case), (1, false, true, 1, 1), "whoever writes it plans it");
        assert_eq!(count(Size::Large, &case), (2, true, true, 2, 3));
        case.cfg.angels.scouts = 0;
        case.cfg.angels.tests = false;
        case.cfg.angels.reviewers = 1;
        case.cfg.mission.plan = Some(false);
        assert_eq!(count(Size::Large, &case), (0, false, false, 1, 3));
        case.cfg.mission.plan = Some(true);
        assert_eq!(count(Size::Small, &case), (0, true, false, 1, 1), "a plan apart, for who wants it");
    }

    #[test]
    fn nobody_explores_what_is_empty_or_already_known() {
        let (nodes, cfg, choir) =
            (usual().map(|n| Node { backend: Backend::Mock, ..n }), Config::default(), Choir::demo());
        let scouts = |explored| {
            let request =
                Request { text: "an app for recipes", project: "0 files", asked: None, explored, itself: false };
            let c = cast(&request, &nodes, &cfg, &choir, &AtomicBool::new(false)).unwrap();
            (c.crew.uriel.len(), c.analysis.choices.iter().any(|x| x.angel == Angel::Uriel))
        };
        assert_eq!((scouts(false), scouts(true)), ((1, true), (0, false)));
    }

    #[test]
    fn a_test_and_an_audit_call_other_crews() {
        let test = Case::new(Kind::Tst);
        let c = test.crew(Course::Test, Size::Normal);
        assert_eq!((who(&c.michael), who(&c.remiel), ids(&c.raguel)), (None, Some(Balthasar), vec![Melchior]));
        assert!(c.gabriel.is_none() && c.raphael.is_none() && c.rounds == 1);
        assert!(test.crew(Course::Test, Size::Small).raguel.is_empty());

        let audit = Case::new(Kind::Sec);
        let c = audit.crew(Course::Audit, Size::Large);
        assert_eq!(ids(&c.raguel), [Balthasar, Melchior, Casper], "three families, the best at finding bugs first");
        assert_eq!(c.all().count(), 3, "nobody writes in an audit");
        assert_eq!(audit.crew(Course::Audit, Size::Small).raguel.len(), 2, "somebody must check the findings");
        assert_eq!(audit.settle(Course::Audit, Size::Small).unwrap().1[0].job, "audits");
        let mut readers = Case::new(Kind::Sec);
        readers.nodes[0].backend = Backend::Ollama { model: "x".into() };
        readers.nodes[1].backend = Backend::Agy { model: None, hold: Hold::Cage };
        assert_eq!(ids(&readers.crew(Course::Audit, Size::Large).raguel), [Balthasar, Casper], "only who reads files");
    }

    #[test]
    fn agy_without_a_cage_stays_out_of_missions() {
        let mut case = Case::new(Kind::Dev);
        case.nodes[2].backend = Backend::Agy { model: None, hold: Hold::Council };
        for course in [Course::Create, Course::Test, Course::Audit] {
            assert_eq!(case.crew(course, Size::Large).angels_of(Casper), [], "{course:?}");
        }
        let mut free = Case::new(Kind::Dev);
        free.nodes[2].backend = Backend::Agy { model: None, hold: Hold::Missions };
        assert!(!free.crew(Course::Create, Size::Large).angels_of(Casper).is_empty(), "the user let it in");
        case.cfg.angels.raguel = Seat::Casper;
        for course in [Course::Create, Course::Audit] {
            assert!(case.settle(course, Size::Small).unwrap_err().contains("without its cage"), "{course:?}");
        }
    }

    #[test]
    fn whoever_fixes_is_judged_by_a_third_family() {
        let mut case = Case::new(Kind::Dev);
        case.cfg.angels.raphael = Seat::Balthasar;
        let crew = case.crew(Course::Create, Size::Large);
        assert_eq!((who(&crew.michael), who(&crew.raphael)), (Some(Melchior), Some(Balthasar)));
        assert_eq!(ids(&crew.raguel), [Casper]);
    }

    #[test]
    fn fixed_seats_stay_and_missing_clis_never_sit() {
        let mut case = Case::new(Kind::Dev);
        case.cfg.angels.michael = Seat::Balthasar;
        case.cfg.angels.uriel = Seat::Casper;
        let crew = case.crew(Course::Create, Size::Large);
        assert_eq!((who(&crew.michael), ids(&crew.uriel)), (Some(Balthasar), vec![Casper, Casper]));
        case.cfg.angels.remiel = Seat::Casper;
        let err = case.settle(Course::Create, Size::Small).unwrap_err();
        assert!(err.contains("remiel") && err.contains("cannot be kept inside"), "{err}");
        assert!(case.settle(Course::Audit, Size::Small).is_ok(), "nobody writes in an audit");

        let mut only_claude = Case::new(Kind::Dev);
        only_claude.nodes = nodes([
            Backend::Claude { model: Some("opus".into()) },
            Backend::Claude { model: Some("haiku".into()) },
            Backend::Mock,
        ]);
        let crew = only_claude.crew(Course::Create, Size::Large);
        assert_eq!(ids(&crew.raguel), [Balthasar], "another model of the family beats whoever wrote");
        assert!(crew.same_family());
        assert_eq!(crew.angels_of(Casper), [], "nobody is played by a missing CLI");

        let local = || Backend::Ollama { model: "x".into() };
        let mut alone = Case::new(Kind::Dev);
        alone.nodes = nodes([local(), local(), local()]);
        let crew = alone.crew(Course::Create, Size::Large);
        assert!(crew.michael.is_some() && crew.remiel.is_some(), "a local model writes through magi");
        assert!(crew.uriel.is_empty(), "but it cannot explore by itself");
        let mut nobody = Case::new(Kind::Dev);
        nobody.nodes = nodes([Backend::Agy { model: None, hold: Hold::Cage }, Backend::Mock, Backend::Mock]);
        assert!(nobody.settle(Course::Create, Size::Small).unwrap_err().contains("no node can write"));
    }

    #[test]
    fn the_table_shows_scores_plans_and_reasons() {
        let mut case = Case::new(Kind::Dev);
        case.quotas = left([71, 85, 92]);
        case.cfg.mission.plan = Some(true);
        let choir = Choir::demo();
        let scales = Scales {
            nodes: &case.nodes,
            quotas: case.quotas,
            kind: Some(case.kind),
            difficulty: Difficulty::Medium,
            cfg: &case.cfg,
            choir: &choir,
        };
        let (_, choices) = settle(&scales, Course::Create, Size::Normal).unwrap();
        let analysis = Analysis { standing: scales.standing(), choices };
        let lines = analysis.lines(80);
        assert!(lines.iter().all(|l| l.chars().count() <= 80), "{lines:#?}");
        let at = |name: &str| lines.iter().position(|l| l.starts_with(name));
        assert!(lines[0].contains("MELCHIOR-1") && lines[1].contains("claude opus"), "{lines:#?}");
        assert!(lines[2].starts_with("plan left") && lines[2].contains("71% (5 h)"), "{lines:#?}");
        let gabriel = at("GABRIEL plans").unwrap();
        assert!(lines[gabriel].contains("● 10") && lines[gabriel].ends_with("+2 over CASPER"), "{lines:#?}");
        assert_eq!(lines[gabriel + 1].trim(), "+1 good at dev", "the other reasons go below");
        assert!(lines[at("MICHAEL writes").unwrap()].contains('–'));
        assert!(lines.last().unwrap().contains("same family as MICHAEL"));
        assert_eq!(at("RAPHAEL"), None, "whoever wrote fixes: nothing to weigh");
        assert!(analysis.lines(200)[gabriel].ends_with("+2 over CASPER · +1 good at dev · medium effort"));
    }

    /// The example in the documents is what the code prints, not what somebody remembers of it.
    #[test]
    fn the_documents_show_the_table_the_code_makes() {
        let mut case = Case::new(Kind::Dev);
        let week = |used| Some(Quota { hours: Some(0), week: Some(used) });
        case.quotas = [left([71; 3])[0], week(15), week(8)];
        let probe = Probe {
            programs: ["claude", "codex", "agy"].map(String::from).to_vec(),
            cage: true,
            ..Default::default()
        };
        let choir = Choir::assemble(&case.cfg, &probe, &case.nodes);
        let scales = Scales {
            nodes: &case.nodes,
            quotas: case.quotas,
            kind: Some(case.kind),
            difficulty: Difficulty::Medium,
            cfg: &case.cfg,
            choir: &choir,
        };
        let (_, choices) = settle(&scales, Course::Create, Size::Normal).unwrap();
        let table = Analysis { standing: scales.standing(), choices }.lines(110).join("\n");
        for doc in ["README.md", "docs/SKILLS.md"] {
            let text = std::fs::read_to_string(format!("{}/../../{doc}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert!(text.contains(&table), "{doc} should show:\n{table}");
        }
    }
}
