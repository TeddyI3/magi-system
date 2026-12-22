//! The council's votes: the three nodes vote in parallel, and the conclusion
//! (outcome, safer proposal, alarms) comes from [`engine::conclude`]. A command
//! runs by itself only if it is approved and SEELE does not veto it.

use super::view::{Ink, Row, Seg};
use super::{App, Deliberation, Key, Msg, NodeState, Watch};
use magi_backends::{Place, Reply};
use magi_council::{self as council, Case, NodeId, Outcome, Vote, engine};
use magi_router::Risk;

impl App {
    pub(super) fn start_deliberation(&mut self, cmd: String, risk: Risk) {
        let id = self.next_case;
        self.next_case += 1;
        let git = magi_git::status(&self.session.cwd);
        let cwd = self.session.cwd.display().to_string();
        self.screen.log(vec![
            Seg::new("審議 ", Ink::Alert),
            Seg::new(format!("#{id:04} {} · {}", risk.class.label(), risk.class.quorum()), Ink::Soft),
        ]);
        for node in self.nodes.iter().cloned() {
            self.node_state[node.id.index()] = NodeState::Voting;
            let tx = self.tx.clone();
            let (cmd, risk, cwd, git) = (cmd.clone(), risk.clone(), cwd.clone(), git.clone());
            std::thread::spawn(move || {
                let case = Case { cmd: &cmd, risk: &risk, cwd: &cwd, git_status: &git };
                let result = council::deliberate(&node, &case).map_err(|e| format!("{e:#}"));
                let place = node.backend.place();
                let _ = tx.send(Msg::Vote { case_id: id, node: node.id, result, place });
            });
        }
        self.deliberation = Some(Deliberation {
            id,
            cmd,
            risk,
            votes: [None, None, None],
            outcome: None,
            safer: None,
            seele: Watch::Quiet,
        });
    }

    pub(super) fn on_vote(&mut self, case_id: u32, node: NodeId, result: Result<(Vote, Reply), String>, place: Place) {
        let vote = match result {
            Ok((vote, _)) => {
                self.usage.count(place);
                vote
            }
            Err(e) => {
                self.node_state[node.index()] = NodeState::Error;
                Vote::unreachable(&e)
            }
        };
        let Some(d) = self.deliberation.as_mut().filter(|d| d.id == case_id) else { return };
        if self.node_state[node.index()] != NodeState::Error {
            self.node_state[node.index()] = NodeState::Voted(vote.verdict);
        }
        d.votes[node.index()] = Some(vote);
        if !d.votes.iter().all(Option::is_some) {
            return;
        }
        let votes: Vec<Vote> = d.votes.iter().flatten().cloned().collect();
        let c = engine::conclude(&votes, &d.risk, &self.supervisor.seele);
        d.outcome = Some(c.outcome);
        d.safer = c.safer.clone();
        let (cmd, quorum, risk) = (d.cmd.clone(), d.risk.class.quorum(), d.risk.clone());
        let summary: String = NodeId::ALL
            .iter()
            .zip(&votes)
            .map(|(n, v)| format!("{} {}", &n.name()[..1], v.verdict.kanji()))
            .collect::<Vec<_>>()
            .join(" ");
        let ink = match c.outcome {
            Outcome::Approved => Ink::Good,
            Outcome::Blocked => Ink::Alert,
            Outcome::Conditional => Ink::Accent,
        };
        self.screen.log(vec![Seg::new(format!("決議 #{case_id:04} {summary}"), ink)]);
        if c.needs_review() {
            if let Some(d) = self.deliberation.as_mut() {
                d.seele = Watch::Reviewing(c.alarms.clone());
            }
            let named: Vec<(NodeId, Vote)> = NodeId::ALL.iter().copied().zip(votes).collect();
            self.wake_for_case(case_id, cmd, risk, named, c.outcome, c.alarms);
            return;
        }
        if engine::runs_automatically(c.outcome, None) {
            self.deliberation = None;
            self.screen.push(Row::one(format!("◆ council: 承認 approved ({quorum}) · {summary}"), Ink::Good).note());
            self.execute(cmd);
        }
    }

    pub(super) fn on_deliberation_key(&mut self, key: Key) {
        let Some(d) = &self.deliberation else { return };
        let decided = d.outcome.is_some();
        match key {
            Key::Esc | Key::Char('n') => {
                self.screen.say("◆ council: command cancelled", Ink::Muted);
                self.close_deliberation();
            }
            // The safer version comes from a model: it goes on the command line, to be
            // read and confirmed with Enter (and it passes through the router again).
            Key::Char('s' | '1') if decided && d.safer.is_some() => {
                let safer = d.safer.clone().unwrap_or_default();
                self.close_deliberation();
                self.editor.set(safer);
                self.screen.say("◆ safer version placed on the command line: read it, then press Enter", Ink::Good);
            }
            Key::Char('y' | '!') if decided => {
                let cmd = d.cmd.clone();
                self.screen.log(vec![Seg::new("overridden by the user", Ink::Alert)]);
                self.screen.push(Row::one("◆ council overridden: running on your responsibility", Ink::Alert).note());
                self.close_deliberation();
                self.execute(cmd);
            }
            _ => {}
        }
    }

    pub(super) fn close_deliberation(&mut self) {
        self.deliberation = None;
        for s in self.node_state.iter_mut() {
            if matches!(s, NodeState::Voting | NodeState::Voted(_)) {
                *s = NodeState::Idle;
            }
        }
    }
}
