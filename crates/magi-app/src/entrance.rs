//! The one entrance of the shell: `?? request` (or Ctrl+Space), and `:mission request` for
//! whoever knows already that it is work. What the words leave no doubt about goes its way at
//! once; the rest is read by METATRON first ([`magi_angels::entrance`]). Then the cheapest
//! that is enough:
//!
//! - a question is answered, by somebody who reads the project or the web (`questions`);
//! - for a program that is there the command is found, and the user runs it;
//! - earlier work goes on from where it stopped;
//! - anything else is a mission ([`crate::mission`]).
//!
//! F5 goes one step further than what was just said: it has it done, in a mission, or has
//! somebody tell what came out of the command.

use super::view::{Ink, Row, Seg};
use super::{App, Lamp, Msg, NodeState};
use magi_angels::{Casting, Entry, Want, at_once, enter};
use magi_backends::quota::Quota;
use magi_council::engine::Responder;
use magi_mission::guide::Guide;
use magi_mission::inquiry::{self, Inquiry};
use magi_mission::register::{ASKED, Onward};
use magi_mission::{Course, Proposal, Register, Sent, Step, Told};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Terminal lines that go with a question.
const CONTEXT_LINES: usize = 40;
/// Lines of output for whoever tells what came out of a command.
const OUTPUT_LINES: usize = 300;
/// A longer line is cut: a data file on one line is not worth a plan.
const LINE: usize = 240;
/// What was read of the plans is good for a while: a question does not wait for them.
const FRESH: Duration = Duration::from_secs(600);

/// Which way a request came in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Door {
    /// `??`: it may be anything.
    Any,
    /// `:mission`: the user says that it is work.
    Work,
    /// `:goal`: it takes several missions, and somebody says which.
    Goal,
}

/// What comes back from the thread of a request.
pub enum RequestMsg {
    /// Metatron has read it.
    Read(Entry),
    /// Somebody has it.
    Sent(Sent),
    Answered(Result<Told<String>, String>),
    /// The command for a program to start.
    Found(Result<Told<Proposal>, String>),
    /// The missions that get to a goal.
    Split(Result<Told<Vec<Step>>, String>),
}

/// A request on its way.
pub(super) struct Asking {
    id: u32,
    epoch: u64,
    pub(super) request: String,
    /// The part of it that the user typed, when they pasted the rest.
    own: String,
    door: Door,
    /// What the terminal showed.
    pub(super) context: String,
    /// Who has it now.
    pub(super) by: Option<Responder>,
    cancel: Arc<AtomicBool>,
}

/// One step further than what was just said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Next {
    /// A mission does it.
    Do { request: String, answer: String },
    /// Somebody tells what came out of the command.
    Tell { request: String, cmd: String },
}

impl Next {
    /// What F5 does, in two words.
    pub fn label(&self) -> &'static str {
        match self {
            Next::Do { .. } => "have it done",
            Next::Tell { .. } => "what came out",
        }
    }
}

/// A command that magi found for a request.
pub(super) struct Lead {
    pub(super) request: String,
    pub(super) cmd: String,
    /// It is used by typing into it: it gets the real terminal.
    pub(super) typing: bool,
}

/// The requests on their way, and what comes after them.
#[derive(Default)]
pub struct Entrance {
    asking: Vec<Asking>,
    /// What was pasted on the line being written.
    pub(super) pasted: Vec<String>,
    last: u32,
    /// What F5 does now.
    pub next: Option<Next>,
    /// How the last request was read: `a question`.
    pub(super) read_as: Option<String>,
    /// The last command that was found: the user may run it.
    pub(super) lead: Option<Lead>,
    /// The request whose command is running.
    pub(super) running: Option<Lead>,
    /// Read as work though no word says so: after `:mission` the same words are the yes.
    doubtful: Option<String>,
    /// What was left of the plans, and when it was read.
    plans: Option<(Instant, [Option<Quota>; 3])>,
}

impl Entrance {
    /// Is a request on its way?
    pub fn busy(&self) -> bool {
        !self.asking.is_empty()
    }

