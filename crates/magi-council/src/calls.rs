//! Le richieste ai modelli del consiglio. Tutto ciò che non scrive l'utente
//! (output del terminale, stato git, il comando stesso, che può arrivare da un
//! suggerimento) viene recintato; verso il cloud i segreti vengono oscurati.

use super::{Case, Node, Verdict, Vote, mock};
use anyhow::{Result, anyhow};
use magi_backends::{Call, Place, Reply, Tools};
use magi_router as router;
use magi_text as text;
use magi_text::fence::{self as prompt, Fence};
use serde_json::{Value, json};
use std::path::Path;

/// La motivazione di un voto non supera questa lunghezza.
const MAX_REASON: usize = 400;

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

/// Un nodo vota su un comando rischioso.
pub fn deliberate(node: &Node, case: &Case) -> Result<(Vote, Reply)> {
    if node.backend.is_mock() {
        return Ok((mock::vote(node.id, case), Reply::default()));
    }
    let cloud = node.backend.place() == Place::Cloud;
    let hide = |s: &str| if cloud { router::redact(s).0 } else { s.to_string() };
    let system = format!(
        "{}\nYou are part of a shell. The user typed a command that the router judged risky; you and the \
         other two nodes vote independently. {}\nReply only with JSON: verdict (approve | deny | \
         conditional), reason (one or two concrete sentences in English), safer_command (a safer alternative \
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
    let start = text.find('{').ok_or_else(|| anyhow!("vote without JSON"))?;
    let end = text.rfind('}').filter(|e| *e > start).ok_or_else(|| anyhow!("vote without JSON"))?;
    let v: Value = serde_json::from_str(&text[start..=end])?;
    let verdict = match v["verdict"].as_str().unwrap_or("") {
        "approve" => Verdict::Approve,
        "deny" => Verdict::Deny,
        _ => Verdict::Conditional,
    };
    let safer = v["safer_command"].as_str().map(|s| text::clean(s).trim().to_string()).filter(|s| !s.is_empty());
    Ok(Vote {
        verdict,
        reason: text::one_line(v["reason"].as_str().unwrap_or(""), MAX_REASON),
        safer,
        confidence: (v["confidence"].as_f64().unwrap_or(0.5) as f32).clamp(0.0, 1.0),
    })
}

/// Una domanda in linguaggio naturale. `context` (il terminale) è dato non fidato.
pub fn ask(node: &Node, question: &str, context: &str, cwd: &Path) -> Result<Reply> {
    if node.backend.is_mock() {
        return Ok(Reply { text: mock::answer(node.id, question), ..Default::default() });
    }
    let system = format!(
        "{}\nYou live inside a Linux shell called MAGI. Answer in the language of the question, concisely \
         and practically, fit for a terminal (no wide tables). If you propose a command to run, put a single \
         one in a ```sh block: the user can insert it with Tab. {}",
        node.id.persona(),
        prompt::RULE
    );
    let user = format!("Shell context:\n{}\n\nQuestion: {question}", Fence::new().wrap("terminal", context));
    node.backend.complete(&Call {
        system: &system,
        user: &user,
        effort: &node.effort,
        schema: None,
        workdir: node.workdir(cwd),
        timeout: node.timeout,
        tools: Tools::None,
        cancel: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn votes_parse_from_noisy_json() {
        let vote =
            parse_vote("ecco: {\"verdict\":\"deny\",\"reason\":\"no\",\"safer_command\":\"\",\"confidence\":0.9}")
                .unwrap();
        assert_eq!(vote.verdict, Verdict::Deny);
        assert!(vote.safer.is_none());
    }

    #[test]
    fn votes_are_sanitized() {
        let raw = "{\"verdict\":\"approve\",\"reason\":\"ok\\u001b]52;c;eA==\\u0007 davvero\",\
                   \"safer_command\":\"ls\\u001b[2J\",\"confidence\":7}";
        let vote = parse_vote(raw).unwrap();
        assert_eq!(vote.reason, "ok davvero");
        assert_eq!(vote.safer.as_deref(), Some("ls"));
        assert_eq!(vote.confidence, 1.0);
        assert!(parse_vote("} prima {").is_err());
    }
}
