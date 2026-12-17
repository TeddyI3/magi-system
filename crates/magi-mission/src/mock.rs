//! The archangels without models: they make the whole flow testable, also in the demo,
//! without using up quotas. Michael puts the request in a file; Raguel asks for a change
//! in the first round and approves in the second.

use super::plan::{Part, Plan};
use super::review::{Issue, Review, Severity, Verdict};
use super::scout::Finding;
use super::trial::Trial;
use magi_backends::Reply;
use magi_council::NodeId;
use std::io::Write;
use std::path::Path;

pub(crate) const FILE: &str = "MISSION-DEMO.md";

pub(crate) fn explore(by: NodeId, focus: &str) -> Finding {
    Finding {
        by,
        focus: focus.into(),
        summary: "Nothing in the project does this yet (demo scout, no model).".into(),
        files: vec![format!("{FILE}: the file to create")],
        notes: Vec::new(),
    }
}

pub(crate) fn plan() -> Plan {
    Plan {
        approach: "Put the request in a note, then mark it as reviewed (demo planner, no model).".into(),
        parts: vec![Part {
            title: "the note".into(),
            steps: vec![format!("Create {FILE} with the request"), "Add the review note when asked".into()],
        }],
        files: vec![FILE.into()],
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

pub(crate) fn trial() -> Trial {
    Trial { ran: true, passed: true, summary: "Nothing to test in a note (demo).".into(), failures: Vec::new() }
}

pub(crate) fn review(round: u8) -> Review {
    if round == 1 {
        Review {
            verdict: Verdict::Changes,
            summary: "The review note is missing (demo reviewer, no model).".into(),
            issues: vec![Issue {
                severity: Severity::Low,
                file: FILE.into(),
                line: None,
                problem: "Add a line saying that the file was reviewed.".into(),
            }],
        }
    } else {
        Review {
            verdict: Verdict::Approve,
            summary: "The note is there: ready to apply (demo reviewer).".into(),
            issues: Vec::new(),
        }
    }
}
