//! What Uriel brings back: facts, one a line, each with its place in the project, or with
//! its address when it comes from the web; and what the others will lack ([`Lack`]). JSON
//! bound by a schema, cleaned and bounded before it reaches the terminal or the other agents.

use crate::needs::{self, Lack};
use crate::wire;
use magi_angels::Agent;
use magi_council::NodeId;
use magi_text as text;
use serde_json::{Value, json};

const MAX_FACTS: usize = 14;
/// From the web: all that the others will know of the world outside.
const MAX_SOURCED: usize = 40;

/// What each Uriel looks at in the project, most useful first: the second and the third
/// come only with more scouts.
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

/// The same for the ones who go on the web.
pub const ABROAD: [(&str, &str); 3] = [
    ("the web: the answer", "find what the request asks about: names, numbers, versions, limits, how things work."),
    (
        "the web: what says otherwise",
        "find what a first answer would miss: alternatives, known problems, later changes, sources that disagree.",
    ),
    ("the web: real cases", "find who has done it: how, with which results, with which mistakes."),
];

/// For whoever goes on the web later, for one thing that turned out to be missing.
pub const MISSING: (&str, &str) =
    ("the web: what was missing", "find what the message says to look up, and nothing else.");

#[derive(Debug, Clone, PartialEq)]
pub struct Finding {
    pub by: NodeId,
    /// What it was looking at.
    pub focus: String,
    /// It comes from the web, not from the project.
    pub abroad: bool,
    /// `src/auth.rs:12-40 login(): checks the password`, or `https://… (v2.1) what it says
    /// there`, most important first.
    pub facts: Vec<String>,
    /// What it could not settle in the project.
    pub lacks: Vec<Lack>,
}

fn told(findings: &[Finding], abroad: bool) -> String {
    let some = findings.iter().filter(|f| f.abroad == abroad);
    some.map(|f| format!("{}:\n{}", f.focus, f.facts.join("\n"))).collect::<Vec<_>>().join("\n")
}

/// What was found in the project, as it is passed on.
pub fn as_text(findings: &[Finding]) -> String {
    told(findings, false)
}

/// What was looked up on the web, as it is passed on.
pub fn sources(findings: &[Finding]) -> String {
    told(findings, true)
}

/// Whoever goes on the web lacks nothing: what it does not find is a fact.
pub fn schema(abroad: bool) -> Value {
    let list = json!({"type": "array", "items": {"type": "string"}});
    let (fields, required) = if abroad {
        (json!({"facts": list}), json!(["facts"]))
    } else {
        (json!({"facts": list, "lacks": list}), json!(["facts", "lacks"]))
    };
    json!({"type": "object", "properties": fields, "required": required, "additionalProperties": false})
}

pub(crate) fn parse(raw: &str, by: &Agent, focus: &str) -> Result<Finding, String> {
    let json = text::json_object(raw).ok_or("the scout did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid scout JSON: {e}"))?;
    let (most, each) = if by.abroad { (MAX_SOURCED, 500) } else { (MAX_FACTS, 400) };
    let mut facts = wire::records(&v["facts"], most, each);
    if by.abroad {
        // Whoever uses them cannot look: what has no address must not pass for checked.
        let bare = |f: &&mut String| !f.contains("https://") && !f.contains("http://") && !f.starts_with(NOT_FOUND);
        facts.iter_mut().filter(bare).for_each(|f| f.push_str(" [no source]"));
    }
    let lacks = if by.abroad { Vec::new() } else { needs::list(&v["lacks"]) };
    if facts.is_empty() && lacks.is_empty() {
        Err("the scout found nothing".into())
    } else {
        Ok(Finding { by: by.id(), focus: focus.into(), abroad: by.abroad, facts, lacks })
    }
}

/// How a scout on the web tells what it looked for in vain.
pub(crate) const NOT_FOUND: &str = "not found:";

#[cfg(test)]
mod tests {
    use super::*;
    use magi_angels::Angel;
    use magi_backends::Backend;
    use magi_council::Node;
    use std::time::Duration;

    fn uriel(abroad: bool) -> Agent {
        let (backend, timeout) = (Backend::Agy { model: None, caged: true }, Duration::from_secs(1));
        let node = Node { id: NodeId::Casper, backend, effort: "low".into(), timeout, isolate: true };
        Agent { angel: Angel::Uriel, node, abroad }
    }

    #[test]
    fn findings_parse_clean_and_read_well() {
        let raw = "{\"facts\":[\"a.py:3 f(): one\\u001b[2J file\",\"\",\"tests: pytest\"]}";
        let f = parse(raw, &uriel(false), "the code").unwrap();
        assert_eq!(as_text(&[f.clone(), f]), "the code:\na.py:3 f(): one file\ntests: pytest\n".repeat(2).trim_end());
        assert!(parse("{\"facts\":[]}", &uriel(false), "x").is_err());
        let asks = r#"{"facts":[],"lacks":["decision: which list? | a.txt | b.txt","none"]}"#;
        assert_eq!(parse(asks, &uriel(false), "x").unwrap().lacks.len(), 1, "a question is news too");
        assert!(parse(asks, &uriel(true), "x").is_err(), "on the web there is nobody to ask");
    }

    #[test]
    fn what_comes_from_the_web_has_an_address_or_says_so() {
        let raw = r#"{"facts":["https://a.org/x (v2) limit 5","the limit is 9","not found: the price"]}"#;
        let web = parse(raw, &uriel(true), "the web: the answer").unwrap();
        assert_eq!(web.facts, ["https://a.org/x (v2) limit 5", "the limit is 9 [no source]", "not found: the price"]);
        let code = parse(r#"{"facts":["a.py:3 f()"]}"#, &uriel(false), "the code").unwrap();
        let both = [code, web];
        assert_eq!(as_text(&both), "the code:\na.py:3 f()", "the two are never mixed");
        assert!(sources(&both).starts_with("the web: the answer:\nhttps://a.org/x"), "{}", sources(&both));
    }
}
