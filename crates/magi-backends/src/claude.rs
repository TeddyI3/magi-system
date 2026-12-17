//! Claude Code: `claude -p`, con l'account claude.ai. Il prompt dell'utente
//! arriva su stdin; la risposta è JSON. Nessun server MCP, nessun comando
//! slash, nessuna sessione salvata.
//!
//! - Senza strumenti (consiglio, SEELE, domande): `--tools ""`, solo le
//!   impostazioni dell'utente (gli hook di un progetto non partono) e il nostro
//!   prompt di sistema al posto di quello di Claude Code.
//! - Con i file (missioni): modalità ristretta. Niente Bash né rete, strumenti
//!   sui file confinati alla cartella di lavoro, file di git e di configurazione
//!   protetti, nessun file di impostazioni letto; ciò che chiederebbe un
//!   permesso viene negato. Il nostro prompt si aggiunge a quello di Claude
//!   Code, che sa usare gli strumenti. Verificato con l'abbonamento: lettura e
//!   scrittura fuori dalla cartella e modifica del file `.git` vengono negate.

use super::process::{Job, run};
use super::{Call, Reply, Tools, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::Path;

pub(super) fn argv(model: Option<&str>, call: &Call) -> Vec<String> {
    let mut a = strings([
        "claude",
        "-p",
        "--output-format",
        "json",
        "--strict-mcp-config",
        "--disable-slash-commands",
        "--no-session-persistence",
    ]);
    match call.tools {
        // Solo le impostazioni dell'utente: gli hook di un progetto non partono.
        Tools::None => a.extend(strings(["--tools", "", "--setting-sources", "user", "--system-prompt", call.system])),
        Tools::Read | Tools::Edit => {
            let tools = if call.tools == Tools::Edit { "Read,Glob,Grep,Edit,Write" } else { "Read,Glob,Grep" };
            a.extend(strings(["--restricted", "--permission-prompts", "none", "--tools", tools]));
            if call.tools == Tools::Edit {
                a.extend(strings(["--permission-mode", "acceptEdits"]));
            }
            a.extend(strings(["--append-system-prompt", call.system]));
        }
    }
    a.extend(["--effort".into(), call.effort.into()]);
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
        denied: v["permission_denials"].as_array().map_or(0, |d| d.len() as u32),
    })
}

pub(super) fn complete(model: Option<&str>, call: &Call, cwd: &Path) -> Result<Reply> {
    let argv = argv(model, call);
    let o = run(&Job::new(&argv, cwd, call.timeout).stdin(call.user).cancel(call.cancel))?;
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
            tools: Tools::None,
            cancel: None,
        };
        let a = argv(Some("haiku"), &call);
        let pair = |k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(pair("--tools", ""));
        assert!(pair("--setting-sources", "user"));
        assert!(pair("--model", "haiku"));
        assert!(a.contains(&"--strict-mcp-config".to_string()));
        assert!(!a.iter().any(|x| x == "U"), "il prompt va su stdin, non negli argomenti");
        assert!(!a.iter().any(|x| x == "--bare"), "--bare richiederebbe una chiave API");
        assert!(!a.iter().any(|x| x == "--restricted"));
    }

    #[test]
    fn missions_run_in_restricted_mode() {
        let dir = Path::new("/copia");
        let call = |tools| Call {
            system: "S",
            user: "U",
            effort: "medium",
            schema: None,
            workdir: Workdir::Project(dir),
            timeout: Duration::from_secs(1),
            tools,
            cancel: None,
        };
        let writer = argv(None, &call(Tools::Edit));
        let pair = |a: &[String], k: &str, v: &str| a.windows(2).any(|w| w[0] == k && w[1] == v);
        assert!(writer.contains(&"--restricted".to_string()));
        assert!(pair(&writer, "--permission-prompts", "none"), "nessuno può concedere permessi in più");
        assert!(pair(&writer, "--tools", "Read,Glob,Grep,Edit,Write"), "niente Bash, niente rete");
        assert!(pair(&writer, "--permission-mode", "acceptEdits"));
        assert!(pair(&writer, "--append-system-prompt", "S"), "il prompt di Claude Code resta");
        assert!(!writer.iter().any(|x| x == "--setting-sources" || x == "--system-prompt"));
        let reviewer = argv(None, &call(Tools::Read));
        assert!(pair(&reviewer, "--tools", "Read,Glob,Grep") && reviewer.contains(&"--restricted".to_string()));
        assert!(!reviewer.iter().any(|x| x == "acceptEdits"), "il revisore non scrive");
        assert!(!writer.iter().chain(&reviewer).any(|x| x == "--bare" || x == "--dangerously-skip-permissions"));
    }

    #[test]
    fn parses_reply_and_usage() {
        let out = r#"{"result":"ciao","is_error":false,"total_cost_usd":0.01,
                      "usage":{"input_tokens":3,"cache_read_input_tokens":10,"output_tokens":5}}"#;
        let r = parse(out, true).unwrap();
        assert_eq!((r.text.as_str(), r.input_tokens, r.output_tokens), ("ciao", 13, 5));
        assert_eq!(parse(r#"{"result":"quota","is_error":true}"#, true).unwrap_err(), "quota");
        let denied = r#"{"result":"ok","permission_denials":[{"tool_name":"Read"},{"tool_name":"Write"}]}"#;
        assert_eq!(parse(denied, true).unwrap().denied, 2);
    }
}
