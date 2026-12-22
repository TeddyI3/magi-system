//! The tests of a mission. Remiel writes what is missing, says what is wrong and gives
//! the command that runs them; magi runs it (`bench`), so whether the tests ran and
//! passed is a fact, not something a model says.

use crate::review::{self, Issue, Severity};
use magi_text as text;
use serde_json::{Value, json};
use std::time::Duration;

const MAX_FOUND: usize = 15;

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
}

impl Trial {
    /// What Remiel found and is worth another round. The rest is told and left to the user.
    pub fn serious(&self) -> impl Iterator<Item = &Issue> {
        self.found.iter().filter(|i| i.severity != Severity::Low)
    }

    /// The work cannot be called good: the tests fail, or something that matters is wrong.
    pub fn failed(&self) -> bool {
        matches!(self.outcome, Outcome::Failed { .. }) || self.serious().next().is_some()
    }

    /// Something for Raphael: not what failed already before this work.
    pub fn to_fix(&self) -> bool {
        matches!(self.outcome, Outcome::Failed { before: false, .. }) || self.serious().next().is_some()
    }

    /// What is still wrong, if anything: the facts, since a number alone says nothing.
    pub fn trouble(&self) -> Option<String> {
        match &self.outcome {
            Outcome::Failed { .. } | Outcome::Impossible(_) => Some(self.headline()),
            _ => {
                let left: Vec<String> = self.serious().map(Issue::wire).collect();
                (!left.is_empty()).then(|| format!("REMIEL says this is still wrong: {}", left.join("; ")))
            }
        }
    }

    pub fn label(&self) -> &'static str {
        match &self.outcome {
            Outcome::Nothing => "no tests to run",
            Outcome::Passed => "tests pass",
            Outcome::Failed { before: false, .. } => "tests fail",
            Outcome::Failed { before: true, .. } => "tests fail, as they did before",
            Outcome::Impossible(_) => "tests not run",
        }
    }

    /// Everything but the details, on one line: ``tests pass: `cargo test`, 12 s · REMIEL
    /// found 2 low problems``.
    pub fn headline(&self) -> String {
        let mut s = self.label().to_string();
        if !self.command.is_empty() {
            s.push_str(&format!(": `{}`", self.command));
        }
        match &self.outcome {
            Outcome::Passed | Outcome::Failed { .. } => s.push_str(&format!(", {} s", self.took.as_secs().max(1))),
            Outcome::Impossible(why) => s.push_str(&format!(" ({why})")),
            Outcome::Nothing => {}
        }
        if !self.found.is_empty() {
            s.push_str(&format!(" · REMIEL found {}", review::tally(&self.found)));
        }
        s
    }

    /// For the other agents: the facts, then what is wrong, then the output that says why.
    pub fn as_text(&self) -> String {
        let mut s = self.headline();
        for extra in [&self.covered, &review::wire_all(&self.found)].into_iter().filter(|x| !x.is_empty()) {
            s.push('\n');
            s.push_str(extra);
        }
        if let Outcome::Failed { lines, .. } = &self.outcome {
            s.push_str("\noutput:\n");
            s.push_str(&lines.join("\n"));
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
    // On one line and in no quotes: it goes to a shell, inside the cage.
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
}
