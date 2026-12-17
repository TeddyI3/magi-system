//! Scrittore e revisore senza modelli: rendono provabile l'intero flusso, anche
//! nella demo, senza consumare quote. Lo scrittore mette la richiesta in un
//! file; il revisore chiede una modifica al primo giro e approva al secondo.

use super::review::{Issue, Review, Severity, Verdict};
use magi_backends::Reply;
use std::io::Write;
use std::path::Path;

pub(crate) const FILE: &str = "MISSIONE-DEMO.md";

pub(crate) fn write(dir: &Path, brief: &str, round: u8) -> Result<Reply, String> {
    let path = dir.join(FILE);
    let done = if round == 1 {
        std::fs::write(&path, format!("# Missione (demo)\n\n{brief}\n")).map(|_| "Ho scritto")
    } else {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .and_then(|mut f| f.write_all(b"\nRivisto dopo la revisione.\n"))
            .map(|_| "Ho corretto")
    };
    let verb = done.map_err(|e| format!("{FILE}: {e}"))?;
    Ok(Reply { text: format!("{verb} {FILE} (scrittore demo, nessun modello)."), ..Default::default() })
}

pub(crate) fn review(round: u8) -> Review {
    if round == 1 {
        Review {
            verdict: Verdict::Changes,
            summary: "Manca la nota di revisione (revisore demo, nessun modello).".into(),
            issues: vec![Issue {
                severity: Severity::Low,
                file: FILE.into(),
                line: None,
                problem: "Aggiungi una riga che dica che il file è stato rivisto.".into(),
            }],
        }
    } else {
        Review {
            verdict: Verdict::Approve,
            summary: "La nota c'è: si può applicare (revisore demo).".into(),
            issues: Vec::new(),
        }
    }
}
