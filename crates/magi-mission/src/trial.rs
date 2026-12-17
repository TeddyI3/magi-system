//! What Remiel says about the tests: JSON bound by a schema, cleaned and bounded.

use magi_text as text;
use serde_json::{Value, json};

const MAX_FAILURES: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct Trial {
    /// The tests were really run (not every CLI can).
    pub ran: bool,
    pub passed: bool,
    pub summary: String,
    pub failures: Vec<String>,
}

impl Trial {
    /// The tests ran and the code did not pass them.
    pub fn failed(&self) -> bool {
        self.ran && !self.passed
    }

    pub fn label(&self) -> &'static str {
        match (self.ran, self.passed) {
            (false, _) => "tests not run",
            (true, true) => "tests pass",
            (true, false) => "tests fail",
        }
    }

    pub fn as_text(&self) -> String {
        let mut s = format!("{}: {}", self.label(), self.summary);
        for f in &self.failures {
            s.push_str(&format!("\n- {f}"));
        }
        s
    }
}

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "ran": {"type": "boolean"},
            "passed": {"type": "boolean"},
            "summary": {"type": "string"},
            "failures": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["ran", "passed", "summary", "failures"],
        "additionalProperties": false
    })
}

/// `can_run`: whether the CLI is able to run commands. If it is not, a claim that the
/// tests ran is not believed.
pub fn parse(raw: &str, can_run: bool) -> Result<Trial, String> {
    let json = text::json_object(raw).ok_or("the tester did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid tester JSON: {e}"))?;
    let (Some(ran), Some(passed)) = (v["ran"].as_bool(), v["passed"].as_bool()) else {
        return Err("the tester did not say whether the tests ran and passed".into());
    };
    let ran = ran && can_run;
    let failures = v["failures"]
        .as_array()
        .map(|a| {
            let lines = a.iter().filter_map(|f| f.as_str()).map(|f| text::one_line(f, 500));
            lines.filter(|f| !f.is_empty()).take(MAX_FAILURES).collect()
        })
        .unwrap_or_default();
    Ok(Trial {
        ran,
        passed: ran && passed,
        summary: text::one_line(v["summary"].as_str().unwrap_or(""), 800),
        failures,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_tests_that_ran_count() {
        let raw = r#"{"ran":true,"passed":true,"summary":"9 tests","failures":[]}"#;
        assert_eq!(parse(raw, true).unwrap().label(), "tests pass");
        let claimed = parse(raw, false).unwrap();
        assert!(!claimed.ran && !claimed.passed && !claimed.failed(), "a CLI without a shell ran nothing");
        let bad =
            parse(r#"{"ran":true,"passed":false,"summary":"1 of 9","failures":["test_x: 1 != 2"]}"#, true).unwrap();
        assert!(bad.failed() && bad.as_text().ends_with("- test_x: 1 != 2"));
        assert!(parse(r#"{"summary":"all good"}"#, true).is_err(), "better nothing than an invented result");
    }
}
