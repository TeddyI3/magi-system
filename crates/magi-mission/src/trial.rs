//! The tests of a mission. Remiel writes what is missing, says what is wrong and gives
//! the command that runs them; magi runs it (`bench`), so whether the tests ran and
//! passed is a fact, not something a model says. Next to that command magi runs the
//! project's whole suite, when its files tell how: a command that leaves out the test
//! that fails is not a pass.

use crate::review::{self, Issue, Severity};
use magi_text as text;
use serde_json::{Value, json};
use std::time::Duration;

const MAX_FOUND: usize = 20;

/// What happened when magi ran the tests.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum Outcome {
    /// There was nothing to run.
    #[default]
    Nothing,
    Passed,
    /// They fail: the lines of the output that say why.
    Failed {
        lines: Vec<String>,
        before: bool,
    },
    /// They could not run, and why: a missing dependency, no time…
    Impossible(String),
}

/// How a run is told: it passes, it fails, it fails as before, it did not run.
const TESTS: [&str; 4] = ["tests pass", "tests fail", "tests fail, as they did before", "tests not run"];
const SUITE: [&str; 4] =
    ["whole suite passes", "whole suite fails", "whole suite fails, as it did before", "whole suite not run"];

impl Outcome {
    /// It fails, and it did not before this work.
    fn new_failure(&self) -> bool {
        matches!(self, Outcome::Failed { before: false, .. })
    }

    fn lines(&self) -> &[String] {
        if let Outcome::Failed { lines, .. } = self { lines } else { &[] }
    }

