//! The agents at work in the copy of the project. Readers may work side by side, up to a
//! cap; whoever writes is alone, and nobody reads files while they change. The lock
//! enforces it here, whatever the mission does.

use crate::stand_in::StandIn;
use crate::{Agent, Angel};
use magi_backends::{Call, Place, Reply, Tokens, Tools, Workdir};
use magi_council::NodeId;
use serde_json::Value;
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, RwLock};

/// The usual `[seele] stand_in_chars`.
const LOCAL_BUDGET: usize = 36_000;

/// What an agent is asked.
pub struct Order<'a> {
    pub system: &'a str,
    pub user: &'a str,
    pub schema: Option<&'a Value>,
}

/// An agent starts or ends.
#[derive(Debug, Clone)]
pub enum AgentEvent {
    Started {
        /// Different for every agent of the mission.
        id: u32,
        angel: Angel,
        node: NodeId,
        /// The model, e.g. `claude opus`.
        model: String,
        task: String,
    },
    Ended {
        id: u32,
        angel: Angel,
        node: NodeId,
        place: Place,
        error: Option<String>,
        /// What its calls cost.
        tokens: Tokens,
    },
    /// The CLI failed or refused the request and a local model is taking over.
    StoodIn {
        angel: Angel,
        node: NodeId,
        /// The local model, e.g. `ollama magi-seele`.
        model: String,
        /// Why the CLI failed.
        why: String,
    },
}

pub struct Host<'a> {
    /// The copy of the project.
    folder: &'a Path,
    at_once: usize,
    cancel: &'a AtomicBool,
    emit: &'a (dyn Fn(AgentEvent) + Sync),
    files: RwLock<()>,
    /// Where whoever only reads works while somebody writes, if not in `folder`.
    apart: RwLock<Option<PathBuf>>,
    next: AtomicU32,
    stand_in: Option<StandIn>,
    /// What the copy holds when somebody who writes is stood in for, told as in a prompt.
    begun: &'a (dyn Fn() -> String + Sync),
    /// Characters a local model reads in one prompt.
    local_budget: usize,
    caged: bool,
}

/// An agent's place of work while its turn lasts: it calls its model from here, and what
/// the calls cost is written down.
pub struct Desk<'d> {
    host: &'d Host<'d>,
    agent: &'d Agent,
    folder: PathBuf,
    spent: Cell<Tokens>,
}

impl Desk<'_> {
    /// One call to the agent's model, inside the copy. If the CLI fails for a technical
    /// reason, SEELE's local model stands in.
    pub fn call(&self, order: &Order) -> Result<Reply, String> {
        self.count(self.host.call(self.agent, &self.folder, order)?)
    }

    /// The same, but nobody stands in: for who must not be SEELE's model.
    pub fn call_own(&self, order: &Order) -> Result<Reply, String> {
        self.count(self.host.call_own(self.agent, &self.folder, order)?)
    }

    /// The same work done by `local`, which has no tools: magi uses them for it.
    pub fn call_local(&self, local: &StandIn, order: &Order) -> Result<Reply, String> {
        let begun = (self.agent.tools() == Tools::Edit).then(self.host.begun);
        let timeout = self.agent.node.timeout;
        self.count(local.work(&self.folder, order, begun.as_deref(), timeout, self.host.cancel)?)
    }

    fn count(&self, reply: Reply) -> Result<Reply, String> {
        let mut spent = self.spent.get();
        spent += reply.tokens();
        self.spent.set(spent);
        Ok(reply)
    }
}

