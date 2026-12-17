//! Scrittore e revisore senza modelli: rendono provabile l'intero flusso, anche
//! nella demo, senza consumare quote. Lo scrittore mette la richiesta in un
//! file; il revisore chiede una modifica al primo giro e approva al secondo.

use super::plan::Plan;
use super::review::{Issue, Review, Severity, Verdict};
use magi_backends::Reply;
use std::io::Write;
use std::path::Path;

pub(crate) const FILE: &str = "MISSION-DEMO.md";

pub(crate) fn write(dir: &Path, brief: &str, round: u8) -> Result<Reply, String> {
    let path = dir.join(FILE);
    let done = if round == 1 {
        std::fs::write(&path, format!("# Mission (demo)\n\n{brief}\n")).map(|_| "Wrote")
    } else {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b"\nRevised after review.\n"))
            .map(|_| "Fixed")
    };
    let verb = done.map_err(|e| format!("{FILE}: {e}"))?;
    Ok(Reply { text: format!("{verb} {FILE} (demo writer, no model)."), ..Default::default() })
}

pub(crate) fn plan() -> Plan {
    Plan {
        approach: "Put the request in a note, then mark it as reviewed (demo planner, no model).".into(),
        steps: vec![format!("Create {FILE} with the request"), "Add the review note when asked".into()],
        files: vec![FILE.into()],
        risks: Vec::new(),
    }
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
