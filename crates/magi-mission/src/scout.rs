//! What Uriel brings back: facts, one a line, each with its place in the project. JSON
//! bound by a schema, cleaned and bounded before it reaches the terminal, Gabriel or
//! Michael.

use crate::wire;
use magi_council::NodeId;
use magi_text as text;
use serde_json::{Value, json};

const MAX_FACTS: usize = 14;

/// What each Uriel looks at, most useful first: the second and the third come only with
/// more scouts.
pub const FOCUS: [(&str, &str); 3] = [
    (
        "the code the request touches",
        "find what the request touches: which files and functions, how they work today, who calls them.",
    ),
    (
        "conventions and similar code",
        "find how the project does things: its style, how it is built and tested, and existing code that already does \
         something similar and can be reused.",
    ),
    (
        "what could break",
        "find what could break: other users of the code involved, configuration, data formats, edge cases the request \
         does not mention.",
    ),
];

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub by: NodeId,
    /// What it was looking at.
    pub focus: String,
    /// `src/auth.rs:12-40 login(): checks the password`, most important first.
    pub facts: Vec<String>,
}

/// The findings as they are passed on.
pub fn as_text(findings: &[Finding]) -> String {
    findings.iter().map(|f| format!("{}:\n{}", f.focus, f.facts.join("\n"))).collect::<Vec<_>>().join("\n")
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {"facts": {"type": "array", "items": {"type": "string"}}},
        "required": ["facts"],
        "additionalProperties": false
    })
}

pub fn parse(raw: &str, by: NodeId, focus: &str) -> Result<Finding, String> {
    let json = text::json_object(raw).ok_or("the scout did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid scout JSON: {e}"))?;
    let facts = wire::records(&v["facts"], MAX_FACTS, 400);
    if facts.is_empty() {
        Err("the scout found nothing".into())
    } else {
        Ok(Finding { by, focus: focus.into(), facts })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_parse_clean_and_read_well() {
        let raw = "{\"facts\":[\"a.py:3 f(): one\\u001b[2J file\",\"\",\"tests: pytest\"]}";
        let f = parse(raw, NodeId::Casper, "the code").unwrap();
        assert_eq!(as_text(&[f.clone(), f]), "the code:\na.py:3 f(): one file\ntests: pytest\n".repeat(2).trim_end());
        assert!(parse("{\"facts\":[]}", NodeId::Casper, "x").is_err());
    }
}
