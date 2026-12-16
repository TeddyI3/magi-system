//! Claude Code: `claude -p`, con l'account claude.ai. Nessuno strumento, nessun
//! server MCP, nessuna impostazione o hook di progetto, nessuna sessione salvata.
//! Il prompt dell'utente arriva su stdin; la risposta è JSON.

use super::process::run;
use super::{Call, Reply, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::Path;

pub(super) fn argv(model: Option<&str>, call: &Call) -> Vec<String> {
    let mut a = strings([
        "claude",
        "-p",
        "--output-format",
        "json",
        "--tools",
        "",
        "--strict-mcp-config",
        // Solo le impostazioni dell'utente: gli hook di un progetto non partono.
        "--setting-sources",
        "user",
        "--disable-slash-commands",
        "--no-session-persistence",
    ]);
    a.extend(["--system-prompt".into(), call.system.into(), "--effort".into(), call.effort.into()]);
    if let Some(m) = model {
        a.extend(["--model".into(), m.into()]);
    }
    if let Some(schema) = call.schema {
        a.extend(["--json-schema".into(), schema.to_string()]);
    }
    a
}

pub(super) fn parse(stdout: &str, ok: bool) -> Result<Reply, String> {
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| "risposta non JSON".to_string())?;
    if v["is_error"].as_bool().unwrap_or(false) || !ok {
        return Err(v["result"].as_str().unwrap_or("errore").to_string());
    }
    let usage = &v["usage"];
    let n = |k: &str| usage[k].as_u64().unwrap_or(0);
    Ok(Reply {
        text: structured_or(&v, "result"),
        input_tokens: n("input_tokens") + n("cache_read_input_tokens") + n("cache_creation_input_tokens"),
        output_tokens: n("output_tokens"),
        cost_usd: v["total_cost_usd"].as_f64().unwrap_or(0.0),
    })
}

pub(super) fn complete(model: Option<&str>, call: &Call, cwd: &Path) -> Result<Reply> {
    let o = run(&argv(model, call), Some(call.user), cwd, call.timeout)?;
    match parse(&o.stdout, o.ok) {
        Ok(reply) => Ok(reply),
        Err(e) if e == "risposta non JSON" => Err(fail("claude", &o)),
        Err(e) => bail!("claude: {}", magi_text::one_line(&e, 300)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;
    use std::time::Duration;

    #[test]
    fn no_tools_no_project_settings() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(1),
        };
        let a = argv(Some("haiku"), &call);
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--tools", ""));
        assert!(pair("--setting-sources", "user"));
        assert!(pair("--model", "haiku"));
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert!(!a.iter().any(|x| x == "U"), "il prompt va su stdin, non negli argomenti");
        assert!(!a.iter().any(|x| x == "--bare"), "--bare richiederebbe una chiave API");
    }

    #[test]
    fn parses_reply_and_usage() {
        let out = r#"{"result":"ciao","is_error":false,"total_cost_usd":0.01,
                      "usage":{"input_tokens":3,"cache_read_input_tokens":10,"output_tokens":5}}"#;
        let r = parse(out, true).unwrap();
        assert_eq!((r.text.as_str(), r.input_tokens, r.output_tokens), ("ciao", 13, 5));
        assert_eq!(parse(r#"{"result":"quota","is_error":true}"#, true).unwrap_err(), "quota");
    }
}
