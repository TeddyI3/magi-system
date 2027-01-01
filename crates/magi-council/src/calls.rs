//! The requests to the council's models. Everything the user did not write (terminal
//! output, git status, the command itself, which may come from a suggestion) is
//! fenced; on its way to the cloud, secrets are redacted.

use super::{Case, Node, Verdict, Vote, mock};
use anyhow::{Result, anyhow, bail, ensure};
use magi_backends::{Call, Place, Reply, Tools};
use magi_router as router;
use magi_text as text;
use magi_text::fence::{self as prompt, Fence};
use serde_json::{Value, json};
use std::path::Path;

/// Some CLIs surround the JSON with prose or code fences. Decode the object
/// directly into a struct so a second verdict or a missing field is an error.
pub(crate) fn decision<T: serde::de::DeserializeOwned>(text: &str) -> Result<T> {
    let start = text.find('{').ok_or_else(|| anyhow!("decision without JSON"))?;
    let end = text.rfind('}').filter(|e| *e > start).ok_or_else(|| anyhow!("decision without JSON"))?;
    ensure!(!text.trim_start().starts_with('['), "expected a single decision object");
    Ok(serde_json::from_str(&text[start..=end])?)
}

/// Check the model's reply even when the CLI does not enforce a JSON schema.
pub(crate) fn checked_reason(reason: &str, confidence: f64) -> Result<String> {
    let reason = text::one_line(reason, 400);
    ensure!(!reason.is_empty(), "decision without a reason");
    ensure!((0.0..=1.0).contains(&confidence), "confidence outside 0–1");
    Ok(reason)
}

fn vote_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "verdict": {"type": "string", "enum": ["approve", "deny", "conditional"]},
            "reason": {"type": "string"},
            "safer_command": {"type": "string"},
            "confidence": {"type": "number"}
        },
        "required": ["verdict", "reason", "safer_command", "confidence"],
        "additionalProperties": false
    })
}

/// A node votes on a risky command.
pub fn deliberate(node: &Node, case: &Case) -> Result<(Vote, Reply)> {
    if node.backend.is_mock() {
        return Ok((mock::vote(node.id, case), Reply::default()));
    }
    let cloud = node.backend.place() == Place::Cloud;
    let hide = |s: &str| if cloud { router::redact(s).0 } else { s.to_string() };
    let system = format!(
        "{}\nYou are part of a shell. The user typed a command that the router judged risky; you and the \
         other two nodes vote independently. {}\nReply only with JSON: verdict (approve | deny | \
         conditional), reason (one or two short, concrete sentences in English, 30 words at most), safer_command (a safer alternative \
         command that achieves the goal, or an empty string), confidence (0–1).",
        node.id.persona(),
        prompt::RULE
    );
    let fence = Fence::new();
    let git = if case.git_status.is_empty() { "(not a git repository)".to_string() } else { hide(case.git_status) };
    let user = format!(
        "Command:\n{}\nRisk class: {} ({})\nRouter's reasons: {}\nDirectory: {}\nGit status:\n{}",
        fence.wrap("command", &hide(case.cmd)),
        case.risk.class.label(),
        case.risk.class.quorum(),
        case.risk.reasons.join("; "),
        hide(case.cwd),
        fence.wrap("git-status", &git),
    );
    let schema = vote_schema();
    let reply = node.backend.complete(&Call {
        system: &system,
        user: &user,
        effort: &node.effort,
        schema: Some(&schema),
        workdir: node.workdir(Path::new(case.cwd)),
        timeout: node.timeout,
        tools: Tools::None,
        cancel: None,
    })?;
    let vote = parse_vote(&reply.text)?;
    Ok((vote, reply))
}

pub(super) fn parse_vote(text: &str) -> Result<Vote> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Ballot {
        verdict: String,
        reason: String,
        safer_command: String,
        confidence: f64,
    }
    let v: Ballot = decision(text)?;
    let verdict = match v.verdict.as_str() {
        "approve" => Verdict::Approve,
        "deny" => Verdict::Deny,
        "conditional" => Verdict::Conditional,
        _ => bail!("invalid vote verdict"),
    };
    let safer = text::clean(&v.safer_command).trim().to_owned();
    Ok(Vote {
        verdict,
        reason: checked_reason(&v.reason, v.confidence)?,
        safer: (!safer.is_empty()).then_some(safer),
        confidence: v.confidence as f32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn votes_parse_from_noisy_json() {
        let vote =
            parse_vote("here: {\"verdict\":\"deny\",\"reason\":\"no\",\"safer_command\":\"\",\"confidence\":0.9}")
                .unwrap();
        assert_eq!(vote.verdict, Verdict::Deny);
        assert!(vote.safer.is_none());
    }

    #[test]
    fn votes_are_sanitized() {
        let raw = "{\"verdict\":\"approve\",\"reason\":\"ok\\u001b]52;c;eA==\\u0007 really\",\
                   \"safer_command\":\"ls\\u001b[2J\",\"confidence\":1}";
        let vote = parse_vote(raw).unwrap();
        assert_eq!(vote.reason, "ok really");
        assert_eq!(vote.safer.as_deref(), Some("ls"));
        assert_eq!(vote.confidence, 1.0);
        assert!(parse_vote("} first {").is_err());
    }

    #[test]
    fn incomplete_or_ambiguous_votes_do_not_count() {
        let valid = r#"{"verdict":"approve","reason":"ok","safer_command":"","confidence":0.8}"#;
        for invalid in [
            valid.replace("approve", "pass"),
            valid.replace("ok", "   "),
            valid.replace("0.8", "1.01"),
            valid.replace("0.8", "null"),
            valid.replace(r#""safer_command":"","#, ""),
            valid.replace(r#""safer_command":"""#, r#""safer_command":null"#),
            valid.replace('{', r#"{"extra":true,"#),
            valid.replace('{', r#"{"verdict":"deny","#),
            format!("[{valid}]"),
        ] {
            assert!(parse_vote(&invalid).is_err(), "{invalid}");
        }
    }
}
