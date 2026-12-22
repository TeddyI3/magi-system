//! The archangels without models: they make the whole flow testable, also in the demo,
//! without using up quotas. Michael puts the request in a file; Raguel asks for a change
//! in the first round and approves in the second. What they say is marked as a demo.

use super::audit::{Answer, Report, Verdict as Checked};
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
    Ok(Reply { text: format!("Wrote {FILE} (demo writer, no model)."), ..Default::default() })
}

pub(crate) fn fix(dir: &Path) -> Result<Reply, String> {
    std::fs::OpenOptions::new()
        .append(true)
        .open(dir.join(FILE))
        .and_then(|mut f| f.write_all(b"\nRevised after review.\n"))
        .map_err(|e| format!("{FILE}: {e}"))?;
    Ok(Reply { text: format!("Fixed {FILE} (demo, no model)."), ..Default::default() })
}

/// The command is real, and magi really runs it.
pub(crate) fn trial(course: Course) -> Trial {
    let command = if course == Course::Test { "test -d .".to_string() } else { format!("test -s {FILE}") };
    Trial { command, covered: "that the file is there (demo tester, no model)".into(), ..Default::default() }
}

fn note(line: Option<u32>, problem: &str) -> Issue {
    Issue { severity: Severity::Low, file: FILE.into(), line, problem: problem.into(), fix: String::new() }
}

pub(crate) fn review(round: u8) -> Review {
    if round == 1 {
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
    Report { by, area: area.into(), covered: "nothing (demo auditor, no model)".into(), issues }
}

/// The first finding stands, the others are refuted.
pub(crate) fn check(findings: usize) -> Vec<Answer> {
    let one = |number| {
        let verdict = if number == 1 { Checked::Confirmed } else { Checked::Refuted };
        Answer { number, verdict, severity: None, note: "demo checker, no model".into(), same: None }
    };
    (1..=findings).map(one).collect()
}
