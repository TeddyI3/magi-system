//! Who carries out a request: METATRON reads it ([`crate::reading`]), the analysis weighs
//! every node for every archangel ([`crate::advantage`]), and the size decides how many
//! agents are worth their quota.
//!
//! - to create: Uriel explores, Gabriel plans, Michael writes, Remiel tests, Raguel
//!   reviews, Raphael (whoever wrote) fixes; a small request gets only Michael and Raguel;
//!   when the answer is outside the project, a Uriel goes on the web: without one a
//!   research does not even start;
//! - to test: Remiel leads, and on more than a small request a Raguel checks the report;
//! - to audit: several Raguels of different families, who then check each other's findings.

use crate::advantage::{Analysis, Choice, SEARCHES, Scales};
use crate::choir::Choir;
use crate::reading::{self, Reading, Request, Size};
use crate::{Agent, Angel, Crew, Difficulty, Entry, Web};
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
    let (mut reading, quotas) = std::thread::scope(|s| {
        let quotas = s.spawn(|| if cfg.metatron.quota { plans(nodes, cancel) } else { [None; 3] });
        let reading = reading::read(request, &choir.metatron, cancel);
        (reading, quotas.join().unwrap_or([None; 3]))
    });
    // What an earlier mission found comes along: the web only if the request cannot do without.
    if request.recalled && reading.web == Web::Useful {
        reading.web = Web::No;
    }
    let scales = Scales {
        nodes,
        quotas,
        kind: Some(reading.trade),
        course: reading.course,
        web: reading.web,
        shell: false,
        difficulty: reading.difficulty,
        cfg,
        choir,
    };
    let (mut crew, mut choices) = settle(&scales, reading.course, reading.size)?;
    if request.explored {
        crew.uriel.clear();
        choices.retain(|c| c.angel != Angel::Uriel || c.job == SEARCHES);
    }
    Ok(Casting { crew, reading, analysis: Analysis { standing: scales.standing(), choices } })
}

/// Who answers a question, and why: whoever reads best, or whoever designs best when it takes
/// some thought; on the web, whoever searches best. `quotas`: the plans, as far as they are
/// known (a question does not wait for them). `failed`: who has tried in vain; whoever is on
/// the same plan would too.
pub fn answerer(
    entry: &Entry,
    nodes: &[Node; 3],
    cfg: &Config,
    choir: &Choir,
    quotas: [Option<Quota>; 3],
    failed: Option<&Agent>,
) -> Result<(Agent, String), String> {
    let (angel, difficulty) =
        if entry.hard { (Angel::Gabriel, Difficulty::Medium) } else { (Angel::Uriel, Difficulty::Easy) };
    let angel = if entry.web { Angel::Uriel } else { angel };
    let scales = Scales {
        nodes,
        quotas,
        kind: None,
        course: Course::Create,
        web: Web::No,
        shell: false,
        difficulty,
        cfg,
        choir,
    };
    let choice = scales.choose(angel, entry.web, if failed.is_some() { nodes.len() } else { 1 }, &[]);
    let other = |a: &Agent| failed.is_none_or(|f| plan_of(&a.node) != plan_of(&f.node));
    let best = choice.seats.iter().map(|id| scales.agent(angel, entry.web, *id)).find(other);
    // A model that opens no file can answer too: it knows their names, and says what it could
    // not check.
    let blind = || nodes.iter().filter(|n| !n.backend.is_mock()).map(|n| scales.agent(angel, false, n.id)).find(other);
    let found = match best {
        Some(agent) => Some((agent, choice.why)),
        None if entry.web => return Err(scales.nobody_searches()),
        None => blind().map(|agent| (agent, "nobody who opens files is free".to_string())),
    };
    let (mut agent, why) = found.ok_or("no node can answer: see magi --nodes")?;
    // Somebody is waiting for it at the prompt: the time of an answer, not of a mission.
    agent.node.timeout = Duration::from_secs(cfg.timeout_secs);
    Ok((agent, failed.map_or(why, |f| format!("in place of {}, which failed", f.id().name()))))
}

/// What the plans behind the nodes have left, each CLI asked once, side by side.
pub fn plans(nodes: &[Node; 3], cancel: &AtomicBool) -> [Option<Quota>; 3] {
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
    let scales = Scales {
        nodes,
        quotas: [None; 3],
        kind: None,
        course: Course::Create,
        web: Web::No,
        shell: false,
        difficulty: Difficulty::Medium,
        cfg,
        choir,
    };
    settle(&scales, Course::Create, Size::Large).map(|(crew, _)| crew)
}

