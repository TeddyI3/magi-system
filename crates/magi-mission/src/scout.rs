//! What Uriel brings back: JSON bound by a schema, cleaned and bounded before it
//! reaches the terminal, Gabriel or Michael.

use magi_council::NodeId;
use magi_text as text;
use serde_json::{Value, json};

const MAX_ITEMS: usize = 12;

/// What each Uriel looks at, most useful first: the second and the third come only with
/// more scouts.
pub const FOCUS: [(&str, &str); 3] = [
    (
        "the code the request touches",
        "Find the code the request touches: which files and functions, how they work today, who calls them.",
    ),
    (
        "conventions and similar code",
        "Find how the project does things: its style, how it is built and tested, and existing code that already \
         does something similar and can be reused.",
    ),
    (
        "what could break",
        "Find what could break: other users of the code involved, configuration, data formats, edge cases the \
         request does not mention.",
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub by: NodeId,
    /// What it was looking at.
    pub focus: String,
    pub summary: String,
    /// `path: why it matters`
    pub files: Vec<String>,
    pub notes: Vec<String>,
}

impl Finding {
    pub fn as_text(&self) -> String {
        let mut s = format!("On {}: {}", self.focus, self.summary);
        for f in &self.files {
            s.push_str(&format!("\n- {f}"));
        }
        for n in &self.notes {
            s.push_str(&format!("\n* {n}"));
        }
        s
    }
}

pub fn as_text(findings: &[Finding]) -> String {
    findings.iter().map(Finding::as_text).collect::<Vec<_>>().join("\n\n")
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "summary": {"type": "string"},
            "files": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"path": {"type": "string"}, "why": {"type": "string"}},
                    "required": ["path", "why"],
                    "additionalProperties": false
                }
            },
            "notes": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["summary", "files", "notes"],
        "additionalProperties": false
    })
}

pub fn parse(raw: &str, by: NodeId, focus: &str) -> Result<Finding, String> {
    let json = text::json_object(raw).ok_or("the scout did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid scout JSON: {e}"))?;
    let items = |key: &str| v[key].as_array().cloned().unwrap_or_default();
    let files = items("files")
        .iter()
        .filter_map(|f| {
            let path = text::one_line(f["path"].as_str()?, 200);
            let why = text::one_line(f["why"].as_str().unwrap_or(""), 300);
            (!path.is_empty()).then(|| if why.is_empty() { path } else { format!("{path}: {why}") })
        })
        .take(MAX_ITEMS)
        .collect();
    let notes = items("notes")
        .iter()
        .filter_map(|n| n.as_str())
        .map(|n| text::one_line(n, 400))
        .filter(|n| !n.is_empty())
        .take(MAX_ITEMS)
        .collect();
    let summary = text::one_line(v["summary"].as_str().unwrap_or(""), 1000);
    let found = Finding { by, focus: focus.to_string(), summary, files, notes };
    if found.summary.is_empty() && found.files.is_empty() { Err("the scout found nothing".into()) } else { Ok(found) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_parse_clean_and_read_well() {
        let raw = "{\"summary\":\"one\\u001b[2J file\",\"files\":[{\"path\":\"a.py\",\"why\":\"has f\"},{\"path\":\"\",\"why\":\"x\"}],\"notes\":[\"\",\"uses pytest\"]}";
        let f = parse(raw, NodeId::Casper, "the code").unwrap();
        assert_eq!(f.as_text(), "On the code: one file\n- a.py: has f\n* uses pytest");
        assert!(parse("{\"summary\":\"\",\"files\":[],\"notes\":[]}", NodeId::Casper, "x").is_err());
    }
}
