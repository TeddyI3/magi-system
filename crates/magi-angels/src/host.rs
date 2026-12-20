//! The agents at work in the copy of the project. Readers may work side by side, up to a
//! cap; whoever writes is alone, and nobody reads files while they change. The lock
//! enforces it here, whatever the mission does.

use crate::stand_in::StandIn;
use crate::{Agent, Angel};
use magi_backends::{Call, Place, Reply, Tools, Workdir};
use magi_council::NodeId;
use serde_json::Value;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, PoisonError, RwLock};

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
        place: Place,
        error: Option<String>,
    },
    /// The agent's CLI failed for a technical reason: SEELE's local model does its work.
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
    next: AtomicU32,
    stand_in: Option<StandIn>,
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
            next: AtomicU32::new(1),
            stand_in: None,
        }
    }

    /// SEELE's local model, to stand in for an agent whose CLI fails.
    pub fn with_stand_in(mut self, stand_in: Option<StandIn>) -> Host<'a> {
        self.stand_in = stand_in;
        self
    }

    fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// Has `agent` do `job`, waiting for its turn on the files.
    pub fn send<T>(&self, agent: &Agent, task: &str, job: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        // One of the two guards is taken, and kept until the end.
        let (_alone, _beside);
        if agent.tools() == Tools::Edit {
            _alone = self.files.write().unwrap_or_else(PoisonError::into_inner);
        } else {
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
        let out = job();
        (self.emit)(AgentEvent::Ended { id, place: agent.node.backend.place(), error: out.as_ref().err().cloned() });
        out
    }

    /// One call to the agent's model, inside the copy. To be used in a `job` of [`Host::send`].
    /// If the CLI fails for a technical reason, SEELE's local model stands in.
    pub fn call(&self, agent: &Agent, order: &Order) -> Result<Reply, String> {
        let first = self.call_own(agent, order);
        let (Err(error), Some(local)) = (&first, &self.stand_in) else { return first };
        if self.cancelled() || !StandIn::may_take_over(error) || agent.node.backend.label() == local.label() {
            return first;
        }
        (self.emit)(AgentEvent::StoodIn {
            angel: agent.angel,
            node: agent.id(),
            model: local.label(),
            why: error.clone(),
        });
        let writes = agent.tools() == Tools::Edit;
        local
            .work(self.folder, order, writes, agent.node.timeout, self.cancel)
            .map_err(|e| format!("{error}; SEELE could not stand in: {e}"))
    }

    fn call_own(&self, agent: &Agent, order: &Order) -> Result<Reply, String> {
        let node = &agent.node;
        node.backend
            .complete(&Call {
                system: order.system,
                user: order.user,
                effort: &node.effort,
                schema: order.schema,
                workdir: Workdir::Project(self.folder),
                timeout: node.timeout,
                tools: agent.tools(),
                cancel: Some(self.cancel),
            })
            .map_err(|e| format!("{}: {e:#}", agent.name()))
    }

    /// Does `job` on every item, at most `at_once` together. The results keep the order.
    pub fn together<I: Sync, T: Send>(&self, items: &[I], job: impl Fn(usize, &I) -> T + Sync) -> Vec<T> {
        let next = AtomicUsize::new(0);
        let done: Mutex<Vec<(usize, T)>> = Mutex::new(Vec::new());
        std::thread::scope(|s| {
            for _ in 0..self.at_once.min(items.len()) {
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
        Agent { angel, node }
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
            host.send(a, "x", || {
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
        assert!(host.send(&agent(Angel::Uriel), "x", || Ok(())).is_ok());
        cancel.store(true, Ordering::Relaxed);
        assert!(host.send(&agent(Angel::Uriel), "x", || Ok(())).is_err());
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
        let local =
            StandIn { backend: Backend::Cmd { name: "echo".into(), spec: echo }, effort: "off".into(), budget: 10_000 };
        let host = Host::new(Path::new("/"), 1, &cancel, &emit).with_stand_in(Some(local));
        let mut broken = agent(Angel::Raguel);
        let spec = magi_backends::CommandSpec { argv: vec!["magi-no-such-program".into()], stdin: true, local: false };
        broken.node.backend = Backend::Cmd { name: "none".into(), spec };
        let order = Order { system: "review", user: "the diff", schema: None };
        let reply = host.call(&broken, &order);
        let text = reply.expect("the stand-in answers").text;
        assert!(text.contains("the diff") && text.contains("You stand in"), "{text}");
        let seen = events.lock().unwrap();
        assert!(seen.iter().any(|e| matches!(e, AgentEvent::StoodIn { angel: Angel::Raguel, .. })));
        drop(seen);

        let alone = Host::new(Path::new("/"), 1, &cancel, &|_| {});
        assert!(alone.call(&broken, &order).is_err(), "without a stand-in the error stays");
    }
}