/// Gives out the archangels a course needs, in the order in which one choice depends on
/// another: whoever tests and reviews is chosen knowing who wrote.
fn settle(s: &Scales, course: Course, size: Size) -> Result<(Crew, Vec<Choice>), String> {
    let a = s.cfg.angels.bounded();
    check_fixed_seats(s, course)?;
    let mut choices: Vec<Choice> = Vec::new();
    let mut seat = |angel: Angel, abroad: bool, wanted: usize, doers: &[&Agent]| -> Vec<Agent> {
        if wanted == 0 {
            return Vec::new();
        }
        let mut choice = s.choose(angel, abroad, wanted, doers);
        if course == Course::Audit {
            choice.job = "audits";
        }
        let agents: Vec<Agent> = choice.seats.iter().map(|id| s.agent(angel, abroad, *id)).collect();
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
            // When the answer is out there, one look at the project is enough.
            let scouts = if large && s.web != Web::Needed { a.scouts } else { a.scouts.min(1) };
            let searchers = match s.web {
                Web::Needed if large => a.scouts.max(1),
                Web::Needed => 1,
                Web::Useful => a.scouts.min((!small).into()),
                Web::No => 0,
            };
            let mut uriels = |abroad, wanted: u8| seat(Angel::Uriel, abroad, wanted.into(), &[]);
            crew.uriel = uriels(false, if small { 0 } else { scouts });
            crew.abroad = uriels(true, searchers);
            if s.web == Web::Needed && crew.abroad.is_empty() {
                return Err(s.nobody_searches());
            }
            let mut give = |angel, wanted, doers: &[&Agent]| seat(angel, false, wanted, doers);
            let plans = s.cfg.mission.plan.unwrap_or(large || s.web == Web::Needed);
            crew.gabriel = give(Angel::Gabriel, plans.into(), &[]).pop();
            let michael = give(Angel::Michael, 1, &[]).pop().ok_or(NO_WRITER)?;
            let raphael = match s.cfg.angels.raphael {
                Seat::Auto => s.agent(Angel::Raphael, false, michael.id()),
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
            let mut give = |angel, wanted, doers: &[&Agent]| seat(angel, false, wanted, doers);
            crew.uriel = give(Angel::Uriel, if large { a.scouts.min(1).into() } else { 0 }, &[]);
            let remiel = give(Angel::Remiel, 1, &[]).pop().ok_or(NO_WRITER)?;
            crew.raguel = give(Angel::Raguel, (!small).into(), &[&remiel]);
            crew.remiel = Some(remiel);
        }
        Course::Audit => {
            let auditors = if large { a.auditors } else { a.auditors.min(2) };
            crew.raguel = seat(Angel::Raguel, false, auditors.into(), &[]);
            // Whoever audits reads the project: a node that cannot is of no use here.
            crew.raguel.retain(|r| r.node.backend.reads_files() || r.is_mock());
            if crew.raguel.is_empty() {
                return Err("no node can read the project: an audit needs claude, codex or agy".into());
            }
        }
    }
    Ok((crew, choices))
}

const NO_WRITER: &str =
    "no node can write: at least one needs claude, codex or a local model, which stay in the working copy";

