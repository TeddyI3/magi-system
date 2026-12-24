//! A goal that takes more than one mission: its steps, in the order in which they are done.
//! Each step is a mission like the others: the user starts it with Enter and approves its
//! result, and one agent at a time writes. The list is one small file for each project, in
//! the archive's folder; where it stands is read out of the archive: a step is done when a
//! mission that was asked for it got to its end. Nothing runs between one step and the next.

use crate::archive::{Archive, Entry};
use crate::guide::Brief;
use crate::register::{self, End};
use magi_angels::Course;
use magi_text as text;
use magi_text::fence::Fence;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// More than these are not steps, but a plan of each file.
const STEPS: usize = 9;
const STEP: usize = 600;

/// One mission still to be asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Step {
    /// `None`: METATRON reads it when it starts.
    pub course: Option<Course>,
    pub request: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Goal {
    /// What the user wants, in their words.
    pub text: String,
    /// When it was set, in seconds: earlier missions do not count.
    pub started: u64,
    pub steps: Vec<Step>,
    /// The steps that the user does without, from 0.
    pub skipped: Vec<usize>,
}

/// Where a step stands, and the mission that says so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Todo,
    /// A mission worked on it, and its work is not in the project.
    Tried(String),
    Done(String),
    Skipped,
}

impl State {
    pub fn over(&self) -> bool {
        matches!(self, State::Done(_) | State::Skipped)
    }
}

impl Goal {
    pub fn new(text: &str, steps: Vec<Step>) -> Goal {
        let started = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Goal { text: text.trim().to_string(), started, steps, skipped: Vec::new() }
    }

    /// Where each step stands, from the missions of the project (the newest first).
    pub fn states(&self, missions: &[Entry]) -> Vec<State> {
        let mut out: Vec<State> = (0..self.steps.len())
            .map(|i| if self.skipped.contains(&i) { State::Skipped } else { State::Todo })
            .collect();
        let since = |e: &&Entry| {
            let at = e.started.and_then(|t| t.duration_since(UNIX_EPOCH).ok());
            at.is_some_and(|t| t.as_secs() >= self.started)
        };
        for e in missions.iter().filter(since) {
            let Some(i) = self.step(&e.brief) else { continue };
            let done = End::of(&e.outcome) == End::Done;
            match &out[i] {
                State::Todo | State::Tried(_) if done => out[i] = State::Done(e.id.clone()),
                State::Todo => out[i] = State::Tried(e.id.clone()),
                _ => {}
            }
        }
        out
    }

    /// The step that a request is for: the user may have added words after it. Of two steps
    /// that begin alike, the longer.
    pub fn step(&self, request: &str) -> Option<usize> {
        let request = request.trim();
        let fits = |s: &&(usize, &Step)| request.starts_with(s.1.request.as_str());
        let all: Vec<(usize, &Step)> = self.steps.iter().enumerate().collect();
        all.iter().filter(fits).max_by_key(|(_, s)| s.request.len()).map(|(i, _)| *i)
    }

    /// The first step still to be done.
    pub fn next(&self, states: &[State]) -> Option<usize> {
        states.iter().position(|s| !s.over())
    }

    /// The line that starts the step `i`.
    pub fn line(&self, root: &Path, i: usize) -> String {
        register::command(self.steps[i].course, root, &self.steps[i].request)
    }

    /// `step 2 of 5`
    pub fn place(&self, i: usize) -> String {
        format!("step {} of {}", i + 1, self.steps.len())
    }

    fn file(archive: &Archive, root: &Path) -> PathBuf {
        let name: String =
            Sha256::digest(root.display().to_string().as_bytes()).iter().take(8).map(|b| format!("{b:02x}")).collect();
        archive.dir().join("goals").join(format!("{name}.json"))
    }

    /// The goal of the project at `root`, if it has one.
    pub fn load(archive: &Archive, root: &Path) -> Option<Goal> {
        let v: Value = serde_json::from_str(&std::fs::read_to_string(Goal::file(archive, root)).ok()?).ok()?;
        let steps: Vec<Step> = v["steps"].as_array()?.iter().filter_map(|s| s.as_str()).filter_map(step).collect();
        let skipped = v["skipped"].as_array().map(Vec::as_slice).unwrap_or_default();
        let skipped = skipped.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect();
        let text = v["goal"].as_str()?.to_string();
        (!steps.is_empty()).then_some(Goal { text, started: v["started"].as_u64()?, steps, skipped })
    }

