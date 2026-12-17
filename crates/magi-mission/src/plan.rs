//! Gabriel's design: JSON bound by a schema, cleaned and bounded before it reaches the
//! terminal, Michael or the reviewers. A large request may be split into parts, each one
//! written by a Michael of its own, one after the other.

use magi_text as text;
use serde_json::{Value, json};

const MAX_ITEMS: usize = 12;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Part {
    pub title: String,
    pub steps: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The approach, in two or three sentences.
    pub approach: String,
    /// At least one, in the order in which they must be written.
    pub parts: Vec<Part>,
    /// Files to create or change.
    pub files: Vec<String>,
    /// What could go wrong, or what the user should decide.
    pub risks: Vec<String>,
}

impl Plan {
    pub fn steps(&self) -> usize {
        self.parts.iter().map(|p| p.steps.len()).sum()
    }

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
        if !self.files.is_empty() {
            s.push_str(&format!("\nFiles: {}", self.files.join(", ")));
        }
        for r in &self.risks {
            s.push_str(&format!("\nRisk: {r}"));
        }
        s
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
            "files": list,
            "risks": list
        },
        "required": ["approach", "parts", "files", "risks"],
        "additionalProperties": false
    })
}

/// Reads a plan with at most `max_parts` parts: the steps of the others join the last one.
pub fn parse(raw: &str, max_parts: u8) -> Result<Plan, String> {
    let json = text::json_object(raw).ok_or("the planner did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid planner JSON: {e}"))?;
    let list = |v: &Value, max: usize| -> Vec<String> {
        let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
        let lines = items.iter().filter_map(|x| x.as_str()).map(|x| text::one_line(x, max));
        lines.filter(|x| !x.is_empty()).take(MAX_ITEMS).collect()
    };
    let mut parts: Vec<Part> = Vec::new();
    for p in v["parts"].as_array().map(Vec::as_slice).unwrap_or_default() {
        let part =
            Part { title: text::one_line(p["title"].as_str().unwrap_or(""), 120), steps: list(&p["steps"], 400) };
        if part.steps.is_empty() {
            continue;
        }
        let full = parts.len() >= max_parts.max(1) as usize;
        match parts.last_mut().filter(|_| full) {
            Some(last) => last.steps.extend(part.steps),
            None => parts.push(part),
        }
    }
    let plan = Plan {
        approach: text::one_line(v["approach"].as_str().unwrap_or(""), 800),
        parts,
        files: list(&v["files"], 200),
        risks: list(&v["risks"], 300),
    };
    if plan.parts.is_empty() && plan.approach.is_empty() { Err("the plan is empty".into()) } else { Ok(plan) }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &str = "{\"approach\":\"small\\u001b[2J steps\",\"parts\":[{\"title\":\"core\",\"steps\":[\"add f\",\"\"]},\
        {\"title\":\"empty\",\"steps\":[]},{\"title\":\"page\",\"steps\":[\"show f\"]},{\"title\":\"docs\",\"steps\":[\"tell f\"]}],\
        \"files\":[\"a.py\"],\"risks\":[]}";

    #[test]
    fn plans_parse_clean_and_read_well() {
        let p = parse(RAW, 3).unwrap();
        assert_eq!((p.parts.len(), p.steps()), (3, 3), "a part without steps is not a part");
        assert_eq!(
            p.as_text(),
            "Approach: small steps\nPart 1: core\n1. add f\nPart 2: page\n2. show f\nPart 3: docs\n3. tell f\nFiles: a.py"
        );
        assert!(parse("{\"approach\":\"\",\"parts\":[],\"files\":[],\"risks\":[]}", 3).is_err());
    }

    #[test]
    fn too_many_parts_are_joined_without_losing_steps() {
        let p = parse(RAW, 1).unwrap();
        assert_eq!((p.parts.len(), p.steps()), (1, 3));
        assert!(!p.as_text().contains("Part 1"), "one part needs no title");
    }
}
