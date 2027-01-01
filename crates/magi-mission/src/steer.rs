//! The helm of a mission: what happens between one phase and the next. What an archangel
//! lacks is provided ([`crate::needs`]), whoever cannot go on gives its seat to somebody
//! else ([`magi_angels::Outlook`]), and a work that was not approved can be taken up again
//! where it stopped. No model decides any of this: magi does, and the user.

use crate::audit::Extent;
use crate::flow::Flow;
use crate::needs::{self, GO_ON, How, LOOK, Lack, Question, REFUSED, Settled, Voice};
use crate::scout::MISSING;
use crate::{Event, Left, Phase, Report};
use magi_angels::{Agent, Angel, Move, Outlook};
use magi_council::NodeId;
use std::sync::atomic::Ordering;
use std::sync::{MutexGuard, PoisonError};

impl<'a> Flow<'a> {
    fn outlook(&self) -> MutexGuard<'_, Outlook<'a>> {
        self.outlook.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Before somebody starts: a plan may have run out meanwhile, or started again. The plans
    /// are read again only when the figures are old, or somebody has just failed.
    pub(crate) fn look_again(&self, r: &mut Report, ahead: &[Angel]) {
        let mut outlook = self.outlook();
        if !outlook.refresh(self.doubt.swap(false, Ordering::Relaxed), self.cancel) {
            return;
        }
        let worked = [
            (Angel::Michael, !r.said.is_empty()),
            (Angel::Remiel, r.trial.is_some()),
            (Angel::Raguel, !r.reviews.is_empty()),
        ];
        let begun: Vec<Angel> = worked.into_iter().filter(|(_, yes)| *yes).map(|(a, _)| a).collect();
        let moves = outlook.recast(&mut r.crew, ahead, &begun);
        self.passed(r, moves);
    }

    fn passed(&self, r: &Report, moves: Vec<Move>) {
        if !moves.is_empty() {
            self.emit(Event::Recast { crew: Box::new(r.crew.clone()), moves });
        }
    }

    /// What somebody lacks, one thing after the other: the user decides, a Uriel goes on the
    /// web if the user agrees, the pen passes to somebody with a shell. Tells whether
    /// something turned out otherwise than whoever spoke would have done.
    pub(crate) fn provide(&self, r: &mut Report, voices: Vec<Voice>) -> Result<bool, String> {
        let (mut asked, mut news) = (0, false);
        for Voice { angel, node, lack } in needs::open(voices, &r.settled) {
            let how = match &lack {
                Lack::Decision { question, options } => {
                    let first = options.first().cloned().unwrap_or_default();
                    let said = self.ask(r, &mut asked, (angel, node), question.clone(), options.clone())?;
                    news |= said.as_ref().is_some_and(|s| *s != first);
                    said.map_or(How::Assumed(first), How::Decided)
                }
                Lack::Web(what) => {
                    let (text, options) = (format!("this needs the web: {what}"), [LOOK, GO_ON].map(String::from));
                    match self.ask(r, &mut asked, (angel, node), text, options.to_vec())? {
                        None => How::NotLookedUp("you were not asked".into()),
                        Some(no) if says(&no, &["no", "n", GO_ON]) => How::NotLookedUp(REFUSED.into()),
                        Some(yes) if yes == LOOK || says(&yes, &YES) => {
                            news = true;
                            self.look_up(r, what)?
                        }
                        // The user knew.
                        Some(answer) => {
                            news = true;
                            How::Decided(answer)
                        }
                    }
                }
                Lack::Shell(_) => self.hand_over(r),
            };
            let settled = Settled { angel, node, lack, how };
            self.emit(Event::Settled(settled.clone()));
            r.settled.push(settled);
        }
        Ok(news)
    }

    /// Somebody else for a share of the audit that `left` did not examine (`why`, in its
    /// words), if the user says so. It may have declined the job: that never passes to
    /// another model by itself.
    pub(crate) fn other_auditor(
        &self,
        r: &mut Report,
        asked: &mut usize,
        (left, area, why): (NodeId, &str, &str),
    ) -> Result<Option<Agent>, String> {
        let Some(other) = self.outlook().auditor(left) else { return Ok(None) };
        let label = Extent::Nothing.label();
        let question = format!("{area} was {label} by {}: {}", left.name(), magi_text::one_line(why, 200));
        let options = vec![LEAVE_OUT.to_string(), format!("{} examines it", other.id().name())];
        let said = self.ask(r, asked, (Angel::Raguel, left), question.clone(), options.clone())?;
        let yes = said.as_ref().is_some_and(|s| *s == options[1] || says(s, &YES));
        let how = said.map_or(How::Assumed(options[0].clone()), How::Decided);
        let settled = Settled { angel: Angel::Raguel, node: left, lack: Lack::Decision { question, options }, how };
        self.emit(Event::Settled(settled.clone()));
        r.settled.push(settled);
        Ok(yes.then_some(other))
    }

    /// Asks the user, and waits. `None` when nobody can answer, or enough has been asked.
    fn ask(
        &self,
        r: &Report,
        asked: &mut usize,
        (angel, node): (Angel, NodeId),
        text: String,
        options: Vec<String>,
    ) -> Result<Option<String>, String> {
        if !self.team.cfg.mission.questions || !needs::may_ask(*asked, &r.settled) {
            return Ok(None);
        }
        let question = Question { angel, node, text, options };
        self.emit(Event::Asked(question.clone()));
        let said = (self.ask)(&question);
        self.check_stop()?;
        *asked += usize::from(said.is_some());
        Ok(said)
    }

    /// A Uriel goes on the web for one thing, after the user has read what leaves.
    fn look_up(&self, r: &mut Report, what: &str) -> Result<How, String> {
        let uriel = match self.outlook().searcher() {
            Ok(a) => a,
            Err(e) => {
                self.trouble(e.clone());
                return Ok(How::NotLookedUp(e));
            }
        };
        self.emit(Event::Phase(Phase::Exploring, r.rounds + 1));
        let found = self.scout(&uriel, &MISSING, Some(what));
        self.check_stop()?;
        let how =
            found.as_ref().map_or(How::NotLookedUp(format!("{} brought nothing", uriel.name())), |_| How::LookedUp);
        r.findings.extend(found);
        Ok(how)
    }

    /// From here on whoever writes must run commands.
    fn hand_over(&self, r: &mut Report) -> How {
        let moves = self.outlook().needs_shell(&mut r.crew);
        self.passed(r, moves);
        match r.crew.lead().filter(|a| a.node.backend.runs_commands() || a.is_mock()) {
            Some(a) => How::HandedTo(a.id()),
            None => How::NobodyRuns,
        }
    }

    /// Takes up a work that something still stands in the way of: the parts that are not
    /// written, or what reviewers, tests and SEELE object to, which goes to another family;
    /// then tests and reviews. One round: the user decides again after it.
    pub(crate) fn go_on(&self, r: &mut Report, left: Left) -> Result<(), String> {
        let (seen, round) = (self.wt.mark()?, r.rounds + 1);
        // The user may have thought about it for hours.
        self.outlook().refresh(true, self.cancel);
        // What stood in the way is told again, if it still does.
        let veto = r.ruling.take().filter(|s| s.is_veto()).map(|s| s.reason().to_string()).unwrap_or_default();
        r.alarms.clear();
        r.troubles.clear();
        r.problems.clear();
        match left {
            Left::Write(part) => self.write(r, part)?,
            Left::Fix => {
                if let Some(last) = r.said.last().map(|s| s.by) {
                    let moves = self.outlook().other_hand(&mut r.crew, last);
                    self.passed(r, moves);
                }
                self.fix(r, round, &veto)?;
            }
            Left::Judge => {}
        }
        self.check_stop()?;
        r.rounds = round;
        r.snapshot = self.wt.snapshot()?;
        if left != Left::Judge {
            self.test(r, round)?;
        }
        self.judge(r, round, Some(&seen))?;
        if r.reviews.is_empty() {
            r.problems.push("nobody reviewed the work".into());
        }
        self.close(r)?;
        self.check_stop()
    }
}

const YES: [&str; 5] = ["yes", "y", "ok", "si", "sì"];
/// What becomes of a share that nobody examined, unless the user wants somebody else on it.
const LEAVE_OUT: &str = "leave it out: the report says so";

fn says(answer: &str, words: &[&str]) -> bool {
    words.iter().any(|w| answer.trim().eq_ignore_ascii_case(w))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{NOBODY, TempDir, acting, demo_team, repo};
    use crate::{AgentEvent, Ask, Brief, CANCELLED, Team, Verdict, Worktree, again, mock, prepare, run};
    use magi_config::Seat;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicBool;

    static CALM: AtomicBool = AtomicBool::new(false);

    /// Runs a mission, answering as `ask` does; the folders live as long as the copy.
    fn asked(brief: &str, team: &Team, state: TempDir, ask: Ask) -> (Report, Worktree, Vec<Event>, [TempDir; 2]) {
        let project = repo();
        let copy = prepare(&project.0, &state.0).unwrap().worktree;
        let events = Mutex::new(Vec::new());
        let emit = |e| events.lock().unwrap().push(e);
        let (report, copy) = run(&Brief::plain(brief), copy, team, &CALM, &emit, ask).unwrap();
        (report, copy, events.into_inner().unwrap(), [project, state])
    }

    /// The demo, with CASPER played by a script in one seat.
    fn with_actor(script: &str, seat: impl Fn(&mut Team) -> &mut Seat) -> (Team, TempDir) {
        let (mut t, state) = (demo_team(), TempDir::new());
        t.cfg.mission.plan = Some(true);
        t.nodes[2].backend = acting(&state, script);
        let a = &mut t.cfg.angels;
        for s in [&mut a.uriel, &mut a.gabriel, &mut a.michael, &mut a.raphael, &mut a.remiel, &mut a.raguel] {
            *s = Seat::Melchior;
        }
        *seat(&mut t) = Seat::Casper;
        (t, state)
    }

    fn planned(events: &[Event]) -> Vec<String> {
        let plan = |e: &Event| if let Event::Planned { plan, .. } = e { Some(plan.approach.clone()) } else { None };
        events.iter().filter_map(plan).collect()
    }

    /// As it happened: a scout wrote that no "mission" existed in the project, and the work
    /// went on by guesswork.
    #[test]
    fn what_the_request_leaves_open_is_asked_before_the_work() {
        let reply = r#"{"facts":["README.md no mission here"],
            "lacks":["decision: what is a mission here? | each run of the tool | each file","none"]}"#;
        let script = format!("cat >/dev/null; echo '{}'", reply.replace('\n', " "));
        let (team, state) = with_actor(&script, |t| &mut t.cfg.angels.uriel);
        let heard = Mutex::new(Vec::new());
        let ask = |q: &Question| {
            heard.lock().unwrap().push(q.clone());
            q.read("2")
        };
        let (report, copy, events, _dirs) = asked("a report for every mission", &team, state, &ask);
        let heard = heard.into_inner().unwrap();
        assert_eq!((heard.len(), heard[0].text.as_str()), (1, "what is a mission here?"));
        assert_eq!((heard[0].angel, heard[0].node), (Angel::Uriel, NodeId::Casper));
        assert_eq!(report.settled[0].how, How::Decided("each file".into()));
        let at = |what: fn(&Event) -> bool| events.iter().position(what).unwrap();
        let (asks, settles) = (at(|e| matches!(e, Event::Asked(_))), at(|e| matches!(e, Event::Settled(_))));
        assert!(asks < settles && settles < at(|e| matches!(e, Event::Planned { .. })), "before the plan");
        copy.remove().unwrap();

        let (team, state) = with_actor(&script, |t| &mut t.cfg.angels.uriel);
        let (report, copy, events, _dirs) = asked("a report for every mission", &team, state, NOBODY);
        assert_eq!(report.settled[0].how, How::Assumed("each run of the tool".into()), "and it is told");
        assert_eq!(planned(&events).len(), 1);
        copy.remove().unwrap();
    }

