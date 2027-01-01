//! What magi remembers, in the shell: `:project` shows what it knows of the project
//! ([`magi_mission::register`]), `:goal` gets to something in several missions, `:missed`
//! says that a request was taken for something else. All of it is read from the archive, or
//! written there; nothing runs meanwhile.

use super::App;
use super::entrance::{Asking, Door};
use super::view::{Ink, Row, Seg};
use magi_mission::archive::{self, Archive};
use magi_mission::goal::{self, State};
use magi_mission::misread::{self, Misread};
use magi_mission::register::Onward;
use magi_mission::{Goal, Register, Step, Told};
use std::path::{Path, PathBuf};

/// Missions and decisions that `:project` shows; of the problems all of them.
const SHOWN: usize = 6;

/// What `:project` shows, for the shell and for `magi --project`.
pub fn project_page(known: &Register, root: &Path) -> Vec<Row> {
    let name = root.file_name().map_or_else(|| root.display().to_string(), |n| n.to_string_lossy().into_owned());
    let (open, all) = (known.open().count(), known.known.len());
    let aside = if all > open { format!(" · {} set aside", all - open) } else { String::new() };
    let mut out = vec![Row::new(vec![
        Seg::new(format!("{name} "), Ink::Text).bold(),
        Seg::new(
            format!("{} · {}{aside}", count(known.missions.len(), "mission"), count(open, "open problem")),
            Ink::Soft,
        ),
    ])];
    if let Some(goal) = &known.goal {
        out.extend(goal_rows(goal, &goal.states(&known.missions)));
    }
    let title = |out: &mut Vec<Row>, text: &str| out.push(Row::one(text, Ink::Muted));
    if !known.missions.is_empty() {
        title(&mut out, "the last missions");
    }
    for e in known.missions.iter().take(SHOWN) {
        out.push(
            Row::new(vec![
                Seg::new(format!("  {:<14}", e.id), Ink::Accent),
                Seg::new(magi_text::one_line(ended(&e.outcome), 60), Ink::Soft),
                Seg::new(format!("  {}", magi_text::one_line(&e.brief, 70)), Ink::Text),
            ])
            .hang(16),
        );
    }
    if !known.decided.is_empty() {
        title(&mut out, "what you decided");
    }
    for d in known.decided.iter().take(SHOWN) {
        out.push(Row::one(format!("  {}", magi_text::one_line(d, 200)), Ink::Text).hang(2));
    }
    if !known.known.is_empty() {
        title(&mut out, "problems found and not mended yet");
    }
    for (i, k) in known.known.iter().enumerate() {
        let place = if k.issue.file.is_empty() { String::new() } else { format!("{} ", k.issue.place()) };
        let level = if k.aside { "aside" } else { k.issue.severity.label() };
        out.push(
            Row::new(vec![
                Seg::new(format!("  {:>2} ", i + 1), Ink::Text).bold(),
                Seg::new(format!("{level:<7}"), if k.aside { Ink::Muted } else { Ink::Accent }),
                Seg::new(place, Ink::Soft),
                Seg::new(magi_text::one_line(&k.issue.problem, 240), if k.aside { Ink::Muted } else { Ink::Text }),
                Seg::new(format!(" ({})", k.seen.first().map_or("", |id| id)), Ink::Muted),
            ])
            .hang(12),
        );
    }
    out
}

fn goal_rows(goal: &Goal, states: &[State]) -> Vec<Row> {
    let next = goal.next(states);
    let mut out = vec![Row::new(vec![
        Seg::new("goal ", Ink::Accent).bold(),
        Seg::new(magi_text::one_line(&goal.text, 200), Ink::Text),
        Seg::new(next.map_or(" · reached".into(), |i| format!(" · {}", goal.place(i))), Ink::Soft),
    ])];
    for (i, (step, state)) in goal.steps.iter().zip(states).enumerate() {
        let (mark, ink, note) = match state {
            State::Done(id) => ("✓", Ink::Good, format!(" ({id})")),
            State::Skipped => ("–", Ink::Muted, " (skipped)".into()),
            State::Tried(id) => ("▸", Ink::Accent, format!(" ({id} is not in the project)")),
            State::Todo if next == Some(i) => ("▸", Ink::Accent, String::new()),
            State::Todo => ("·", Ink::Muted, String::new()),
        };
        let text = if state.over() { Ink::Muted } else { Ink::Text };
        out.push(
            Row::new(vec![
                Seg::new(format!("  {mark} {} ", i + 1), ink),
                Seg::new(magi_text::one_line(&step.request, 300), text),
                Seg::new(note, Ink::Muted),
            ])
            .hang(6),
        );
    }
    out
}

