//! The archangels without models: they make the whole flow testable, also in the demo,
//! without using up quotas. Michael puts the request in a file; Raguel asks for a change
//! in the first round and approves in the second. What they say is marked as a demo.

use super::audit::{Answer, Reach, Report, Verdict as Checked};
use super::plan::{Part, Plan};
use super::review::{Issue, Review, Severity, Verdict};
use super::scout::Finding;
use super::trial::Trial;
use magi_angels::Course;
use magi_backends::Reply;
use magi_council::NodeId;
use std::io::Write;
use std::path::Path;

pub(crate) const FILE: &str = "MISSION-DEMO.md";

pub(crate) fn explore(by: NodeId, focus: &str) -> Finding {
    let facts = vec![format!("{FILE} the file to create"), "nothing does this yet (demo scout, no model)".into()];
    Finding { by, focus: focus.into(), facts }
}

pub(crate) fn plan() -> Plan {
    Plan {
        approach: "Put the request in a note, then mark it as reviewed (demo planner, no model).".into(),
        parts: vec![Part {
            title: "the note".into(),
            steps: vec![format!("{FILE} create it with the request"), "add the review note when asked".into()],
        }],
        risks: Vec::new(),
    }
}

pub(crate) fn write(dir: &Path, brief: &str) -> Result<Reply, String> {
    std::fs::write(dir.join(FILE), format!("# Mission (demo)\n\n{brief}\n")).map_err(|e| format!("{FILE}: {e}"))?;
    let note = if brief.contains(REMEMBERS) {
        "\nnote: demo-file — The demo has no model: it only writes a file."
    } else {
        ""
    };
    Ok(Reply { text: format!("Wrote {FILE} (demo writer, no model).{note}"), ..Default::default() })
}

pub(crate) fn fix(dir: &Path) -> Result<Reply, String> {
    std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(FILE))
        .and_then(|mut f| f.write_all(b"\nRevised after review.\n"))
        .map_err(|e| format!("{FILE}: {e}"))?;
    Ok(Reply { text: format!("Fixed {FILE} (demo, no model)."), ..Default::default() })
}

/// In a request: the demo's writer has something to say to the next mission.
pub(crate) const REMEMBERS: &str = "demo: the writer leaves a note";

/// In a request: how many fixes the demo's tests want before they pass.
pub(crate) const STUBBORN: &str = "demo: the tests want fixes ";

/// In a request: with the second fix the demo's tests cannot run any more.
pub(crate) const LOST: &str = "demo: the tests get lost";
/// In a request: the demo's tester leaves a file of its own.
pub(crate) const WRITES_TESTS: &str = "demo: the tester writes a file";
/// In a request: the demo's reviewer has nothing to ask.
pub(crate) const CONTENT: &str = "demo: the reviewer approves at once";

/// The command is real, and magi really runs it.
pub(crate) fn trial(dir: &Path, course: Course, brief: &str) -> Result<Trial, String> {
    if brief.contains(WRITES_TESTS) {
        std::fs::write(dir.join("test_demo.txt"), "a test\n").map_err(|e| format!("test_demo.txt: {e}"))?;
    }
    let fixes = brief.split_once(STUBBORN).and_then(|(_, n)| n.split_whitespace().next()?.parse::<u8>().ok());
    let command = match (course, fixes) {
        (Course::Test, _) => "test -d .".to_string(),
        (_, Some(n)) => format!("test $(grep -c Revised {FILE}) -ge {n}"),
        _ if brief.contains(LOST) => format!("if test $(grep -c Revised {FILE}) -ge 2; then exit 127; else exit 1; fi"),
        _ => format!("test -s {FILE}"),
    };
    Ok(Trial { command, covered: "that the file is there (demo tester, no model)".into(), ..Default::default() })
}

fn note(line: Option<u32>, problem: &str) -> Issue {
    Issue { severity: Severity::Low, file: FILE.into(), line, problem: problem.into(), fix: String::new() }
}

pub(crate) fn review(round: u8, brief: &str) -> Review {
    if round == 1 && !brief.contains(CONTENT) {
        Review {
            verdict: Verdict::Changes,
            summary: "The review note is missing (demo reviewer, no model).".into(),
            issues: vec![note(None, "add a line saying that the file was reviewed")],
        }
    } else {
        Review {
            verdict: Verdict::Approve,
            summary: "The note is there: ready to apply (demo reviewer).".into(),
            issues: Vec::new(),
        }
    }
}

pub(crate) fn audit(by: NodeId, area: &str) -> Report {
    let issues = vec![note(Some(area.len() as u32), &format!("demo finding on {area}: no model read the project"))];
    Report { by, area: area.into(), covered: "nothing (demo auditor, no model)".into(), reach: Reach::Share, issues }
}

/// The first finding stands, the others are refuted.
pub(crate) fn check(findings: usize) -> Vec<Answer> {
    let one = |number| {
        let verdict = if number == 1 { Checked::Confirmed } else { Checked::Refuted };
        Answer { number, verdict, severity: None, note: "demo checker, no model".into(), same: None }
    };
    (1..=findings).map(one).collect()
}
