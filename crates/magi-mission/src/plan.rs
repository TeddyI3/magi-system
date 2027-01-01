//! Gabriel's design: JSON bound by a schema, cleaned and bounded before it reaches the
//! terminal, Michael or the reviewers. A large request may be split into parts, each one
//! written by a Michael of its own, one after the other.

use crate::needs::{self, Lack};
use crate::wire;
use magi_text as text;
use serde_json::{Value, json};

const MAX_ITEMS: usize = 16;

/// The longest step. A planner packs a lot into one: at 400 characters six out of ten reached
/// the writer cut short.
const MAX_STEP: usize = 1_600;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub title: String,
    /// `src/auth.rs login(): reject an empty password`
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The approach, in one or two sentences.
    pub approach: String,
    /// At least one, in the order in which they must be written.
    pub parts: Vec<Part>,
    /// What could go wrong, or what the user should know.
    pub risks: Vec<String>,
    /// What Gabriel could not settle by himself.
    pub lacks: Vec<Lack>,
}

impl Plan {
    /// Nothing to carry out: there was something to settle first.
    pub fn is_empty(&self) -> bool {
        self.parts.is_empty() && self.approach.is_empty()
    }

    pub fn steps(&self) -> usize {
        self.parts.iter().map(|p| p.steps.len()).sum()
    }

    /// The files the steps name, in order.
    pub fn files(&self) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        for path in self.parts.iter().flat_map(|p| &p.steps).map(|s| wire::place(s).0) {
            if !path.is_empty() && !out.contains(&path) {
                out.push(path);
            }
        }
        out
    }

    /// The whole plan.
    pub fn as_text(&self) -> String {
        let mut s = format!("Approach: {}", self.approach);
        let mut n = 0;
        for (i, part) in self.parts.iter().enumerate() {
            if self.parts.len() > 1 {
                s.push_str(&format!("\nPart {}: {}", i + 1, part.title));
            }
            for step in &part.steps {
                n += 1;
                s.push_str(&format!("\n{n}. {step}"));
            }
        }
        for r in &self.risks {
            s.push_str(&format!("\nRisk: {r}"));
        }
        s
    }

    /// What the writer of part `i` needs: the approach, its own steps, the risks.
    pub fn part_text(&self, i: usize) -> String {
        let own: Vec<Part> = self.parts.get(i).cloned().into_iter().collect();
        Plan { approach: self.approach.clone(), parts: own, risks: self.risks.clone(), ..Plan::default() }.as_text()
    }
}

pub fn schema() -> Value {
    let list = json!({"type": "array", "items": {"type": "string"}});
    json!({
        "type": "object",
        "properties": {
            "approach": {"type": "string"},
            "parts": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {"title": {"type": "string"}, "steps": list},
                    "required": ["title", "steps"],
                    "additionalProperties": false
                }
            },
            "risks": list,
            "lacks": list
        },
        "required": ["approach", "parts", "risks", "lacks"],
        "additionalProperties": false
    })
}

/// Reads a plan with at most `max_parts` parts: the steps of the others join the last one.
pub fn parse(raw: &str, max_parts: u8) -> Result<Plan, String> {
    let json = text::json_object(raw).ok_or("the planner did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid planner JSON: {e}"))?;
    let mut parts: Vec<Part> = Vec::new();
    for p in v["parts"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let title = text::one_line(p["title"].as_str().unwrap_or(""), 120);
        let part = Part { title, steps: wire::records(&p["steps"], MAX_ITEMS, MAX_STEP) };
        if part.steps.is_empty() {
            continue;
        }
        let full = parts.len() >= max_parts.max(1) as usize;
        match parts.last_mut().filter(|_| full) {
            Some(last) => last.steps.extend(part.steps),
            None => parts.push(part),
        }
    }
    let approach = text::one_line(v["approach"].as_str().unwrap_or(""), 800);
    let risks = wire::records(&v["risks"], MAX_ITEMS, 300);
    let plan = Plan { approach, parts, risks, lacks: needs::list(&v["lacks"]) };
    if plan.is_empty() && plan.lacks.is_empty() { Err("the plan is empty".into()) } else { Ok(plan) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "{\"approach\":\"small\\u001b[2J steps\",\"parts\":[{\"title\":\"core\",\"steps\":[\"a.py add f\",\"\"]},\
        {\"title\":\"empty\",\"steps\":[]},{\"title\":\"page\",\"steps\":[\"b.py:3 show f\"]},{\"title\":\"docs\",\"steps\":[\"tell f\"]}],\
        \"risks\":[\"f may be slow\"]}";

    #[test]
    fn plans_parse_clean_and_read_well() {
        let p = parse(RAW, 3).unwrap();
        assert_eq!((p.parts.len(), p.steps()), (3, 3), "a part without steps is not a part");
        assert_eq!(
            p.as_text(),
            "Approach: small steps\nPart 1: core\n1. a.py add f\nPart 2: page\n2. b.py:3 show f\nPart 3: docs\n\
             3. tell f\nRisk: f may be slow"
        );
        assert_eq!(p.files(), ["a.py", "b.py"]);
        assert_eq!(p.part_text(1), "Approach: small steps\n1. b.py:3 show f\nRisk: f may be slow", "its own part only");
        assert!(parse("{\"approach\":\"\",\"parts\":[],\"risks\":[]}", 3).is_err());
        let asks = parse(r#"{"approach":"","parts":[],"risks":[],"lacks":["web: the limits"]}"#, 3).unwrap();
        assert!(asks.is_empty() && asks.lacks == [Lack::Web("the limits".into())], "nothing to plan before that");
    }

    #[test]
    fn a_long_step_reaches_the_writer_whole() {
        let step = format!("a.py {} and last of all unlink the lock", "check this, then that, ".repeat(50));
        let raw = json!({"approach": "one", "parts": [{"title": "core", "steps": [step]}], "risks": []}).to_string();
        assert!(parse(&raw, 1).unwrap().part_text(0).ends_with("last of all unlink the lock"));
    }

    #[test]
    fn too_many_parts_are_joined_without_losing_steps() {
        let p = parse(RAW, 1).unwrap();
        assert_eq!((p.parts.len(), p.steps()), (1, 3));
        assert!(!p.as_text().contains("Part 1"), "one part needs no title");
    }
}