    #[test]
    fn a_plan_is_made_again_only_if_the_answer_is_another() {
        // The second time it is told what was settled.
        let plan = |name: &str, lacks: &str| {
            format!(
                r#"{{"approach":"{name}","parts":[{{"title":"x","steps":["a.md write"]}}],"risks":[],"lacks":[{lacks}]}}"#
            )
        };
        let script = format!(
            "if grep -q 'Settled since then'; then echo '{}'; else echo '{}'; fi",
            plan("for all", ""),
            plan("for one", r#""decision: for whom? | for one | for all","decision: which name? | a | b""#),
        );
        for (answer, plans) in [("2", vec!["for one", "for all"]), ("1", vec!["for one"])] {
            let (team, state) = with_actor(&script, |t| &mut t.cfg.angels.gabriel);
            let (report, copy, events, _dirs) = asked("write a note", &team, state, &|q| q.read(answer));
            assert_eq!(planned(&events), plans, "{answer}");
            assert_eq!(report.settled.len(), 2, "both questions, once each");
            assert_eq!(report.plan.unwrap().approach, *plans.last().unwrap());
            copy.remove().unwrap();
        }
    }

    #[test]
    fn nothing_leaves_for_the_web_without_a_yes() {
        let reply = r#"{"approach":"a","parts":[{"title":"x","steps":["a.md write"]}],"risks":[],
            "lacks":["web: the limits of the API"]}"#;
        let script = format!("cat >/dev/null; echo '{}'", reply.replace('\n', " "));
        let search = |ask: Ask| {
            let (team, state) = with_actor(&script, |t| &mut t.cfg.angels.gabriel);
            let (report, copy, ..) = asked("write a note", &team, state, ask);
            copy.remove().unwrap();
            (report.settled[0].how.clone(), report.findings.iter().filter(|f| f.abroad).count())
        };
        assert_eq!(search(NOBODY), (How::NotLookedUp("you were not asked".into()), 0));
        assert_eq!(search(&|q| q.read("2")), (How::NotLookedUp(REFUSED.into()), 0));
        assert_eq!(search(&|_| Some("ten a minute".into())), (How::Decided("ten a minute".into()), 0));
        // CASPER's script cannot search and the demo nodes give way to it: nobody is left.
        let (how, found) = search(&|q| q.read("1"));
        assert!(matches!(&how, How::NotLookedUp(why) if why.contains("nobody can search")) && found == 0, "{how:?}");
    }

