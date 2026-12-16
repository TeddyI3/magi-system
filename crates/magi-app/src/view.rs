//! Ciò che l'app vuole mostrare, senza sapere come: righe fatte di segmenti con
//! un *inchiostro* semantico ("errore", "SEELE", "chi parla"). L'interfaccia
//! traduce gli inchiostri nei colori del suo tema. Così l'app non dipende da
//! nessuna libreria grafica e si prova senza terminale.

use magi_council::engine::Responder;
use std::time::SystemTime;

/// Il ruolo di un pezzo di testo, non il suo colore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// Il testo scritto dall'utente.
    Text,
    /// Output dei comandi, testo delle risposte.
    Soft,
    /// Etichette e note secondarie.
    Muted,
    /// Tasti, avvisi, il prompt dopo un comando riuscito.
    Accent,
    /// Errori, stderr, blocchi.
    Alert,
    /// Approvazioni, codice suggerito, la cartella corrente.
    Good,
    /// Privacy: segreti oscurati.
    Privacy,
    /// SEELE.
    Seele,
    /// Chi parla: un nodo del consiglio o SEELE.
    Who(Responder),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub text: String,
    pub ink: Ink,
    pub bold: bool,
}

impl Seg {
    pub fn new(text: impl Into<String>, ink: Ink) -> Seg {
        Seg { text: text.into(), ink, bold: false }
    }

    pub fn bold(mut self) -> Seg {
        self.bold = true;
        self
    }
}

/// Una riga della scrollback o del registro.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row(pub Vec<Seg>);

impl Row {
    pub fn new(segs: Vec<Seg>) -> Row {
        Row(segs)
    }

    pub fn one(text: impl Into<String>, ink: Ink) -> Row {
        Row(vec![Seg::new(text, ink)])
    }

    pub fn blank() -> Row {
        Row(Vec::new())
    }

    /// Il testo senza inchiostri (per il contesto delle domande, per i test).
    pub fn text(&self) -> String {
        self.0.iter().map(|s| s.text.as_str()).collect()
    }
}

/// Una voce del registro del router, con l'ora in cui è successa.
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at: SystemTime,
    pub row: Row,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_text_and_roles() {
        let r = Row::new(vec![Seg::new("SEELE ", Ink::Seele).bold(), Seg::new("veto", Ink::Alert)]);
        assert_eq!(r.text(), "SEELE veto");
        assert!(r.0[0].bold && !r.0[1].bold);
    }
}