/// A seat fixed on a node that cannot do the job is an error to correct, not to work around.
fn check_fixed_seats(s: &Scales, course: Course) -> Result<(), String> {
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
    use magi_backends::{Backend, Probe, Tools};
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
            Backend::Claude { model: Some("opus".into()), caged: false },
            Backend::Codex { model: None },
            Backend::Agy { model: None, caged: true },
        ])
    }

    /// Percent left of each plan.
    pub(crate) fn left(percent: [u8; 3]) -> [Option<Quota>; 3] {
        percent.map(|p| Some(Quota { hours: Some(100 - p), week: Some(0), ..Default::default() }))
    }

    pub(crate) struct Case {
        pub nodes: [Node; 3],
        pub quotas: [Option<Quota>; 3],
        pub kind: Kind,
        web: Web,
        difficulty: Difficulty,
        pub cfg: Config,
    }

    impl Case {
        pub fn new(kind: Kind) -> Case {
            Case {
                nodes: usual(),
                quotas: [None; 3],
                kind,
                difficulty: Difficulty::Medium,
                web: kind.web(),
                cfg: Config::default(),
            }
        }

        pub fn scales<'a>(&'a self, choir: &'a Choir) -> Scales<'a> {
            Scales {
                nodes: &self.nodes,
                quotas: self.quotas,
                course: Course::Create,
                kind: Some(self.kind),
                web: self.web,
                shell: false,
                difficulty: self.difficulty,
                cfg: &self.cfg,
                choir,
            }
        }

        pub fn settle(&self, course: Course, size: Size) -> Result<(Crew, Vec<Choice>), String> {
            settle(&Scales { course, ..self.scales(&Choir::demo()) }, course, size)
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
    fn agy_reviews_at_medium_and_audits_as_long_as_the_request_deserves() {
        let mut case = Case::new(Kind::Dev);
        case.difficulty = Difficulty::Hard;
        let efforts = |case: &Case, course| -> Vec<(NodeId, String)> {
            case.crew(course, Size::Large).raguel.iter().map(|a| (a.id(), a.node.effort.clone())).collect()
        };
        let at = |id, effort: &str| (id, effort.to_string());
        assert_eq!(efforts(&case, Course::Create), [at(Balthasar, "high"), at(Casper, "medium")]);
        assert_eq!(efforts(&case, Course::Audit)[1], at(Casper, "high"));
        case.cfg.mission.effort = "high".into();
        assert_eq!(efforts(&case, Course::Create)[1], at(Casper, "high"), "unless the user says so");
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
        let scouts = |text, explored, recalled| {
            let request = Request { text, project: "0 files", asked: None, explored, recalled, itself: false };
            let c = cast(&request, &nodes, &cfg, &choir, &AtomicBool::new(false)).unwrap();
            let shown = c.analysis.choices.iter().filter(|x| x.angel == Angel::Uriel).count();
            assert_eq!(shown, c.crew.uriel.len() + c.crew.abroad.len(), "the table shows who works");
            (c.crew.uriel.len(), c.crew.abroad.len(), c.crew.gabriel.is_some())
        };
        assert_eq!(scouts("an app for recipes", false, false), (1, 0, false));
        assert_eq!(scouts("an app for recipes", true, false), (0, 0, false), "the writer also plans");
        let study = "research the best formats for recipes";
        assert_eq!(scouts(study, true, false), (0, 1, true), "an empty folder says nothing about the world");
        assert_eq!(scouts(study, true, true), (0, 1, true), "a research goes back to the sources");
        let notes = "learn how recipes are written";
        assert_eq!((scouts(notes, true, false).1, scouts(notes, true, true).1), (1, 0), "already brought");
    }

    #[test]
    fn a_research_sends_somebody_on_the_web() {
        let count = |kind, size, scouts| {
            let mut case = Case::new(kind);
            case.cfg.angels.scouts = scouts;
            let c = case.crew(Course::Create, size);
            assert!(c.abroad.iter().all(|a| a.abroad && a.tools() == Tools::Web));
            (c.uriel.len(), c.abroad.len())
        };
        assert_eq!(count(Kind::Res, Size::Small, 2), (0, 1), "without the web there is no answer");
        assert_eq!(count(Kind::Res, Size::Normal, 2), (1, 1));
        assert_eq!(count(Kind::Res, Size::Large, 2), (1, 2));
        assert_eq!(count(Kind::Res, Size::Large, 0), (0, 1));
        assert_eq!(count(Kind::Rnd, Size::Small, 2), (0, 0), "useful, not needed");
        assert_eq!(count(Kind::Rnd, Size::Large, 2), (2, 1));
        assert_eq!(count(Kind::Rnd, Size::Large, 0), (0, 0), "the user wants no scouts");
        assert_eq!(count(Kind::Dev, Size::Large, 2), (2, 0));

        let mut case = Case::new(Kind::Res);
        case.quotas = left([90, 90, 1]);
        let (crew, choices) = case.settle(Course::Create, Size::Normal).unwrap();
        assert_ne!(ids(&crew.abroad), [Casper], "a search on a plan used up only fails");
        assert_eq!(choices.iter().filter(|c| c.job == SEARCHES).count(), 1);
    }

    #[test]
    fn a_question_goes_to_whoever_answers_it_best() {
        let (cfg, choir) = (Config::default(), Choir::demo());
        let asked = |web, hard| Entry { web, hard, ..Entry::question() };
        let who = |nodes: &[Node; 3], entry: &Entry, quotas, failed: Option<&Agent>| {
            answerer(entry, nodes, &cfg, &choir, quotas, failed).map(|(a, why)| (a.angel, a.id(), why))
        };
        let (angel, id, _) = who(&usual(), &asked(false, false), [None; 3], None).unwrap();
        assert_eq!((angel, id), (Angel::Uriel, Casper), "whoever reads best");
        let (angel, id, _) = who(&usual(), &asked(false, true), [None; 3], None).unwrap();
        assert_eq!((angel, id), (Angel::Gabriel, Melchior), "some thought: whoever designs best");
        let (angel, id, _) = who(&usual(), &asked(false, true), left([1, 90, 90]), None).unwrap();
        assert!(angel == Angel::Gabriel && id != Melchior, "a plan that is used up answers nobody");

        let first = answerer(&asked(false, false), &usual(), &cfg, &choir, [None; 3], None).unwrap().0;
        assert_eq!(first.node.timeout, Duration::from_secs(cfg.timeout_secs), "somebody waits at the prompt");
        let (_, id, why) = who(&usual(), &asked(false, false), [None; 3], Some(&first)).unwrap();
        assert!(id != Casper && why == "in place of CASPER-3, which failed", "{why}");

        // Only a command without files: it answers all the same, but it does not go on the web.
        let argv = vec!["llm".to_string()];
        let cmd =
            Backend::Cmd { name: "llm".into(), spec: magi_backends::CommandSpec { argv, stdin: true, local: true } };
        let blind = nodes([Backend::Mock, cmd, Backend::Mock]);
        assert_eq!(who(&blind, &asked(false, false), [None; 3], None).unwrap().1, Balthasar);
        assert!(who(&blind, &asked(true, false), [None; 3], None).is_err());
    }

    #[test]
    fn a_research_without_anybody_for_the_web_does_not_start() {
        let mut case = Case::new(Kind::Res);
        case.nodes[0].backend = Backend::Ollama { model: "x".into() };
        case.quotas = left([100, 0, 1]);
        // Not a whole number of hours, so the clock is never a minute off while testing.
        let soon = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64 + 5400;
        case.quotas[1] = Some(Quota { hours_end: Some(soon), ..case.quotas[1].unwrap() });
        let err = case.settle(Course::Create, Size::Small).unwrap_err();
        assert!(
            err.starts_with("this request needs the web") && err.contains("MELCHIOR cannot search the web"),
            "{err}"
        );
        let again = case.quotas[1].unwrap().starts_again_label(soon - 5400).unwrap();
        assert!(err.contains(&format!("BALTHASAR has used up its plan (it starts again at {again})")), "{err}");
        assert!(err.ends_with("CASPER has used up its plan"), "{err}");
        case.web = Web::Useful;
        assert!(case.crew(Course::Create, Size::Normal).abroad.is_empty(), "useful: the work goes on without");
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
        assert_eq!(ids(&c.raguel), [Melchior, Casper, Balthasar], "three families, whoever accepts to audit first");
        assert_eq!(c.all().count(), 3, "nobody writes in an audit");
        let two = audit.crew(Course::Audit, Size::Small).raguel;
        assert_eq!(ids(&two), [Melchior, Casper], "somebody must check the findings");
        assert_eq!(audit.settle(Course::Audit, Size::Small).unwrap().1[0].job, "audits");
        let mut readers = Case::new(Kind::Sec);
        readers.nodes[0].backend = Backend::Ollama { model: "x".into() };
        readers.nodes[1].backend = Backend::Agy { model: None, caged: true };
        assert_eq!(ids(&readers.crew(Course::Audit, Size::Large).raguel), [Balthasar, Casper], "only who reads files");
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
            Backend::Claude { model: Some("opus".into()), caged: false },
            Backend::Claude { model: Some("haiku".into()), caged: false },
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
        nobody.nodes = nodes([Backend::Agy { model: None, caged: true }, Backend::Mock, Backend::Mock]);
        assert!(nobody.settle(Course::Create, Size::Small).unwrap_err().contains("no node can write"));
    }

    #[test]
    fn the_table_shows_scores_plans_and_reasons() {
        let mut case = Case::new(Kind::Dev);
        case.quotas = left([71, 85, 92]);
        case.cfg.mission.plan = Some(true);
        let choir = Choir::demo();
        let scales = case.scales(&choir);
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
        let week = |used| Some(Quota { hours: Some(0), week: Some(used), ..Default::default() });
        case.quotas = [left([71; 3])[0], week(15), week(8)];
        let probe =
            Probe { programs: ["claude", "codex", "agy"].map(String::from).to_vec(), cage: true, ..Default::default() };
        let choir = Choir::assemble(&case.cfg, &probe, &case.nodes);
        let scales = case.scales(&choir);
        let (_, choices) = settle(&scales, Course::Create, Size::Normal).unwrap();
        let table = Analysis { standing: scales.standing(), choices }.lines(110).join("\n");
        for doc in ["README.md", "docs/SKILLS.md"] {
            let text = std::fs::read_to_string(format!("{}/../../{doc}", env!("CARGO_MANIFEST_DIR"))).unwrap();
            assert!(text.contains(&table), "{doc} should show:\n{table}");
        }
    }
}
