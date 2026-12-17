//! The planner's design: JSON bound by a schema, cleaned and bounded before it
//! reaches the terminal, the writer or the reviewer.

use magi_text as text;
use serde_json::{Value, json};

const MAX_ITEMS: usize = 12;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plan {
    /// The approach, in two or three sentences.
    pub approach: String,
    pub steps: Vec<String>,
    /// Files to create or change.
    pub files: Vec<String>,
    /// What could go wrong, or what the user should decide.
    pub risks: Vec<String>,
}

impl Plan {
    pub fn as_text(&self) -> String {
        let mut s = format!("Approach: {}", self.approach);
        for (i, step) in self.steps.iter().enumerate() {
            s.push_str(&format!("\n{}. {step}", i + 1));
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
        "properties": {"approach": {"type": "string"}, "steps": list, "files": list, "risks": list},
        "required": ["approach", "steps", "files", "risks"],
        "additionalProperties": false
    })
}

pub fn parse(raw: &str) -> Result<Plan, String> {
    let json = text::json_object(raw).ok_or("the planner did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid planner JSON: {e}"))?;
    let list = |key: &str, max: usize| -> Vec<String> {
        v[key]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str())
                    .map(|x| text::one_line(x, max))
                    .filter(|x| !x.is_empty())
                    .take(MAX_ITEMS)
                    .collect()
            })
            .unwrap_or_default()
    };
    let plan = Plan {
        approach: text::one_line(v["approach"].as_str().unwrap_or(""), 800),
        steps: list("steps", 400),
        files: list("files", 200),
        risks: list("risks", 300),
    };
    if plan.steps.is_empty() && plan.approach.is_empty() { Err("the plan is empty".into()) } else { Ok(plan) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plans_parse_clean_and_read_well() {
        let raw = "{\"approach\":\"small\\u001b[2J steps\",\"steps\":[\"add f\",\"\",\"test f\"],\"files\":[\"a.py\"],\"risks\":[]}";
        let p = parse(raw).unwrap();
        assert_eq!(p.steps, ["add f", "test f"]);
        assert_eq!(p.as_text(), "Approach: small steps\n1. add f\n2. test f\nFiles: a.py");
        assert!(parse("{\"approach\":\"\",\"steps\":[],\"files\":[],\"risks\":[]}").is_err());
    }
}