    fn word(&self, words: [&'static str; 4]) -> &'static str {
        match self {
            Outcome::Nothing => "no tests to run",
            Outcome::Passed => words[0],
            Outcome::Failed { before: false, .. } => words[1],
            Outcome::Failed { before: true, .. } => words[2],
            Outcome::Impossible(_) => words[3],
        }
    }

    /// ``tests pass: `cargo test`, 12 s``
    fn told(&self, words: [&'static str; 4], command: &str, took: Duration) -> String {
        let mut s = self.word(words).to_string();
        if !command.is_empty() {
            s.push_str(&format!(": `{command}`"));
        }
        match self {
            Outcome::Passed | Outcome::Failed { .. } => s.push_str(&format!(", {} s", took.as_secs().max(1))),
            Outcome::Impossible(why) => s.push_str(&format!(" ({why})")),
            Outcome::Nothing => {}
        }
        s
    }
}

/// The project's whole suite, as magi ran it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Suite {
    pub command: String,
    pub outcome: Outcome,
    pub took: Duration,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Trial {
    /// The shell command that runs the tests; empty when there is nothing to run.
    pub command: String,
    /// What they cover and what they leave out, in Remiel's words.
    pub covered: String,
    /// What Remiel found wrong.
    pub found: Vec<Issue>,
    pub outcome: Outcome,
    pub took: Duration,
    /// The whole suite, unless `command` runs it already or nobody knows how to.
    pub suite: Option<Suite>,
}

impl Trial {
    /// What Remiel found and is worth another round. The rest is told and left to the user.
    pub fn serious(&self) -> impl Iterator<Item = &Issue> {
        self.found.iter().filter(|i| i.severity != Severity::Low)
    }

    /// The work cannot be called good: the tests fail, or something that matters is wrong.
    /// The whole suite counts when it fails because of this work: what was red before is
    /// told, and is nobody's fault here.
    pub fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Failed { .. }) || self.to_fix()
    }

    /// The tests fail because of this work, its own or the whole suite.
    pub fn new_failure(&self) -> bool {
        self.outcome.new_failure() || self.suite.as_ref().is_some_and(|s| s.outcome.new_failure())
    }

    /// Worse than `before`: a new failure, or tests that passed and no longer do, or no longer run.
    pub fn worse_than(&self, before: &Trial) -> bool {
        let suite = |t: &Trial| t.suite.as_ref().is_some_and(|s| s.outcome == Outcome::Passed);
        let own = |t: &Trial| t.outcome == Outcome::Passed;
        self.new_failure() || (own(before) && !own(self)) || (suite(before) && !suite(self))
    }

    /// Something for Raphael: not what failed already before this work.
    pub fn to_fix(&self) -> bool {
        self.new_failure() || self.serious().next().is_some()
    }

    /// What is still wrong, if anything: the facts, since a number alone says nothing.
    pub fn trouble(&self) -> Option<String> {
        let suite = self.suite.as_ref().is_some_and(|s| s.outcome.new_failure());
        if suite || matches!(self.outcome, Outcome::Failed { .. } | Outcome::Impossible(_)) {
            return Some(self.headline());
        }
        let left: Vec<String> = self.serious().map(Issue::wire).collect();
        (!left.is_empty()).then(|| format!("REMIEL says this is still wrong: {}", left.join("; ")))
    }

    /// The run that says most: a failure of this work, then one that was there before, then
    /// the tester's own command, then the whole suite.
    fn telling(&self) -> (&Outcome, [&'static str; 4]) {
        let own = (&self.outcome, TESTS);
        let Some(suite) = self.suite.as_ref().map(|s| (&s.outcome, SUITE)) else { return own };
        let level = |o: &Outcome| match o {
            Outcome::Failed { before: false, .. } => 0,
            Outcome::Failed { before: true, .. } => 1,
            Outcome::Nothing => 3,
            Outcome::Passed | Outcome::Impossible(_) => 2,
        };
        if level(suite.0) < level(own.0) { suite } else { own }
    }

    pub fn label(&self) -> &'static str {
        let (outcome, words) = self.telling();
        outcome.word(words)
    }

    /// How it went, for whoever picks a colour: `None` when there is nothing to judge.
    pub fn good(&self) -> Option<bool> {
        match self.telling().0 {
            _ if self.failed() => Some(false),
            Outcome::Passed => Some(true),
            _ => None,
        }
    }

    /// The tests that the command skips by name, as it says it: `-k 'not slow'`. A pass
    /// that leaves something out is told with what it leaves out.
    pub fn left_out(&self) -> Option<String> {
        const SKIPS: [&str; 5] = ["--deselect", "--ignore", "--skip", "--testPathIgnorePatterns", "--exclude"];
        let c = &self.command;
        let from = |at: usize| {
            let end = [" && ", " | ", "; "].iter().filter_map(|stop| c[at..].find(stop)).min();
            text::one_line(c[at..end.map_or(c.len(), |e| at + e)].trim(), 120)
        };
        let not = ["-k \"not ", "-k 'not ", "-k=\"not ", "-k='not "].iter().filter_map(|k| c.find(k));
        SKIPS.iter().filter_map(|k| c.find(k)).chain(not).min().map(from)
    }

    /// Everything but the details, on one line: ``tests pass: `cargo test`, 12 s · REMIEL
    /// found 2 low problems``.
    pub fn headline(&self) -> String {
        let mut parts = Vec::new();
        if !self.command.is_empty() || self.suite.is_none() {
            parts.push(self.outcome.told(TESTS, &self.command, self.took));
        }
        parts.extend(self.left_out().map(|what| format!("it leaves tests out: `{what}`")));
        parts.extend(self.suite.as_ref().map(|s| s.outcome.told(SUITE, &s.command, s.took)));
        if !self.found.is_empty() {
            parts.push(format!("REMIEL found {}", review::tally(&self.found)));
        }
        parts.join(" · ")
    }

    /// The output that says why something fails: the command's own, then the whole suite's.
    pub fn output(&self) -> Vec<String> {
        let mut out = self.outcome.lines().to_vec();
        out.extend(
            self.suite.iter().flat_map(|s| s.outcome.lines()).filter(|l| !self.outcome.lines().contains(l)).cloned(),
        );
        out
    }

    /// For the other agents: the facts, then what is wrong, then the output that says why.
    pub fn as_text(&self) -> String {
        let mut s = self.headline();
        for extra in [&self.covered, &review::wire_all(&self.found)].into_iter().filter(|x| !x.is_empty()) {
            s.push('\n');
            s.push_str(extra);
        }
        let output = self.output();
        if !output.is_empty() {
            s.push_str("\noutput:\n");
            s.push_str(&output.join("\n"));
        }
        s
    }
}

/// `1 problem`, `3 problems`.
pub(crate) fn problems(n: usize) -> String {
    format!("{n} problem{}", if n == 1 { "" } else { "s" })
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "command": {"type": "string"},
            "covered": {"type": "string"},
            "failures": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["command", "covered", "failures"],
        "additionalProperties": false
    })
}

