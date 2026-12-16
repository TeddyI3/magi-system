//! Il router: decide se una riga è un comando, una domanda per il consiglio o
//! un comando rischioso che richiede una deliberazione.
//!
//! - [`lexer`]: legge la sintassi della shell (virgolette, separatori, `$(…)`)
//! - [`risk`]: classifica i comandi pericolosi
//! - [`privacy`]: oscura i segreti, riconosce esfiltrazioni e iniezioni

pub mod lexer;
mod privacy;
mod risk;

pub use privacy::{exfiltration, injection, redact};
pub use risk::{Risk, RiskClass, assess};

#[derive(Debug, Clone)]
pub enum Intent {
    Empty,
    /// `?? domanda` oppure `? domanda`
    Ask(String),
    /// `!cmd`: esecuzione diretta, nessun controllo del consiglio.
    Bypass(String),
    Shell {
        cmd: String,
        risk: Option<Risk>,
    },
}

pub fn classify(input: &str) -> Intent {
    let s = input.trim();
    if s.is_empty() {
        return Intent::Empty;
    }
    if let Some(q) = s.strip_prefix("??").or_else(|| s.strip_prefix("? ")) {
        return Intent::Ask(q.trim().to_string());
    }
    if let Some(c) = s.strip_prefix('!') {
        return Intent::Bypass(c.trim().to_string());
    }
    Intent::Shell { cmd: s.to_string(), risk: assess(s) }
}

/// Stima euristica di quanto ragionamento serve a una domanda (0–1).
pub fn complexity(q: &str) -> f32 {
    const HARD: [&str; 16] = [
        "perché",
        "perche",
        "why",
        "debug",
        "progetta",
        "architettura",
        "refactor",
        "confronta",
        "fallisce",
        "errore",
        "error",
        "bug",
        "ottimizza",
        "scrivi",
        "implementa",
        "analizza",
    ];
    const EASY: [&str; 8] =
        ["cos'è", "come si", "comando per", "sintassi", "flag", "quale comando", "come faccio", "elenca"];
    let lower = q.to_lowercase();
    let mut score = 0.3 + (q.chars().count() as f32 / 300.0).min(0.25);
    if HARD.iter().any(|k| lower.contains(k)) {
        score += 0.3;
    }
    if EASY.iter().any(|k| lower.contains(k)) {
        score -= 0.2;
    }
    score.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents() {
        assert!(matches!(classify("?? perché?"), Intent::Ask(q) if q == "perché?"));
        assert!(matches!(classify("? ciao"), Intent::Ask(_)));
        assert!(matches!(classify("!rm -rf x"), Intent::Bypass(_)));
        assert!(matches!(classify("   "), Intent::Empty));
        assert!(matches!(classify("rm -rf ./x"), Intent::Shell { risk: Some(_), .. }));
    }

    #[test]
    fn complexity_routes() {
        assert!(complexity("perché fallisce il test del router?") >= 0.6);
        assert!(complexity("comando per elencare i file nascosti") < 0.6);
    }
}