    /// Stops them all. Their threads still have to clean up behind themselves.
    pub(super) fn stop(&self) {
        self.asking.iter().for_each(|a| a.cancel.store(true, Ordering::Relaxed));
    }

    /// Keep the request IDs until the workers finish cleaning up their copies.
    pub(super) fn reset_context(&mut self) {
        self.stop();
        for asking in &mut self.asking {
            asking.by = None;
        }
        self.next = None;
        self.lead = None;
        self.running = None;
        self.read_as = None;
        self.doubtful = None;
    }

    fn take(&mut self, id: u32) -> Option<Asking> {
        let at = self.asking.iter().position(|a| a.id == id)?;
        Some(self.asking.remove(at))
    }

    /// Leaving magi: is this the last word of a request?
    pub(super) fn gone(&mut self, msg: &Msg) {
        if let Msg::Request { id, msg } = msg
            && !matches!(msg, RequestMsg::Sent(_))
        {
            self.take(*id);
        }
    }

    /// The plans as a mission has just read them.
    pub(super) fn plans_read(&mut self, c: &Casting) {
        let mut plans = [None; 3];
        c.analysis.standing.iter().for_each(|s| plans[s.node.index()] = s.quota);
        if plans.iter().any(Option::is_some) {
            self.plans = Some((Instant::now(), plans));
        }
    }

    fn quotas(&self) -> [Option<Quota>; 3] {
        self.plans.filter(|(at, _)| at.elapsed() < FRESH).map_or([None; 3], |(_, plans)| plans)
    }
}

impl App {
    /// `?? request`, `:mission request`. `own`: what the user typed of it.
    pub(super) fn enter(&mut self, request: String, own: String, door: Door) {
        if request.is_empty() {
            return match door {
                Door::Work => self.start_mission(request, None),
                Door::Any | Door::Goal => {
                    let text = "usage: ?? <request> — a question, a program to start, something to make";
                    self.screen.say(text, Ink::Muted);
                }
            };
        }
        let cwd = self.session.cwd.clone();
        // The yes to what Metatron took for work, or a command of the project's guide.
        let said = self.entrance.doubtful.take().is_some_and(|d| d == request);
        let first = request.split_whitespace().next().unwrap_or_default();
        let command = || matches!(Guide::find(&cwd), Some(Ok(g)) if g.command(first).is_some());
        if door == Door::Work && (said || command()) {
            return self.start_mission(request, None);
        }
        if self.git_errand(&own, &cwd) {
            return;
        }
        let asking = Asking { own, ..self.asking(request, door, self.context(CONTEXT_LINES)) };
        match at_once(&asking.request, &asking.own) {
            Some(entry) => self.go(asking, entry),
            None => self.read(asking),
        }
    }

    pub(super) fn asking(&mut self, request: String, door: Door, context: String) -> Asking {
        self.entrance.last += 1;
        let own = request.clone();
        Asking {
            id: self.entrance.last,
            epoch: self.screen.epoch,
            request,
            own,
            door,
            context,
            by: None,
            cancel: Arc::default(),
        }
    }

    /// Metatron reads it: one small local call, and the shell stays free meanwhile.
    fn read(&mut self, asking: Asking) {
        let (id, work) = (asking.id, asking.door == Door::Work);
        let (request, own) = (asking.request.clone(), asking.own.clone());
        let (metatron, cancel, tx) = (self.choir.metatron.clone(), asking.cancel.clone(), self.tx.clone());
        self.entrance.asking.push(asking);
        self.screen.log(vec![Seg::new("METATRON ", Ink::Text).bold(), Seg::new("reads the request", Ink::Soft)]);
        std::thread::spawn(move || {
            let entry = enter(&request, &own, work, &metatron, &cancel);
            let _ = tx.send(Msg::Request { id, msg: RequestMsg::Read(entry) });
        });
    }

