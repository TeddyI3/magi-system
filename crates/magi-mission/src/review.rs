//! The reviewer's ruling: JSON bound by a schema (where the CLI allows it), cleaned
//! and bounded before it reaches the terminal, Raphael or SEELE. Its issues travel as
//! one line each ([`crate::wire`]).

use crate::wire;
use magi_text as text;
use serde_json::{Value, json};

/// Issues kept at most, the most serious first.
const MAX_ISSUES: usize = 20;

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
    /// How agents write it: `H`, `M`, `L`.
    pub fn letter(self) -> char {
        match self {
            Severity::High => 'H',
            Severity::Medium => 'M',
            Severity::Low => 'L',
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Severity::High => "high",
            Severity::Medium => "medium",
            Severity::Low => "low",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Issue {
    pub severity: Severity,
    /// Empty when it concerns the whole work.
    pub file: String,
    pub line: Option<u32>,
    pub problem: String,
    /// What to do about it, if the reviewer says.
    pub fix: String,
}

impl Issue {
    /// `file:line`, or just the file.
    pub fn place(&self) -> String {
        match self.line {
            Some(l) => format!("{}:{l}", self.file),
            None => self.file.clone(),
        }
    }

    /// `H src/auth.rs:40 empty password accepted -> reject it`: how agents read it.
    pub fn wire(&self) -> String {
        let mut s = self.severity.letter().to_string();
        for piece in [&self.place(), &self.problem].into_iter().filter(|p| !p.is_empty()) {
            s.push(' ');
            s.push_str(piece);
        }
        if !self.fix.is_empty() {
            s.push_str(" -> ");
            s.push_str(&self.fix);
        }
        s
    }
}

/// `2 low problems`, `4 problems: 1 high, 3 low`.
pub(crate) fn tally<'a>(issues: impl IntoIterator<Item = &'a Issue>) -> String {
    tally_of("problem", issues)
}

/// The same for what is called otherwise: `2 low new problems`.
pub(crate) fn tally_of<'a>(noun: &str, issues: impl IntoIterator<Item = &'a Issue>) -> String {
    let all: Vec<Severity> = issues.into_iter().map(|i| i.severity).collect();
    let by: Vec<(usize, &str)> = [Severity::High, Severity::Medium, Severity::Low]
        .into_iter()
        .map(|s| (all.iter().filter(|x| **x == s).count(), s.label()))
        .filter(|(n, _)| *n > 0)
        .collect();
    let noun = if all.len() == 1 { noun.to_string() } else { format!("{noun}s") };
    match by.as_slice() {
        [(n, only)] => format!("{n} {only} {noun}"),
        _ => {
            let by: Vec<String> = by.iter().map(|(n, label)| format!("{n} {label}")).collect();
            format!("{} {noun}: {}", all.len(), by.join(", "))
        }
    }
}

/// The issues for an agent, one a line.
pub fn wire_all<'a>(issues: impl IntoIterator<Item = &'a Issue>) -> String {
    let mut lines: Vec<String> = issues.into_iter().map(Issue::wire).collect();
    let mut seen = std::collections::HashSet::new();
    lines.retain(|l| seen.insert(l.clone()));
    lines.join("\n")
}

#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub verdict: Verdict,
    pub summary: String,
    pub issues: Vec<Issue>,
}

impl Review {
    /// The ruling as text, for the other agents and for SEELE.
    pub fn as_text(&self) -> String {
        let mut s = format!("{}: {}", self.verdict.label().to_lowercase(), self.summary);
        if !self.issues.is_empty() {
            s.push('\n');
            s.push_str(&wire_all(&self.issues));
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
            "issues": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["verdict", "summary", "issues"],
        "additionalProperties": false
    })
}