impl<'a> Host<'a> {
    pub fn new(
        folder: &'a Path,
        at_once: u8,
        cancel: &'a AtomicBool,
        emit: &'a (dyn Fn(AgentEvent) + Sync),
    ) -> Host<'a> {
        Host {
            folder,
            at_once: at_once.max(1) as usize,
            cancel,
            emit,
            files: RwLock::new(()),
            apart: RwLock::new(None),
            next: AtomicU32::new(1),
            stand_in: None,
            begun: &String::new,
            local_budget: LOCAL_BUDGET,
            caged: false,
        }
    }

    /// How much a local model reads in one prompt, when it is an agent itself, and whether its
    /// commands run in a cage.
    pub fn with_local(mut self, chars: usize, caged: bool) -> Host<'a> {
        (self.local_budget, self.caged) = (chars, caged);
        self
    }

    /// SEELE's local model, to stand in for an agent whose CLI fails. `begun` tells what is
    /// already in the copy: who writes may have done a part of the work before failing.
    pub fn with_stand_in(mut self, stand_in: Option<StandIn>, begun: &'a (dyn Fn() -> String + Sync)) -> Host<'a> {
        (self.stand_in, self.begun) = (stand_in, begun);
        self
    }

    /// While `job` lasts whoever only reads works in `folder`, a copy that stays still, and
    /// does not wait for who writes.
    pub fn reading_apart<T>(&self, folder: &Path, job: impl FnOnce() -> T) -> T {
        let set = |to| *self.apart.write().unwrap_or_else(PoisonError::into_inner) = to;
        set(Some(folder.to_path_buf()));
        let out = job();
        set(None);
        out
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Has `agent` do `job`, waiting for its turn on the files.
    pub fn send<T>(
        &self,
        agent: &Agent,
        task: &str,
        job: impl FnOnce(&Desk) -> Result<T, String>,
    ) -> Result<T, String> {
        let apart = self.apart.read().unwrap_or_else(PoisonError::into_inner).clone();
        let apart = apart.filter(|_| agent.tools() != Tools::Edit);
        // One of the two guards is taken, and kept until the end; none in a folder apart.
        let (_alone, _beside);
        if agent.tools() == Tools::Edit {
            _alone = self.files.write().unwrap_or_else(PoisonError::into_inner);
        } else if apart.is_none() && !agent.abroad {
            _beside = self.files.read().unwrap_or_else(PoisonError::into_inner);
        }
        if self.cancelled() {
            return Err("cancelled".into());
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        (self.emit)(AgentEvent::Started {
            id,
            angel: agent.angel,
            node: agent.id(),
            model: agent.node.backend.label(),
            task: task.to_string(),
        });
        let folder = apart.unwrap_or_else(|| self.folder.to_path_buf());
        let desk = Desk { host: self, agent, folder, spent: Cell::default() };
        let out = job(&desk);
        (self.emit)(AgentEvent::Ended {
            id,
            angel: agent.angel,
            node: agent.id(),
            place: agent.node.backend.place(),
            error: out.as_ref().err().cloned(),
            tokens: desk.spent.get(),
        });
        out
    }

    fn call(&self, agent: &Agent, folder: &Path, order: &Order) -> Result<Reply, String> {
        let first = self.call_own(agent, folder, order);
        // The local model has no web: nobody stands in for whoever goes there.
        let (Err(error), Some(local), false) = (&first, &self.stand_in, agent.abroad) else { return first };
        if self.cancelled()
            || !StandIn::may_take_over(error)
            || (agent.node.backend.place() == Place::Local && agent.node.backend.label() == local.label())
        {
            return first;
        }
        (self.emit)(AgentEvent::StoodIn {
            angel: agent.angel,
            node: agent.id(),
            model: local.label(),
            why: error.clone(),
        });
        let writes = agent.tools() == Tools::Edit;
        let begun = writes.then(self.begun);
        local
            .work(folder, order, begun.as_deref(), agent.node.timeout, self.cancel)
            .map_err(|e| format!("{error}; SEELE could not stand in: {e}"))
    }

    fn call_own(&self, agent: &Agent, folder: &Path, order: &Order) -> Result<Reply, String> {
        let node = &agent.node;
        let workdir = if agent.abroad { Workdir::Isolated } else { Workdir::Project(folder) };
        // A local model has no tools: magi does their work around it, as for a stand-in.
        if !agent.abroad && node.backend.writes_through_magi() {
            let (backend, effort) = (node.backend.clone(), node.effort.clone());
            let local = StandIn { backend, effort, budget: self.local_budget, caged: self.caged };
            let begun = (agent.tools() == Tools::Edit).then(self.begun);
            return local
                .work(folder, order, begun.as_deref(), node.timeout, self.cancel)
                .map_err(|e| format!("{}: {e}", agent.name()));
        }
        node.backend
            .complete(&Call {
                system: order.system,
                user: order.user,
                effort: &node.effort,
                schema: order.schema,
                workdir,
                timeout: node.timeout,
                tools: agent.tools(),
                cancel: Some(self.cancel),
            })
            .map_err(|e| format!("{}: {e:#}", agent.name()))
    }

    /// Does the user want one agent at a time?
    pub fn one_at_a_time(&self) -> bool {
        self.at_once < 2
    }

    /// Does `job` on every item, at most `at_once` together. The results keep the order.
    pub fn together<I: Sync, T: Send>(&self, items: &[I], job: impl Fn(usize, &I) -> T + Sync) -> Vec<T> {
        self.beside(0, items, job)
    }

    /// The same while `busy` other agents are at work: they count too.
    pub fn beside<I: Sync, T: Send>(&self, busy: usize, items: &[I], job: impl Fn(usize, &I) -> T + Sync) -> Vec<T> {
        let room = self.at_once.saturating_sub(busy).max(1);
        let next = AtomicUsize::new(0);
        let done: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..room.min(items.len()) {
                s.spawn(|| {
                    while let Some((i, item)) = {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        items.get(i).map(|item| (i, item))
                    } {
                        let out = job(i, item);
                        done.lock().unwrap_or_else(PoisonError::into_inner).push((i, out));
                    }
                });
            }
        });
        let mut done = done.into_inner().unwrap_or_else(PoisonError::into_inner);
        done.sort_by_key(|(i, _)| *i);
        done.into_iter().map(|(_, out)| out).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::Backend;
    use magi_council::Node;
    use std::time::Duration;

    fn agent(angel: Angel) -> Agent {
        let node = Node {
            id: NodeId::Casper,
            backend: Backend::Mock,
            effort: "low".into(),
            timeout: Duration::from_secs(1),
            isolate: true,
        };
        Agent { angel, node, abroad: false }
    }

    /// Runs the agents together and returns the most readers and writers seen at once,
    /// and whether a reader ever worked beside a writer.
    fn crowd(angels: &[Angel], at_once: u8) -> (usize, usize, bool) {
        let cancel = AtomicBool::new(false);
        let host = Host::new(Path::new("/"), at_once, &cancel, &|_| {});
        let agents: Vec<Agent> = angels.iter().map(|a| agent(*a)).collect();
        let (readers, writers) = (AtomicUsize::new(0), AtomicUsize::new(0));
        let seen = Mutex::new((0, 0, false));
        host.together(&agents, |_, a| {
            host.send(a, "x", |_| {
                let mine = if a.angel.writes() { &writers } else { &readers };
                mine.fetch_add(1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(20));
                let (r, w) = (readers.load(Ordering::SeqCst), writers.load(Ordering::SeqCst));
                let mut s = seen.lock().unwrap();
                *s = (s.0.max(r), s.1.max(w), s.2 || (r > 0 && w > 0));
                drop(s);
                mine.fetch_sub(1, Ordering::SeqCst);
                Ok(())
            })
        });
        seen.into_inner().unwrap()
    }

    #[test]
    fn readers_share_the_copy_up_to_the_cap() {
        let (readers, _, _) = crowd(&[Angel::Uriel; 6], 2);
        assert_eq!(readers, 2);
    }

    /// Remiel at work takes one of the places.
    #[test]
    fn whoever_is_already_at_work_counts_too() {
        let most = |at_once: u8, busy: usize| {
            let cancel = AtomicBool::new(false);
            let host = Host::new(Path::new("/"), at_once, &cancel, &|_| {});
            let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
            host.beside(busy, &[(); 6], |_, ()| {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(20));
                now.fetch_sub(1, Ordering::SeqCst);
            });
            (most.into_inner(), host.one_at_a_time())
        };
        assert_eq!((most(3, 0), most(3, 1), most(1, 1)), ((3, false), (2, false), (1, true)));
    }

    #[test]
    fn whoever_writes_is_alone() {
        use Angel::*;
        let (_, writers, mixed) = crowd(&[Michael, Uriel, Raphael, Raguel, Remiel, Uriel], 6);
        assert_eq!((writers, mixed), (1, false));
    }

    #[test]
    fn results_keep_their_order_and_a_cancelled_mission_starts_nobody() {
        let cancel = AtomicBool::new(false);
        let events = Mutex::new(0);
        let emit = |_: AgentEvent| *events.lock().unwrap() += 1;
        let host = Host::new(Path::new("/"), 3, &cancel, &emit);
        let out = host.together(&[30u64, 10, 20], |i, ms| {
            std::thread::sleep(Duration::from_millis(*ms));
            i
        });
        assert_eq!(out, [0, 1, 2]);
        assert!(host.send(&agent(Angel::Uriel), "x", |_| Ok(())).is_ok());
        cancel.store(true, Ordering::Relaxed);
        assert!(host.send(&agent(Angel::Uriel), "x", |_| Ok(())).is_err());
        assert_eq!(*events.lock().unwrap(), 2, "started and ended, once");
    }

    /// A CLI that does not exist fails for a technical reason: the local model stands in.
    #[test]
    fn a_failed_cli_is_stood_in_for() {
        let cancel = AtomicBool::new(false);
        let events = Mutex::new(Vec::new());
        let emit = |e: AgentEvent| events.lock().unwrap().push(e);
        // `cat` gives the prompt back: enough to see what the local model was asked.
        let echo = magi_backends::CommandSpec { argv: vec!["cat".into()], stdin: true, local: true };
        let local = StandIn {
            backend: Backend::Cmd { name: "echo".into(), spec: echo },
            effort: "off".into(),
            budget: 10_000,
            caged: false,
        };
        let begun = || "M a.rs  +1 at 7".to_string();
        let host = Host::new(Path::new("/"), 1, &cancel, &emit).with_stand_in(Some(local), &begun);
        let mut broken = agent(Angel::Raguel);
        let spec = magi_backends::CommandSpec { argv: vec!["magi-no-such-program".into()], stdin: true, local: false };
        broken.node.backend = Backend::Cmd { name: "none".into(), spec };
        let order = Order { system: "review", user: "the diff", schema: None };
        let reply = host.send(&broken, "the diff", |desk| desk.call(&order));
        let text = reply.expect("the stand-in answers").text;
        assert!(text.contains("the diff") && text.contains("You have no tools"), "{text}");
        assert!(!text.contains("a.rs"), "whoever only reads left nothing halfway");
        let seen = events.lock().unwrap();
        assert!(seen.iter().any(|e| matches!(e, AgentEvent::StoodIn { angel: Angel::Raguel, .. })));
        assert!(
            seen.iter().any(|e| matches!(e, AgentEvent::Ended { tokens, .. } if tokens.output > 0)),
            "what the calls cost is told at the end"
        );
        drop(seen);

        let alone = Host::new(Path::new("/"), 1, &cancel, &|_| {});
        let left = alone.send(&broken, "the diff", |desk| desk.call(&order));
        assert!(left.is_err(), "without a stand-in the error stays");
    }

    #[test]
    fn nobody_stands_in_on_the_web() {
        let cancel = AtomicBool::new(false);
        let echo = magi_backends::CommandSpec { argv: vec!["cat".into()], stdin: true, local: true };
        let local = StandIn {
            backend: Backend::Cmd { name: "echo".into(), spec: echo },
            effort: "off".into(),
            budget: 10_000,
            caged: true,
        };
        let host = Host::new(Path::new("/"), 1, &cancel, &|_| {}).with_stand_in(Some(local), &String::new);
        let mut abroad = Agent { abroad: true, ..agent(Angel::Uriel) };
        abroad.node.backend = Backend::Ollama { model: "x".into() };
        assert_eq!(abroad.tools(), Tools::Web);
        let order = Order { system: "look it up", user: "the version", schema: None };
        let error = host.send(&abroad, "the web", |desk| desk.call(&order)).unwrap_err();
        assert!(error.contains("cannot search the web"), "{error}");
    }
    #[test]
    fn a_local_model_is_an_agent_through_magi() {
        let (cancel, dir) = (AtomicBool::new(false), magi_backends::process::PrivateDir::new().unwrap());
        let events = Mutex::new(Vec::new());
        let emit = |e: AgentEvent| events.lock().unwrap().push(e);
        // `cat` answers with the order, which holds a block: magi writes the file it asks for.
        let spec = magi_backends::CommandSpec { argv: vec!["cat".into()], stdin: true, local: true };
        let mut writer = agent(Angel::Michael);
        writer.node.backend = Backend::Cmd { name: "echo".into(), spec };
        let order = Order { system: "write", user: "\n=== FILE: made.txt\nhello\n=== END\n", schema: None };
        let host = Host::new(dir.path(), 1, &cancel, &emit);
        host.send(&writer, "the work", |desk| desk.call(&order)).unwrap();
        assert_eq!(std::fs::read_to_string(dir.file("made.txt")).unwrap(), "hello\n");
        let seen = events.lock().unwrap();
        assert!(!seen.iter().any(|e| matches!(e, AgentEvent::StoodIn { .. })), "it does its own work");
    }

    #[test]
    fn whoever_stands_in_for_a_writer_goes_on_from_there() {
        let (cancel, dir) = (AtomicBool::new(false), magi_backends::process::PrivateDir::new().unwrap());
        let cmd = |program: &str| {
            let spec = magi_backends::CommandSpec { argv: vec![program.into()], stdin: true, local: true };
            Backend::Cmd { name: program.into(), spec }
        };
        let mut broken = agent(Angel::Michael);
        broken.node.backend = cmd("magi-no-such-program");
        let begun = || "M a.rs  +1 at 7".to_string();
        let local = StandIn { backend: cmd("cat"), effort: "off".into(), budget: 10_000, caged: false };
        let host = Host::new(dir.path(), 1, &cancel, &|_| {}).with_stand_in(Some(local), &begun);
        let order = Order { system: "write", user: "the work", schema: None };
        let text = host.send(&broken, "the work", |desk| desk.call(&order)).unwrap().text;
        assert!(text.contains("the work") && text.contains("M a.rs  +1 at 7"), "{text}");
    }
}