/// How a mission ended, without where its copy is.
fn ended(outcome: &str) -> &str {
    outcome.split_once(": the copy stays").map_or(outcome, |(how, _)| how)
}

fn count(n: usize, what: &str) -> String {
    if n == 1 { format!("1 {what}") } else { format!("{n} {what}s") }
}

impl App {
    /// The archive and what it knows of the project the shell is in.
    fn remembered(&mut self) -> Option<(Archive, Register, PathBuf)> {
        let Some(archive) = self.archive() else {
            self.screen.say("◆ no archive: HOME is not set", Ink::Alert);
            return None;
        };
        let root = self.project();
        let known = Register::of(&archive, &root);
        Some((archive, known, root))
    }

    fn hint(&mut self, text: impl Into<String>) {
        self.screen.push(Row::one(text, Ink::Muted).note());
    }

    /// `:project`: what is known of it. `:project drop 3` sets a problem aside, `:project
    /// keep 3` takes it back.
    pub(super) fn show_project(&mut self, change: Option<(bool, &str)>) {
        let Some((archive, mut known, root)) = self.remembered() else { return };
        if let Some((drop, number)) = change {
            let n = number.parse::<usize>().ok().and_then(|n| n.checked_sub(1));
            let Some(it) = n.and_then(|n| known.known.get(n)) else {
                return self.screen.say(format!("no problem {number} here · :project lists them"), Ink::Muted);
            };
            if let Err(e) = it.set_aside(&archive, drop) {
                return self.screen.say(format!("◆ {e}"), Ink::Alert);
            }
            known = Register::of(&archive, &root);
        }
        if known.is_empty() {
            return self.screen.say("nothing is known of this project yet: no mission has worked here", Ink::Muted);
        }
        project_page(&known, &root).into_iter().for_each(|r| self.screen.push(r));
        let found = known.open().next().and_then(|k| k.seen.first().cloned());
        self.hint(match found {
            Some(id) => format!(":mission fix what {id} found · :project drop 1 if it is no problem for you"),
            None => "?? go on takes up what comes next".to_string(),
        });
    }

    /// `:goal`: where it stands. `:goal skip`, `:goal drop`, or a new one: its steps as the
    /// user lists them, or as GABRIEL proposes them.
    pub(super) fn goal(&mut self, said: String) {
        let Some((archive, known, root)) = self.remembered() else { return };
        let next = known.next_step(&root);
        match (said.as_str(), known.goal) {
            ("" | "skip" | "drop", None) => {
                self.screen.say("no goal here · :goal <what you want to get to> splits it into missions", Ink::Muted);
            }
            ("", Some(goal)) => {
                goal_rows(&goal, &goal.states(&known.missions)).into_iter().for_each(|r| self.screen.push(r));
                self.offer_step(next);
            }
            ("skip", Some(mut goal)) => {
                let Some(i) = goal.next(&goal.states(&known.missions)) else {
                    return self.screen.say("every step is done", Ink::Muted);
                };
                goal.skipped.push(i);
                self.set_goal(&archive, &root, &goal);
            }
            ("drop", Some(_)) => match Goal::forget(&archive, &root) {
                Ok(()) => self.screen.say("◆ goal dropped: what its missions made stays", Ink::Soft),
                Err(e) => self.screen.say(format!("◆ {e}"), Ink::Alert),
            },
            (_, Some(_)) if next.is_some() => {
                self.screen.say("◆ there is a goal here already: :goal shows it, :goal drop leaves it", Ink::Accent);
            }
            (_, _) => match goal::listed(&said) {
                Some((text, steps)) => self.set_goal(&archive, &root, &Goal::new(&text, steps)),
                None => self.split(said),
            },
        }
    }

    /// Writes the goal down and shows where it stands.
    fn set_goal(&mut self, archive: &Archive, root: &Path, goal: &Goal) {
        match goal.save(archive, root) {
            Ok(()) => self.goal(String::new()),
            Err(e) => self.screen.say(format!("◆ {e}"), Ink::Alert),
        }
    }