/// The issues of a list in a reply: one line each, or (from a model that prefers it) an
/// object with the same facts. Most serious first, at most `max`.
pub(crate) fn issues(list: &Value, max: usize) -> Vec<Issue> {
    let one = |v: &Value| match v {
        Value::Object(o) => {
            let get = |k: &str, max| text::one_line(o.get(k).and_then(Value::as_str).unwrap_or(""), max);
            let problem = get("problem", 500);
            (!problem.is_empty()).then(|| Issue {
                severity: match get("severity", 10).as_str() {
                    "high" => Severity::High,
                    "low" => Severity::Low,
                    _ => Severity::Medium,
                },
                file: get("file", 200),
                line: o.get("line").and_then(Value::as_u64).filter(|l| *l > 0).map(|l| l.min(u32::MAX.into()) as u32),
                problem,
                fix: get("fix", 300),
            })
        }
        v => wire::issue(v.as_str()?),
    };
    let mut out: Vec<Issue> = list.as_array().into_iter().flatten().filter_map(one).collect();
    out.sort_by_key(|i| i.severity);
    out.truncate(max);
    out
}

/// Reads the ruling even if the JSON has other text around it. A missing or unknown
/// verdict is an error: better no ruling than an invented one.
pub fn parse(raw: &str) -> Result<Review, String> {
    let json = text::json_object(raw).ok_or("the reviewer did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid reviewer JSON: {e}"))?;
    let verdict = match v["verdict"].as_str() {
        Some("approve") => Verdict::Approve,
        Some("changes") => Verdict::Changes,
        Some("reject") => Verdict::Reject,
        other => return Err(format!("invalid reviewer verdict: {other:?}")),
    };
    let summary = text::one_line(v["summary"].as_str().unwrap_or(""), 600);
    let issues = issues(&v["issues"], MAX_ISSUES);
    // Trifles are told, but they do not send the work back.
    let trifles = !issues.is_empty() && issues.iter().all(|i| i.severity == Severity::Low);
    let verdict = if verdict == Verdict::Changes && trifles { Verdict::Approve } else { verdict };
    Ok(Review { verdict, summary, issues })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reviews_parse_sort_and_clean() {
        let raw = "here {\"verdict\":\"changes\",\"summary\":\"almost\\u001b[2J\",\"issues\":[\
                   \"L a.py unclear name\",\"H b.py:12 division by zero -> check n first\",\"M c.py:3\",\
                   {\"severity\":\"medium\",\"file\":\"d.py\",\"line\":0,\"problem\":\"as an object\"}]}";
        let r = parse(raw).unwrap();
        assert_eq!((r.verdict, r.summary.as_str()), (Verdict::Changes, "almost"));
        let places: Vec<String> = r.issues.iter().map(Issue::place).collect();
        assert_eq!(places, ["b.py:12", "d.py", "a.py"], "an issue without a problem does not count");
        assert_eq!(
            r.as_text(),
            "asks for changes: almost\nH b.py:12 division by zero -> check n first\nM d.py as an object\nL a.py unclear name"
        );
    }

    #[test]
    fn no_verdict_no_review() {
        assert!(parse("{\"verdict\":\"ok\",\"summary\":\"\",\"issues\":[]}").is_err());
        assert!(parse("all good").is_err());
        let r = parse("{\"verdict\":\"approve\",\"summary\":\"good\",\"issues\":[]}").unwrap();
        assert_eq!((r.verdict, r.issues.len()), (Verdict::Approve, 0));
    }

    #[test]
    fn the_same_issue_is_told_once() {
        let i = wire::issue("H a.py:1 x").unwrap();
        assert_eq!(wire_all([&i, &i.clone()]), "H a.py:1 x");
    }

    #[test]
    fn trifles_do_not_send_the_work_back() {
        let ruling = |verdict: &str, issues: &str| {
            parse(&format!(r#"{{"verdict":"{verdict}","summary":"s","issues":[{issues}]}}"#)).unwrap().verdict
        };
        assert_eq!(ruling("changes", r#""L a.rs:1 a typo -> fix it""#), Verdict::Approve);
        assert_eq!(ruling("changes", r#""L a.rs:1 a typo","M a.rs:2 wrong sum""#), Verdict::Changes);
        assert_eq!(ruling("changes", ""), Verdict::Changes, "the summary says what is wrong");
        assert_eq!(ruling("reject", r#""L a.rs:1 a typo""#), Verdict::Reject);
    }
}
