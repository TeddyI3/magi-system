//! Google Antigravity: `agy -p`, con l'account Google. Modalità plan (niente
//! modifiche), comandi slash disattivati. agy non ha un prompt di sistema
//! separato né la lettura da stdin: il prompt è il valore di `-p`, in fondo.
//! Non scrive mai per una missione: in modalità accept-edits crea file anche
//! fuori dalla cartella di lavoro (verificato), quindi può solo rivedere.

use super::process::{Job, run};
use super::{Call, Reply, fail, strings, structured_or};
use anyhow::{Result, bail};
use serde_json::Value;
use std::path::Path;
use std::time::Duration;

pub(super) fn argv(model: Option<&str>, call: &Call) -> Vec<String> {
    let effort = if call.effort == "minimal" { "low" } else { call.effort };
    let mut a = strings(["agy", "--output-format", "json", "--mode", "plan", "--disable-slash-commands"]);
    a.extend(["--effort".into(), effort.into(), "--print-timeout".into(), format!("{}s", call.timeout.as_secs())]);
    if let Some(m) = model {
        a.extend(["--model".into(), m.into()]);
    }
    if let Some(schema) = call.schema {
        a.extend(["--json-schema".into(), schema.to_string()]);
    }
    a.extend(["-p".into(), format!("{}\n\n{}", call.system, call.user)]);
    a
}

pub(super) fn parse(stdout: &str) -> Result<Reply, String> {
    let v: Value = serde_json::from_str(stdout.trim()).map_err(|_| "risposta non JSON".to_string())?;
    if let Some(status) = v["status"].as_str().filter(|s| *s != "SUCCESS") {
        return Err(format!("stato {status}"));
    }
    Ok(Reply {
        text: structured_or(&v, "response"),
        input_tokens: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
        output_tokens: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
        ..Default::default()
    })
}

pub(super) fn complete(model: Option<&str>, call: &Call, cwd: &Path) -> Result<Reply> {
    // Un po' di margine oltre il --print-timeout che agy applica da sé.
    let argv = argv(model, call);
    let o = run(&Job::new(&argv, cwd, call.timeout + Duration::from_secs(10)).cancel(call.cancel))?;
    match parse(&o.stdout) {
        Ok(reply) => Ok(reply),
        Err(e) if e == "risposta non JSON" => Err(fail("agy", &o)),
        Err(e) => bail!("agy: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Workdir;

    #[test]
    fn prompt_is_the_last_value_of_p() {
        let call = Call {
            system: "S",
            user: "U",
            effort: "low",
            schema: None,
            workdir: Workdir::Isolated,
            timeout: Duration::from_secs(60),
            tools: crate::Tools::Read,
            cancel: None,
        };
        let a = argv(None, &call);
        assert_eq!(&a[a.len() - 2..], ["-p", "S\n\nU"]);
        assert!(a.windows(2).any(|w| w[0] == "--mode" && w[1] == "plan"));
    }

    #[test]
    fn parses_status() {
        assert_eq!(parse(r#"{"status":"SUCCESS","response":"ok"}"#).unwrap().text, "ok");
        assert!(parse(r#"{"status":"QUOTA_EXCEEDED"}"#).is_err());
    }
}