    pub fn save(&self, archive: &Archive, root: &Path) -> Result<(), String> {
        let v = json!({
            "project": root.display().to_string(),
            "goal": self.text,
            "started": self.started,
            "steps": self.steps.iter().map(Step::wire).collect::<Vec<_>>(),
            "skipped": self.skipped,
        });
        archive.keep(&Goal::file(archive, root), serde_json::to_string_pretty(&v).unwrap_or_default().as_bytes())
    }

    pub fn forget(archive: &Archive, root: &Path) -> Result<(), String> {
        let file = Goal::file(archive, root);
        std::fs::remove_file(&file).map_err(|e| format!("{}: {e}", file.display()))
    }
}

impl Step {
    /// `make: a page for notes`: how it is written, and how whoever proposes steps writes it.
    fn wire(&self) -> String {
        match self.course {
            None => self.request.clone(),
            Some(c) => format!("{}: {}", word(c), self.request),
        }
    }
}

fn word(c: Course) -> &'static str {
    match c {
        Course::Create => "make",
        Course::Test => "test",
        Course::Audit => "audit",
    }
}

/// Reads `make: a page for notes`. Without the word it is a request like any other.
pub(crate) fn step(record: &str) -> Option<Step> {
    let record = text::one_line(record, STEP);
    let courses = [Course::Create, Course::Test, Course::Audit];
    let (first, rest) = record.split_once(':').unwrap_or((record.as_str(), ""));
    let course = courses.into_iter().find(|c| first.trim().eq_ignore_ascii_case(word(*c)));
    let request = if course.is_some() { rest.trim() } else { record.trim() }.trim_end_matches('.').to_string();
    (!request.is_empty()).then_some(Step { course, request })
}

/// The steps of a reply, in order.
pub(crate) fn steps(list: &Value) -> Vec<Step> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().filter_map(|s| s.as_str()).filter_map(step).take(STEPS).collect()
}

/// The steps that the user has already written: `a site for recipes: 1. the page 2. the
/// search`, or a list, one step a line. What comes before them is the goal.
pub fn listed(goal: &str) -> Option<(String, Vec<Step>)> {
    let found = numbered(goal).or_else(|| dashed(goal))?;
    let (before, steps) = found;
    let steps: Vec<Step> = steps.iter().filter_map(|s| step(s)).take(STEPS).collect();
    let before = before.trim().trim_end_matches(':').trim();
    let text = if before.is_empty() { steps.first()?.request.clone() } else { before.to_string() };
    (steps.len() > 1).then_some((text, steps))
}

/// `1. … 2. …`, `1) … 2) …`, on one line or more: the numbers must follow each other.
fn numbered(goal: &str) -> Option<(String, Vec<String>)> {
    let mut parts: Vec<String> = vec![String::new()];
    for word in goal.split_whitespace() {
        let n = parts.len();
        if [format!("{n}."), format!("{n})"), format!("({n})")].iter().any(|m| m == word) {
            parts.push(String::new());
            continue;
        }
        let part = parts.last_mut()?;
        if !part.is_empty() {
            part.push(' ');
        }
        part.push_str(word);
    }
    let before = parts.remove(0);
    let steps = parts.into_iter().map(|p| p.trim_end_matches([';', ',']).to_string()).collect::<Vec<_>>();
    (steps.len() > 1).then_some((before, steps))
}

fn dashed(goal: &str) -> Option<(String, Vec<String>)> {
    let mark = |l: &str| ["- ", "* ", "• "].iter().find_map(|m| l.trim_start().strip_prefix(m).map(String::from));
    let before: Vec<&str> = goal.lines().take_while(|l| mark(l).is_none()).collect();
    let steps: Vec<String> = goal.lines().filter_map(mark).collect();
    (steps.len() > 1).then(|| (before.join(" "), steps))
}