    /// The steps that somebody proposes: nothing starts before the user has read them.
    pub(super) fn on_split(&mut self, asked: Asking, result: Result<Told<Vec<Step>>, String>) {
        let told = match result {
            Ok(told) => told,
            Err(e) => return self.nobody_answered(&asked, &e),
        };
        self.usage.count(told.from.place);
        if told.tokens.output > 0 {
            self.hint(told.tokens.label());
        }
        if let [only] = told.what.as_slice() {
            self.screen.say("◆ one mission is enough for this", Ink::Soft);
            let line = magi_mission::register::command(only.course, &self.project(), &only.request);
            return self.offer_step(Some(Onward { why: String::new(), line: Some(line) }));
        }
        let Some((archive, _, root)) = self.remembered() else { return };
        self.set_goal(&archive, &root, &Goal::new(&asked.request, told.what));
    }

    fn split(&mut self, goal: String) {
        let asking = self.asking(goal, Door::Goal, String::new());
        self.look(asking, magi_angels::Entry::question());
    }

    /// Puts the next step where Enter starts it.
    fn offer_step(&mut self, next: Option<Onward>) {
        let Some(Onward { line: Some(line), .. }) = next else {
            return self.hint("every step is done · a new :goal takes the place of this one");
        };
        let text = if self.offer(line) {
            "Enter starts it, as it is or as you change its end · :goal skip does without it"
        } else {
            "?? go on starts the next step"
        };
        self.hint(text);
    }

    /// A mission is over: if it was a step of the goal, what comes next is told.
    pub(super) fn step_over(&mut self, brief: &str, root: &Path) {
        let Some(known) = self.archive().map(|a| Register::of(&a, root)) else { return };
        let Some(goal) = &known.goal else { return };
        let states = goal.states(&known.missions);
        let Some(i) = goal.step(brief).filter(|i| matches!(states[*i], State::Done(_))) else { return };
        let Some(n) = goal.next(&states) else {
            let text = format!("◆ {} done: the goal is reached", goal.place(i));
            return self.screen.say(text, Ink::Good);
        };
        let what = magi_text::one_line(&goal.steps[n].request, 160);
        self.screen.say(format!("◆ {} done · next: {what}", goal.place(i)), Ink::Good);
        self.offer_step(known.next_step(root));
    }

    /// `N` on a mission: it is not what the user asked. What they say goes on the line.
    pub(super) fn not_asked(&mut self) {
        let Some(id) = self.shown().map(|m| m.label()) else { return };
        match self.mission.as_mut() {
            Some(m) if self.reading.is_none() => m.open = false,
            _ => self.reading = None,
        }
        let text = if self.offer(format!(":missed {id} ")) {
            "say what you wanted instead, or just Enter · :base reads it, the request itself stays out".to_string()
        } else {
            format!(":missed {id} and what you wanted instead")
        };
        self.hint(text);
    }

    /// `:missed [id] [words]`: of a mission, or of the last request.
    pub(super) fn missed(&mut self, said: &str) {
        let (first, rest) = said.split_once(char::is_whitespace).unwrap_or((said, ""));
        let named = archive::valid_id(first);
        let (mission, words) = if named { (Some(first.to_string()), rest) } else { (None, said) };
        let read = match &mission {
            Some(id) => self.read_as(id),
            None => self.entrance.read_as.clone(),
        };
        let Some(read) = read else {
            let text = "nothing to say it of · :missed <id of the mission> <what you wanted instead>";
            return self.screen.say(text, Ink::Muted);
        };
        let Some(archive) = self.archive() else { return };
        match misread::note(&archive, &Misread::new(mission, &read, words)) {
            Ok(()) => {
                self.screen.say(format!("◆ noted: magi had read it as {read}"), Ink::Soft);
                self.hint(":base learns from it · what you asked is not in the note, only what you say of it");
            }
            Err(e) => self.screen.say(format!("◆ {e}"), Ink::Alert),
        }
    }

    /// What METATRON made of a mission: `create · dev · medium`.
    fn read_as(&self, id: &str) -> Option<String> {
        let here = self.shelf.iter().chain(&self.mission).find(|m| m.name.as_deref() == Some(id));
        if let Some(c) = here.and_then(|m| m.casting.as_ref()) {
            return Some(c.reading.label());
        }
        let stored = self.archive()?.load(id)?.entry;
        let kind = id.split('_').next().unwrap_or_default().to_string();
        Some(stored.course.map_or(kind.clone(), |c| format!("{} · {kind}", c.key())))
    }
}
