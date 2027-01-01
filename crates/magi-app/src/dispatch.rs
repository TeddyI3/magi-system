//! METATRON's dispatch in the shell: `:dispatch request` tells what a request would come to,
//! who would do what, and by how much each one beats the others, without starting anything.
//! The same table opens the page of every mission.

use crate::view::{Ink, Row, Seg};
use crate::{App, Msg};
use magi_angels::advantage::{CELL, Choice, HEAD};
use magi_angels::{Casting, Course, Entry, Standing, Want, answerer, enter};
use magi_council::NodeId;
use magi_council::engine::Responder;
use std::sync::atomic::AtomicBool;

/// Below this a plan is worth a look: a mission may end it.
const LITTLE: u8 = 25;

/// What a request would come to.
pub enum Weighed {
    Mission(Box<Casting>),
    /// No mission: a question, a program to start, work to go on with.
    Less(Entry),
}

fn node_ink(id: NodeId) -> Ink {
    Ink::Who(Responder::Node(id))
}

fn cell(text: impl std::fmt::Display, ink: Ink) -> Seg {
    Seg::new(format!("{text:<CELL$}"), ink)
}

/// The analysis as rows: how the request was read, what each node brings, how well it
/// fits every archangel. `●` marks who got the seat, `–` a seat that is closed to a node.
pub fn rows(c: &Casting) -> Vec<Row> {
    let (reading, analysis) = (&c.reading, &c.analysis);
    let mut read = vec![Seg::new("METATRON ", Ink::Text).bold(), Seg::new(reading.label(), Ink::Accent)];
    if !reading.reason.is_empty() {
        read.push(Seg::new(format!(" · {}", reading.reason), Ink::Soft));
    }
    read.push(Seg::new(format!(" ({})", reading.by), Ink::Muted));
    let mut out = vec![Row::new(read).hang(9)];
    if analysis.choices.is_empty() {
        return out;
    }

    let line = |head: &str, cells: Vec<Seg>| {
        let mut segs = vec![Seg::new(format!("{head:<HEAD$}"), Ink::Muted)];
        segs.extend(cells);
        Row::new(segs)
    };
    let nodes = &analysis.standing;
    out.push(line("", nodes.iter().map(|s| cell(s.node.name(), node_ink(s.node)).bold()).collect()));
    let model = |s: &Standing| cell(magi_text::one_line(&s.model, CELL - 1), Ink::Soft);
    out.push(line("model", nodes.iter().map(model).collect()));
    if nodes.iter().any(|s| s.quota.is_some()) {
        let plans = nodes.iter().zip(analysis.plans()).map(|(s, text)| {
            let little = s.quota.is_some_and(|q| q.left() < LITTLE);
            cell(text, if little { Ink::Alert } else { Ink::Soft })
        });
        out.push(line("plan left", plans.collect()));
    }
    out.extend(analysis.choices.iter().map(choice));
    out.extend(analysis.closed().into_iter().map(|c| Row::one(format!("– {c}"), Ink::Muted).hang(2)));
    out
}

/// `MICHAEL writes ● 10          8           –           +2 over BALTHASAR · +1 good at dev`
fn choice(c: &Choice) -> Row {
    let lead = c.seats.first().map_or(Ink::Muted, |id| node_ink(*id));
    let mut segs = vec![Seg::new(format!("{:<HEAD$}", format!("{} {}", c.angel.name(), c.job)), lead).bold()];
    for f in &c.fits {
        segs.push(if c.seats.contains(&f.node) {
            cell(format!("● {}", f.cell()), node_ink(f.node)).bold()
        } else {
            cell(format!("  {}", f.cell()), Ink::Muted)
        });
    }
    segs.push(Seg::new(c.why.clone(), Ink::Soft));
    Row::new(segs).hang((HEAD + CELL * c.fits.len()) as u16)
}