/// Reads Remiel's report. The tests have not run yet.
pub fn parse(raw: &str) -> Result<Trial, String> {
    let json = text::json_object(raw).ok_or("the tester did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid tester JSON: {e}"))?;
    let (Some(command), Some(covered)) = (v["command"].as_str(), v["covered"].as_str()) else {
        return Err("the tester did not say how to run the tests".into());
    };
    // On one line and in no quotes: it goes to a shell.
    let command = text::one_line(command.trim().trim_matches('`'), 400);
    let found = review::issues(&v["failures"], MAX_FOUND);
    Ok(Trial { command, covered: text::one_line(covered, 500), found, ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_report_says_how_to_run_the_tests_and_nothing_about_the_result() {
        let raw = r#"{"command":"`npm test`","covered":"parser; not the network","failures":["H src/a.js:3 expected 2, got 3"]}"#;
        let mut t = parse(raw).unwrap();
        assert_eq!((t.command.as_str(), t.label()), ("npm test", "no tests to run"));
        t.outcome = Outcome::Passed;
        assert!(t.failed() && t.to_fix(), "a defect counts even if every test passes");
        assert_eq!(t.headline(), "tests pass: `npm test`, 1 s · REMIEL found 1 high problem");
        assert_eq!(t.trouble().unwrap(), "REMIEL says this is still wrong: H src/a.js:3 expected 2, got 3");
        assert!(parse(r#"{"summary":"all good"}"#).is_err(), "better nothing than an invented result");
    }

    #[test]
    fn a_trifle_is_told_and_costs_no_round() {
        let raw = r#"{"command":"make test","covered":"all","failures":["L a.py:9 odd spacing","L a.py:12 a typo"]}"#;
        let t = Trial { outcome: Outcome::Passed, ..parse(raw).unwrap() };
        assert!(!t.failed() && !t.to_fix() && t.trouble().is_none());
        assert!(t.headline().ends_with("· REMIEL found 2 low problems") && t.as_text().contains("a typo"));
    }

    #[test]
    fn only_new_failures_are_for_raphael() {
        let failed = |before| Trial {
            command: "make test".into(),
            outcome: Outcome::Failed { lines: vec!["a != b".into()], before },
            took: Duration::from_secs(9),
            ..Default::default()
        };
        assert!(failed(false).failed() && failed(false).to_fix());
        assert!(failed(true).failed() && !failed(true).to_fix(), "old failures are told, not chased");
        assert_eq!(failed(false).as_text(), "tests fail: `make test`, 9 s\noutput:\na != b");
        let not_run = Trial { outcome: Outcome::Impossible("no pytest here".into()), ..failed(false) };
        assert!(!not_run.failed() && not_run.headline().ends_with("(no pytest here)"));
    }

    #[test]
    fn a_suite_that_no_longer_passes_is_worse() {
        let trial = |outcome, suite: Option<Outcome>| Trial {
            outcome,
            suite: suite.map(|outcome| Suite { outcome, ..Default::default() }),
            ..Default::default()
        };
        let gone = || Outcome::Impossible("no time".into());
        let good = trial(Outcome::Passed, Some(Outcome::Passed));
        assert!(!good.worse_than(&good));
        assert!(
            trial(Outcome::Passed, None).worse_than(&good) && trial(Outcome::Passed, Some(gone())).worse_than(&good)
        );
        assert!(trial(gone(), Some(Outcome::Passed)).worse_than(&good));
        let never = trial(Outcome::Passed, Some(gone()));
        assert!(!never.worse_than(&never) && !good.worse_than(&never), "it could not run before either");
    }

    /// As it happened: the tester's command left out by name the one test that failed, and
    /// the mission closed with "tests pass".
    #[test]
    fn a_command_that_leaves_a_red_test_out_is_not_the_whole_story() {
        let suite = |before| Suite {
            command: "python3 -B -m unittest discover -s tests".into(),
            outcome: Outcome::Failed { lines: vec!["FAIL: test_menu".into()], before },
            took: Duration::from_secs(3),
        };
        let mut t = Trial {
            command: "pytest -q -k 'not test_menu' && echo ok".into(),
            outcome: Outcome::Passed,
            took: Duration::from_secs(2),
            suite: Some(suite(true)),
            ..Default::default()
        };
        assert_eq!(t.label(), "whole suite fails, as it did before");
        assert_eq!(
            t.headline(),
            "tests pass: `pytest -q -k 'not test_menu' && echo ok`, 2 s · it leaves tests out: `-k 'not test_menu'` · \
             whole suite fails, as it did before: `python3 -B -m unittest discover -s tests`, 3 s"
        );
        assert!(!t.failed() && !t.to_fix() && t.trouble().is_none(), "it was red before: told, not blamed");
        assert_eq!(t.good(), None, "and not a clean pass either");
        t.suite = Some(suite(false));
        assert!(t.failed() && t.to_fix() && t.good() == Some(false), "this work broke it");
        assert!(t.as_text().ends_with("output:\nFAIL: test_menu") && t.trouble().is_some());

        // Nobody tested, magi ran the suite: that is all there is to tell.
        let alone = Trial { suite: Some(Suite { outcome: Outcome::Passed, ..suite(false) }), ..Default::default() };
        assert_eq!((alone.label(), alone.good()), ("whole suite passes", Some(true)));
        assert!(alone.headline().starts_with("whole suite passes: `python3"), "{}", alone.headline());
        assert!(Trial::default().headline() == "no tests to run" && Trial::default().good().is_none());
    }
}
