//! The reviewer's ruling: JSON bound by a schema (where the CLI allows it), cleaned
//! and bounded before it reaches the terminal, Raphael or SEELE.

use magi_text as text;
use serde_json::{Value, json};

/// Issues kept at most, the most serious first.
const MAX_ISSUES: usize = 12;

/// From the best to the worst.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verdict {
    /// It can be applied as it is.
    Approve,
    /// It must be fixed.
    Changes,
    /// The approach is wrong or dangerous.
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
            Verdict::Approve => "APPROVES",
            Verdict::Changes => "ASKS FOR CHANGES",
            Verdict::Reject => "REJECTS",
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
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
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
    /// `file:line`, or just the file.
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
    /// The ruling as text, for the writer and for SEELE.
    pub fn as_text(&self) -> String {
        let mut s = format!("verdict: {}\nsummary: {}", self.verdict.label(), self.summary);
        for i in &self.issues {
            s.push_str(&format!("\n- [{}] {} — {}", i.severity.label(), i.place(), i.problem));
        }
        s
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.issues.iter().filter(|i| i.severity == severity).count()
    }
}

/// What several reviewers decide together: the strictest one counts. `None` without reviews.
pub fn strictest<'a>(reviews: impl IntoIterator<Item = &'a Review>) -> Option<Verdict> {
    reviews.into_iter().map(|r| r.verdict).max()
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

/// Reads the ruling even if the JSON has other text around it. A missing or unknown
/// verdict is an error: better no ruling than an invented one.
pub fn parse(raw: &str) -> Result<Review, String> {
    let start = raw.find('{').ok_or("the reviewer did not reply in JSON")?;
    let end = raw.rfind('}').filter(|e| *e > start).ok_or("the reviewer did not reply in JSON")?;
    let v: Value = serde_json::from_str(&raw[start..=end]).map_err(|e| format!("invalid reviewer JSON: {e}"))?;
    let verdict = match v["verdict"].as_str() {
        Some("approve") => Verdict::Approve,
        Some("changes") => Verdict::Changes,
        Some("reject") => Verdict::Reject,
        other => return Err(format!("invalid reviewer verdict: {other:?}")),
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
        let raw = "here {\"verdict\":\"changes\",\"summary\":\"almost\\u001b[2J\",\"issues\":[\
                   {\"severity\":\"low\",\"file\":\"a.py\",\"line\":0,\"problem\":\"unclear name\"},\
                   {\"severity\":\"high\",\"file\":\"b.py\",\"line\":12,\"problem\":\"division by zero\"},\
                   {\"severity\":\"medium\",\"file\":\"c.py\",\"line\":3,\"problem\":\"\"}]}";
        let r = parse(raw).unwrap();
        assert_eq!(r.verdict, Verdict::Changes);
        assert_eq!(r.summary, "almost");
        assert_eq!(r.issues.len(), 2, "an empty issue does not count");
        assert_eq!((r.issues[0].place(), r.issues[1].place()), ("b.py:12".to_string(), "a.py".to_string()));
        assert!(r.as_text().contains("- [high] b.py:12 — division by zero"));
    }

    #[test]
    fn no_verdict_no_review() {
        assert!(parse("{\"verdict\":\"ok\",\"summary\":\"\",\"issues\":[]}").is_err());
        assert!(parse("all good").is_err());
        let r = parse("{\"verdict\":\"approve\",\"summary\":\"good\",\"issues\":[]}").unwrap();
        assert_eq!((r.verdict, r.issues.len()), (Verdict::Approve, 0));
    }
}