/// The line that starts what was weighed: `audit the login` becomes `:a the login`.
fn start(course: Course, request: &str) -> String {
    let (letter, word) = match course {
        Course::Create => return format!(":m {request}"),
        Course::Test => (":t", "test"),
        Course::Audit => (":a", "audit"),
    };
    let (first, rest) = request.split_once(char::is_whitespace).unwrap_or((request, ""));
    let said = if first.eq_ignore_ascii_case(word) { rest.trim_start() } else { request };
    format!("{letter} {said}").trim_end().to_string()
}

impl App {
    /// `:dispatch request`: the analysis alone. It takes the time of one small local
    /// call; the shell stays free meanwhile.
    pub(super) fn dispatch(&mut self, request: String) {
        if request.is_empty() {
            let text = "usage: :d <request> — who would do what, and why; nothing starts";
            return self.screen.say(text, Ink::Muted);
        }
        if self.git_errand(&request, &self.session.cwd.clone()) {
            return;
        }
        let Some(task) = self.brief_for(&request, &self.session.cwd.clone()) else { return };
        self.screen.log(vec![Seg::new("METATRON ", Ink::Text).bold(), Seg::new("weighs the request", Ink::Soft)]);
        let epoch = self.screen.epoch;
        let (team, cwd, tx) = (self.team(), self.session.cwd.clone(), self.tx.clone());
        std::thread::spawn(move || {
            let cancel = AtomicBool::new(false);
            // A command of the project's guide is a mission, whatever its name reads like.
            let less = Some(enter(&request, &request, true, &team.choir.metatron, &cancel));
            let less = less.filter(|e| e.want != Want::Work && task.course.is_none());
            let result = match less {
                Some(entry) => Ok(Weighed::Less(entry)),
                None => magi_mission::dispatch(&task, &cwd, &team, &cancel).map(|c| Weighed::Mission(Box::new(c))),
            };
            let _ = tx.send(Msg::Dispatch { epoch, request, result });
        });
    }

    pub(super) fn on_dispatch(&mut self, epoch: u64, request: String, result: Result<Weighed, String>) {
        let place = match &result {
            Ok(Weighed::Mission(c)) => c.reading.place,
            Ok(Weighed::Less(entry)) => entry.place,
            Err(_) => None,
        };
        if let Some(place) = place {
            self.usage.count(place);
        }
        if epoch != self.screen.epoch {
            return;
        }
        let line = match result {
            Err(e) => return self.screen.say(format!("◆ no mission is possible: {e}"), Ink::Alert),
            Ok(Weighed::Mission(c)) => {
                rows(&c).into_iter().for_each(|r| self.screen.push(r));
                start(c.reading.course, &request)
            }
            Ok(Weighed::Less(entry)) => {
                self.less(&entry);
                format!("?? {request}")
            }
        };
        // One Enter starts it, unless the user is typing or a mission is already open.
        if self.mission.is_none() && self.offer(line) {
            self.screen.push(Row::one("Enter starts it · Ctrl+U clears the line", Ink::Muted).note());
        }
    }

    /// No mission: what it is, and who would look.
    fn less(&mut self, entry: &Entry) {
        let mut segs = vec![Seg::new("METATRON ", Ink::Text).bold(), Seg::new(entry.label(), Ink::Accent)];
        segs.push(Seg::new(format!(" ({}): it needs no mission", entry.by), Ink::Muted));
        self.screen.push(Row::new(segs).hang(9));
        if entry.want == Want::Resume {
            return;
        }
        match answerer(entry, &self.nodes, &self.cfg, &self.choir, [None; 3], None) {
            Ok((a, why)) => self.screen.push(
                Row::new(vec![
                    Seg::new(a.full_name(), node_ink(a.id())).bold(),
                    Seg::new(format!(" would look · {why}"), Ink::Soft),
                ])
                .hang(2),
            ),
            Err(e) => self.screen.say(format!("◆ {e}"), Ink::Alert),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_weighed_can_be_started() {
        assert_eq!(start(Course::Create, "add a login"), ":m add a login");
        assert_eq!(start(Course::Audit, "Audit the login"), ":a the login");
        assert_eq!(start(Course::Audit, "audit"), ":a");
        assert_eq!(start(Course::Test, "does the export work?"), ":t does the export work?");
    }
}