    /// The way that a request takes, now that it has been read.
    fn go(&mut self, asking: Asking, entry: Entry) {
        self.screen.log(vec![
            Seg::new("?? → ", Ink::Soft),
            Seg::new(entry.label(), Ink::Text),
            Seg::new(format!(" ({})", entry.by), Ink::Muted),
        ]);
        self.entrance.read_as = Some(entry.label().to_string());
        match entry.want {
            Want::Answer | Want::Run => {
                if asking.door == Door::Work {
                    let what = match entry.want {
                        Want::Run => "a program that is there does it: magi looks for the command, you run it",
                        _ => "a question needs no mission: here is the answer",
                    };
                    self.screen.push(Row::one(format!("◆ {what}"), Ink::Muted).note());
                }
                self.look(asking, entry);
            }
            Want::Resume => self.go_on(),
            Want::Work if entry.doubtful => self.confirm(asking.request),
            Want::Work => self.start_mission(asking.request, None),
        }
    }

    /// Somebody looks: for the answer to a question, for the command of a run, for the steps
    /// of a goal.
    pub(super) fn look(&mut self, asking: Asking, entry: Entry) {
        let (id, request, context) = (asking.id, asking.request.clone(), asking.context.clone());
        let goal = asking.door == Door::Goal;
        let (cancel, quotas) = (asking.cancel.clone(), self.entrance.quotas());
        let (team, cwd, tx) = (self.team(), self.session.cwd.clone(), self.tx.clone());
        let memory = if entry.web { String::new() } else { self.memory() };
        self.entrance.asking.push(asking);
        std::thread::spawn(move || {
            let q = Inquiry { request: &request, context: &context, cwd: &cwd, entry: &entry, quotas, memory: &memory };
            let send = |msg| {
                let _ = tx.send(Msg::Request { id, msg });
            };
            let tell = |s: &Sent| send(RequestMsg::Sent(s.clone()));
            send(match entry.want {
                _ if goal => RequestMsg::Split(inquiry::steps(&q, &team, &cancel, &tell)),
                Want::Run => RequestMsg::Found(inquiry::command(&q, &team, &cancel, &tell)),
                _ => RequestMsg::Answered(inquiry::answer(&q, &team, &cancel, &tell)),
            });
        });
    }

    pub(super) fn on_request(&mut self, id: u32, msg: RequestMsg) {
        if let RequestMsg::Sent(sent) = msg {
            let Some(a) = self.entrance.asking.iter_mut().find(|a| a.id == id) else { return };
            if a.epoch != self.screen.epoch {
                return;
            }
            // Whoever had it before has failed.
            if let Some(before) = a.by.replace(sent.by) {
                self.rest(before, NodeState::Error);
            }
            return self.announce(&sent);
        }
        let Some(asking) = self.entrance.take(id) else { return };
        // A completed call still counts when the user has left the folder.
        let place = match &msg {
            RequestMsg::Read(entry) => entry.place,
            RequestMsg::Answered(Ok(t)) => Some(t.from.place),
            RequestMsg::Found(Ok(t)) => Some(t.from.place),
            RequestMsg::Split(Ok(t)) => Some(t.from.place),
            _ => None,
        };
        if let Some(place) = place {
            self.usage.count(place);
        }
        if asking.epoch != self.screen.epoch {
            return;
        }
        if let Some(by) = asking.by {
            self.rest(by, NodeState::Idle);
        }
        if asking.cancel.load(Ordering::Relaxed) {
            let text = format!("stopped: {}", magi_text::one_line(&asking.request, 60));
            self.screen.push(Row::one(text, Ink::Muted).note());
            return;
        }
        match msg {
            RequestMsg::Read(entry) => self.go(asking, entry),
            RequestMsg::Answered(result) => self.on_answer(asking, result),
            RequestMsg::Found(result) => self.on_found(asking, result),
            RequestMsg::Split(result) => self.on_split(asking, result),
            RequestMsg::Sent(_) => {}
        }
    }

    /// Somebody no longer has a request, unless they have another one.
    pub(super) fn rest(&mut self, by: Responder, state: NodeState) {
        if self.entrance.asking.iter().any(|a| a.by == Some(by)) {
            return;
        }
        match by {
            Responder::Node(id) => self.node_state[id.index()] = state,
            Responder::Seele => self.supervisor.lamp = Lamp::Asleep,
        }
    }

