//! Il giudizio del revisore: JSON vincolato da schema (dove la CLI lo
//! permette), ripulito e limitato prima di arrivare al terminale, allo
//! scrittore o a SEELE.

use magi_text as text;
use serde_json::{Value, json};

/// Problemi tenuti al massimo, i più gravi per primi.
const MAX_ISSUES: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// Si può applicare così com'è.
    Approve,
    /// Va corretto.
    Changes,
    /// L'approccio è sbagliato o pericoloso.
    Reject,
}

impl Verdict {
    pub fn kanji(self) -> &'static str {
        match self {
            Verdict::Approve => "承認",
            Verdict::Changes => "修正",
            Verdict::Reject => "否決",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Verdict::Approve => "APPROVA",
            Verdict::Changes => "CHIEDE MODIFICHE",
            Verdict::Reject => "RESPINGE",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    High,
    Medium,
    Low,
}

impl Severity {
    pub fn label(self) -> &'static str {
        match self {
            Severity::High => "alta",
            Severity::Medium => "media",
            Severity::Low => "bassa",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Issue {
    pub severity: Severity,
    pub file: String,
    pub line: Option<u32>,
    pub problem: String,
}

impl Issue {
    /// `file:riga`, o solo il file.
    pub fn place(&self) -> String {
        match self.line {
            Some(l) => format!("{}:{l}", self.file),
            None => self.file.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub verdict: Verdict,
    pub summary: String,
    pub issues: Vec<Issue>,
}

impl Review {
    /// Il giudizio in testo, per lo scrittore e per SEELE.
    pub fn as_text(&self) -> String {
        let mut s = format!("verdetto: {}\nsintesi: {}", self.verdict.label(), self.summary);
        for i in &self.issues {
            s.push_str(&format!("\n- [{}] {} — {}", i.severity.label(), i.place(), i.problem));
        }
        s
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.issues.iter().filter(|i| i.severity == severity).count()
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "verdict": {"type": "string", "enum": ["approve", "changes", "reject"]},
            "summary": {"type": "string"},
            "issues": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "severity": {"type": "string", "enum": ["high", "medium", "low"]},
                        "file": {"type": "string"},
                        "line": {"type": "integer"},
                        "problem": {"type": "string"}
                    },
                    "required": ["severity", "file", "line", "problem"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["verdict", "summary", "issues"],
        "additionalProperties": false
    })
}

/// Legge il giudizio anche se il JSON è circondato da altro testo. Un verdetto
/// mancante o sconosciuto è un errore: meglio nessun giudizio che uno inventato.
pub fn parse(raw: &str) -> Result<Review, String> {
    let start = raw.find('{').ok_or("il revisore non ha risposto in JSON")?;
    let end = raw.rfind('}').filter(|e| *e > start).ok_or("il revisore non ha risposto in JSON")?;
    let v: Value = serde_json::from_str(&raw[start..=end]).map_err(|e| format!("JSON del revisore non valido: {e}"))?;
    let verdict = match v["verdict"].as_str() {
        Some("approve") => Verdict::Approve,
        Some("changes") => Verdict::Changes,
        Some("reject") => Verdict::Reject,
        other => return Err(format!("verdetto del revisore non valido: {other:?}")),
    };
    let mut issues: Vec<Issue> = v["issues"]
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|i| {
                    let problem = text::one_line(i["problem"].as_str().unwrap_or(""), 500);
                    (!problem.is_empty()).then(|| Issue {
                        severity: match i["severity"].as_str() {
                            Some("high") => Severity::High,
                            Some("low") => Severity::Low,
                            _ => Severity::Medium,
                        },
                        file: text::one_line(i["file"].as_str().unwrap_or(""), 200),
                        line: i["line"].as_u64().filter(|l| *l > 0).map(|l| l.min(u32::MAX as u64) as u32),
                        problem,
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    issues.sort_by_key(|i| i.severity);
    issues.truncate(MAX_ISSUES);
    Ok(Review { verdict, summary: text::one_line(v["summary"].as_str().unwrap_or(""), 600), issues })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviews_parse_sort_and_clean() {
        let raw = "ecco {\"verdict\":\"changes\",\"summary\":\"quasi\\u001b[2J\",\"issues\":[\
                   {\"severity\":\"low\",\"file\":\"a.py\",\"line\":0,\"problem\":\"nome poco chiaro\"},\
                   {\"severity\":\"high\",\"file\":\"b.py\",\"line\":12,\"problem\":\"divisione per zero\"},\
                   {\"severity\":\"medium\",\"file\":\"c.py\",\"line\":3,\"problem\":\"\"}]}";
        let r = parse(raw).unwrap();
        assert_eq!(r.verdict, Verdict::Changes);
        assert_eq!(r.summary, "quasi");
        assert_eq!(r.issues.len(), 2, "un problema vuoto non conta");
        assert_eq!((r.issues[0].place(), r.issues[1].place()), ("b.py:12".to_string(), "a.py".to_string()));
        assert!(r.as_text().contains("- [alta] b.py:12 — divisione per zero"));
    }

    #[test]
    fn no_verdict_no_review() {
        assert!(parse("{\"verdict\":\"ok\",\"summary\":\"\",\"issues\":[]}").is_err());
        assert!(parse("tutto bene").is_err());
        let r = parse("{\"verdict\":\"approve\",\"summary\":\"bene\",\"issues\":[]}").unwrap();
        assert_eq!((r.verdict, r.issues.len()), (Verdict::Approve, 0));
    }
}
