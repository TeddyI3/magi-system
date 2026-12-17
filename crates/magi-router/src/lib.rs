//! Il router: decide se una riga è un comando, una domanda per il consiglio o
//! un comando rischioso che richiede una deliberazione.
//!
//! - [`lexer`]: legge la sintassi della shell (virgolette, separatori, `$(…)`)
//! - [`risk`]: classifica i comandi pericolosi
//! - [`privacy`]: oscura i segreti, riconosce esfiltrazioni e iniezioni
//! - [`paths`]: i file che eseguono codice da soli (CI, hook, script di build)

pub mod lexer;
mod paths;
mod privacy;
mod risk;

pub use paths::{autorun, npm_lifecycle};
pub use privacy::{exfiltration, injection, redact, redact_code, secrets_in_code};
pub use risk::{Risk, RiskClass, assess};

#[derive(Debug, Clone)]
pub enum Intent {
    Empty,
    /// `?? domanda` oppure `? domanda`
    Ask(String),
    /// `!cmd`: esecuzione diretta, nessun controllo del consiglio.
    Bypass(String),
    /// `:missione richiesta`: un nodo scrive in una copia, un altro rivede, l'utente approva.
    /// Il testo resta intero (niente lexer: «un'app» non è una virgoletta aperta).
    Mission(String),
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
    for word in [":mission", ":missione"] {
        if let Some(rest) = s.strip_prefix(word)
            && (rest.is_empty() || rest.starts_with(char::is_whitespace))
        {
            return Intent::Mission(rest.trim().to_string());
        }
    }
    if let Some(c) = s.strip_prefix('!') {
        return Intent::Bypass(c.trim().to_string());
    }
    Intent::Shell { cmd: s.to_string(), risk: assess(s) }
}

/// Una domanda che in realtà chiede di scrivere codice: meglio una missione.
pub fn looks_like_work(q: &str) -> bool {
    const VERBS: [&str; 17] = [
        "create",
        "write",
        "implement",
        "add",
        "build",
        "generate",
        "develop",
        "crea",
        "scrivi",
        "implementa",
        "aggiungi",
        "costruisci",
        "genera",
        "sviluppa",
        "realizza",
        "rifattorizza",
        "refactor",
    ];
    let first = q.split_whitespace().next().unwrap_or("").to_lowercase();
    VERBS.iter().any(|v| first.starts_with(v))
}

/// Stima euristica di quanto ragionamento serve a una domanda (0–1).
pub fn complexity(q: &str) -> f32 {
    const HARD: [&str; 22] = [
        "design",
        "compare",
        "fails",
        "optimi",
        "implement",
        "analy",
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
    const EASY: [&str; 13] = [
        "what is",
        "how do i",
        "command to",
        "syntax",
        "which command",
        "cos'è",
        "come si",
        "comando per",
        "sintassi",
        "flag",
        "quale comando",
        "come faccio",
        "elenca",
    ];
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
        assert!(matches!(classify(":missione crea un'app"), Intent::Mission(b) if b == "crea un'app"));
        assert!(matches!(classify(":mission   x"), Intent::Mission(b) if b == "x"));
        assert!(matches!(classify(":missione"), Intent::Mission(b) if b.is_empty()));
        assert!(matches!(classify(":missionex"), Intent::Shell { .. }));
    }

    #[test]
    fn work_requests_are_recognised() {
        assert!(looks_like_work("crea una webapp per le note"));
        assert!(looks_like_work("Aggiungi i test al parser"));
        assert!(!looks_like_work("come si crea un branch?"));
        assert!(!looks_like_work("perché fallisce il build?"));
    }

    #[test]
    fn complexity_routes() {
        assert!(complexity("perché fallisce il test del router?") >= 0.6);
        assert!(complexity("comando per elencare i file nascosti") < 0.6);
    }
}