    #[test]
    fn nobody_writes_tests_for_documents() {
        let mut team = demo_team();
        team.cfg.mission.rounds = 1;
        let (mut report, copy, _, _dirs) = asked("write a note", &team, TempDir::new(), NOBODY);
        // The demo's tester shows what one does; a real one is not called for a note.
        let real = report.crew.remiel.as_mut().unwrap();
        real.node.backend = acting(&TempDir::new(), "exit 1");
        let events = Mutex::new(Vec::new());
        let emit = |e| events.lock().unwrap().push(e);
        let (report, copy, done) = again(&Brief::plain("write a note"), (report, copy), &team, &CALM, &emit, NOBODY);
        done.unwrap();
        assert!(report.crew.remiel.is_none() && report.troubles.is_empty(), "{:?}", report.troubles);
        let events = events.into_inner().unwrap();
        let tested = |e: &Event| matches!(e, Event::Agent(AgentEvent::Started { angel: Angel::Remiel, .. }));
        let told = |e: &Event| matches!(e, Event::Recast { crew, moves } if crew.remiel.is_none() && moves.is_empty());
        assert!(!events.iter().any(tested) && events.iter().any(told), "{events:?}");
        copy.remove().unwrap();
    }

    #[test]
    fn what_an_auditor_declined_goes_to_another_only_with_a_yes() {
        let team = demo_team();
        let audited = |ask: Ask| {
            let brief = Brief::plain("audit everything\nDECLINES").on(Some(magi_angels::Course::Audit));
            let (project, state) = (repo(), TempDir::new());
            let copy = prepare(&project.0, &state.0).unwrap().worktree;
            let (report, copy) = run(&brief, copy, &team, &CALM, &|_| {}, ask).unwrap();
            copy.remove().unwrap();
            report
        };
        let left = |r: &Report| r.audit.as_ref().unwrap().areas(Extent::Nothing).len();
        let r = audited(NOBODY);
        assert_eq!((left(&r), r.settled.len()), (1, 1), "nobody to ask: it stays out, and it is told");
        assert!(r.settled[0].line().ends_with("the report says so (assumed: you were not asked)"));
        assert!(r.problems[0].contains("MELCHIOR-1 did not examine"), "{:?}", r.problems);
        assert_eq!(left(&audited(&|q| q.read("1"))), 1);
        let heard = Mutex::new(String::new());
        let r = audited(&|q| {
            *heard.lock().unwrap() = format!("{} {:?}", q.text, q.options);
            Some("yes".into())
        });
        let heard = heard.into_inner().unwrap();
        assert!(heard.contains("not examined by MELCHIOR-1") && heard.contains(" examines it\"]"), "{heard}");
        assert!(left(&r) == 0 && r.problems.is_empty(), "{:?}", r.problems);
    }