    /// Metatron takes it for work, and no word says so: the user does, with Enter.
    fn confirm(&mut self, request: String) {
        self.screen.say("◆ this looks like something to make, though your words do not say so", Ink::Accent);
        let how = if self.offer(format!(":mission {request}")) {
            "Enter starts the mission · Ctrl+U clears the line, to say it in other words"
        } else {
            "if it is, ask for it with :mission and the same words"
        };
        self.screen.push(Row::one(how, Ink::Muted).note());
        self.entrance.doubtful = Some(request);
    }

    /// Puts a line where Enter runs it, unless the user is typing.
    pub(super) fn offer(&mut self, line: impl Into<String>) -> bool {
        let free = self.editor.is_empty();
        if free {
            self.editor.set_to_fill(line);
        }
        free
    }

    /// `go on`: the mission that is open, or what comes after the last one here.
    fn go_on(&mut self) {
        if let Some(m) = self.mission.as_mut() {
            m.open = true;
            let text = format!("◆ mission {} is open: F3 to follow it", m.label());
            return self.screen.say(text, Ink::Accent);
        }
        let root = self.project();
        let on = self.archive().and_then(|a| Register::of(&a, &root).onward(&a, &root));
        let Some(Onward { why, line }) = on else {
            return self.screen.say("◆ nothing to go on from: no mission has worked here yet", Ink::Muted);
        };
        self.screen.say(format!("◆ {why}"), Ink::Soft);
        if let Some(line) = line {
            let how = if self.offer(line.clone()) { "Enter does it · Ctrl+U clears the line".into() } else { line };
            self.screen.push(Row::one(how, Ink::Muted).note());
        }
    }

    /// The project the shell is in, or its folder.
    pub(super) fn project(&self) -> std::path::PathBuf {
        magi_git::toplevel(&self.session.cwd).unwrap_or_else(|| self.session.cwd.clone())
    }

    /// What the project's archive remembers, for whoever plans or answers.
    pub(super) fn memory(&self) -> String {
        self.archive().map(|a| Register::of(&a, &self.project()).note(ASKED)).unwrap_or_default()
    }

    /// F5: one step further than what was just said.
    pub(super) fn further(&mut self) {
        let next = self.entrance.next.take();
        let shown = self.context(OUTPUT_LINES);
        if let Some(n) = &next {
            self.echo(&format!("F5 · {}", n.label()));
        }
        match next {
            None => {
                let text = "nothing to take further: F5 follows an answer, or a command that magi found";
                self.screen.log(vec![Seg::new(text, Ink::Soft)]);
            }
            Some(Next::Do { request, answer }) => {
                // What was answered on this machine may have been for this machine only.
                let request = magi_router::redact(&request).0;
                let cwd = self.session.cwd.clone();
                if self.already_open(&request) {
                    self.entrance.next = Some(Next::Do { request, answer });
                    return;
                }
                let Some(task) = self.brief_for(&request, &cwd) else { return };
                let task = task.with_answer(&answer).on(Some(Course::Create));
                self.launch(task.said.clone(), task, Some(Course::Create), cwd);
            }
            Some(Next::Tell { request, cmd }) => {
                let cmd = magi_text::one_line(&cmd, 400);
                let request = format!(
                    "{request}\n\n(For this the user has run `{cmd}`: what the shell shows is what came out of it. Say \
                     what it means for the request, in the language of the request.)"
                );
                let asking = self.asking(request, Door::Any, shown);
                self.look(asking, Entry::question());
            }
        }
    }

    /// Folder, branch, last exit code and the last lines of the terminal.
    fn context(&self, lines: usize) -> String {
        let rows = self.screen.context_rows();
        let recent = rows[rows.len().saturating_sub(lines)..].iter().map(|r| magi_text::truncate(&r.text(), LINE));
        let recent: Vec<String> = recent.collect();
        format!(
            "directory: {}\ngit branch: {}\nlast exit code: {}\nlast terminal lines:\n{}",
            self.session.short_cwd(),
            self.session.branch.as_deref().unwrap_or("-"),
            self.session.last_exit,
            recent.join("\n")
        )
    }
}