impl Brief {
    /// The mission is one step of a larger goal: what comes later is not to be done now.
    pub fn toward(mut self, goal: &Goal, states: &[State], i: usize) -> Brief {
        let tell = |(n, s): (usize, &State)| {
            let state = match s {
                _ if n == i => "now",
                State::Done(_) => "done",
                State::Skipped => "not wanted",
                _ => "later",
            };
            format!("{} {state}: {}", n + 1, goal.steps[n].request)
        };
        let list: Vec<String> = states.iter().enumerate().map(tell).collect();
        self.task.push_str(&format!(
            "\n\nThis is {} toward a goal of the user. Do this step and nothing of those that come later: they are \
             missions of their own. Leave the project working.\n{}",
            goal.place(i),
            Fence::new().wrap("goal", &format!("{}\n{}", goal.text, list.join("\n")))
        ));
        self.short.push_str(&format!("\n({} toward: {})", goal.place(i), text::one_line(&goal.text, 200)));
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;
    use std::time::Duration;

    fn requests(steps: &[Step]) -> Vec<&str> {
        steps.iter().map(|s| s.request.as_str()).collect()
    }

    #[test]
    fn steps_are_read_as_the_user_writes_them() {
        let (goal, steps) = listed("a site for recipes: 1. the page of a recipe; (2) search by name 3) tags").unwrap();
        assert_eq!(goal, "a site for recipes");
        assert_eq!(requests(&steps), ["the page of a recipe", "search by name", "tags"]);
        let (goal, steps) =
            listed("un sito\n1) la pagina\n2) la ricerca.\n3) test: la ricerca con gli accenti").unwrap();
        assert_eq!((goal.as_str(), requests(&steps)[1]), ("un sito", "la ricerca"));
        assert_eq!((steps[2].course, steps[2].request.as_str()), (Some(Course::Test), "la ricerca con gli accenti"));
        let (goal, steps) = listed("- the page\n- the search").unwrap();
        assert_eq!((goal.as_str(), steps.len()), ("the page", 2));
        for none in ["a site for recipes", "version 2. is out", "1. only one", "- only one"] {
            assert_eq!(listed(none), None, "{none}");
        }
        let v = serde_json::json!(["make: the model in store.py.", "audit: the login", "", "Test: it all", 3]);
        let read = steps_of(&v);
        assert_eq!(
            read,
            [
                (Some(Course::Create), "the model in store.py"),
                (Some(Course::Audit), "the login"),
                (Some(Course::Test), "it all")
            ]
        );
    }

    fn steps_of(v: &Value) -> Vec<(Option<Course>, &'static str)> {
        steps(v).into_iter().map(|s| (s.course, &*Box::leak(s.request.into_boxed_str()))).collect()
    }

    fn entry(id: &str, brief: &str, outcome: &str, started: u64) -> Entry {
        let started = Some(UNIX_EPOCH + Duration::from_secs(started));
        let text = |s: &str| s.to_string();
        Entry { id: text(id), brief: text(brief), outcome: text(outcome), started, ..Entry::default() }
    }

    #[test]
    fn where_a_goal_stands_is_read_from_the_missions() {
        let (_, steps) = listed("1. add tests 2. add tests for the login 3. the page").unwrap();
        let mut goal = Goal { started: 100, ..Goal::new("x", steps) };
        let missions = [
            entry("dev_3", "add tests for the login, and the logout too", "discarded", 130),
            entry("dev_2", "add tests", "applied although a reviewer did not approve it", 120),
            entry("dev_1", "the page", "applied", 90),
        ];
        let states = goal.states(&missions);
        assert_eq!(
            states,
            [State::Done("dev_2".into()), State::Tried("dev_3".into()), State::Todo],
            "not the older one"
        );
        assert_eq!(goal.next(&states), Some(1));
        goal.skipped.push(1);
        let states = goal.states(&missions);
        assert_eq!((goal.next(&states), goal.place(2).as_str()), (Some(2), "step 3 of 3"));
        assert_eq!(goal.line(Path::new("/x"), 2), ":mission the page");

        let brief = Brief::plain("the page").toward(&goal, &states, 2);
        assert!(brief.task.contains("step 3 of 3 toward") && brief.task.contains("1 done: add tests\n2 not wanted:"));
        assert!(brief.said == "the page" && brief.short.ends_with("(step 3 of 3 toward: x)"), "{}", brief.short);
    }

    #[test]
    fn a_goal_is_one_small_file_for_each_project() {
        let dir = TempDir::new();
        let archive = Archive::new(dir.0.join("archive"));
        let (root, other) = (Path::new("/work/demo"), Path::new("/work/other"));
        let mut goal = Goal::new("a site", steps(&serde_json::json!(["make: the page", "audit: the login"])));
        goal.skipped.push(0);
        goal.save(&archive, root).unwrap();
        assert_eq!(Goal::load(&archive, root), Some(goal));
        assert_eq!((Goal::load(&archive, other), archive.list().len()), (None, 0), "it is no mission");
        Goal::forget(&archive, root).unwrap();
        assert!(Goal::load(&archive, root).is_none() && Goal::forget(&archive, root).is_err());
    }
}