    #[test]
    fn a_writer_without_a_plan_asks_instead_of_guessing() {
        let mut team = demo_team();
        team.cfg.mission.plan = Some(false);
        let request = "write a note\nLACKS decision: which colour? | red | blue";
        let (report, copy, ..) = asked(request, &team, TempDir::new(), &|q| q.read("1"));
        assert_eq!(report.settled.len(), 1);
        assert!(report.has_work(), "even if the answer is its own: nothing was written yet");
        assert_eq!(report.said.len(), 2, "the question is not a work");
        copy.remove().unwrap();
        team.cfg.mission.questions = false;
        let (report, copy, events, _dirs) = asked(request, &team, TempDir::new(), &|_| panic!("asked"));
        assert_eq!(report.settled[0].how, How::Assumed("red".into()));
        assert!(!events.iter().any(|e| matches!(e, Event::Asked(_))));
        copy.remove().unwrap();
    }

    #[test]
    fn what_is_left_is_taken_up_again_and_nothing_is_lost_if_it_fails() {
        let mut team = demo_team();
        team.cfg.mission.rounds = 1;
        let (report, copy, _, _dirs) = asked("write a note", &team, TempDir::new(), NOBODY);
        assert_eq!((report.verdict(), report.left()), (Some(Verdict::Changes), Some(Left::Fix)));
        let brief = Brief::plain("write a note");
        let written = |copy: &Worktree| std::fs::read_to_string(copy.path().join(mock::FILE)).unwrap();

        let stop = AtomicBool::new(true);
        let (report, copy, done) = again(&brief, (report, copy), &team, &stop, &|_| {}, NOBODY);
        assert_eq!(done.unwrap_err(), CANCELLED);
        assert!(!written(&copy).contains("Revised") && report.left() == Some(Left::Fix), "as it was");

        let (report, copy, done) = again(&brief, (report, copy), &team, &CALM, &|_| {}, NOBODY);
        done.unwrap();
        assert!(written(&copy).contains("Revised"));
        assert_eq!((report.rounds, report.verdict(), report.left()), (2, Some(Verdict::Approve), None));
        assert_eq!(report.said.iter().map(|s| s.angel).collect::<Vec<_>>(), [Angel::Michael, Angel::Raphael]);
        assert!(report.clean_approval() || !magi_backends::cage::works());
        copy.remove().unwrap();
    }
}
