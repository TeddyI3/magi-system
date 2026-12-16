//! Le stringhe di configurazione dei backend (`claude:opus`, `cmd:llama`, …):
//! lettura, controllo e scelta del primo disponibile.

use super::Backend;
use super::probe::Probe;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::str::FromStr;

/// Una CLI arbitraria. Segnaposto in `argv`: `{prompt}`, `{system}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub argv: Vec<String>,
    /// Se vero, il prompt (sistema + utente) va su stdin invece che in `{prompt}`.
    #[serde(default)]
    pub stdin: bool,
    /// Se vero, il modello gira su questa macchina (nessun oscuramento necessario).
    #[serde(default)]
    pub local: bool,
}

const SHELLS: [&str; 9] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "mksh", "ash", "busybox"];

impl CommandSpec {
    /// Perché questa CLI non va usata, se c'è un motivo.
    pub fn problem(&self) -> Option<String> {
        let Some(prog) = self.argv.first() else {
            return Some("argv è vuoto".into());
        };
        if prog.contains('/') && !prog.starts_with('/') {
            return Some(format!("«{prog}»: usa un percorso assoluto o un nome nel PATH"));
        }
        let name = prog.rsplit('/').next().unwrap_or(prog);
        let placeholder = self.argv.iter().any(|a| a.contains("{prompt}") || a.contains("{system}"));
        if SHELLS.contains(&name) && placeholder {
            return Some(format!(
                "«{name}» con {{prompt}}/{{system}}: il testo dei modelli finirebbe interpretato da una shell; \
                 passa il prompt su stdin (stdin = true) o chiama il programma direttamente"
            ));
        }
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Spec {
    Claude(Option<String>),
    Codex(Option<String>),
    Agy(Option<String>),
    Ollama(String),
    Cmd(String),
    Mock,
}

impl FromStr for Spec {
    type Err = String;

    fn from_str(s: &str) -> Result<Spec, String> {
        let (kind, model) = match s.split_once(':') {
            Some((k, m)) => (k, Some(m.to_string()).filter(|m| !m.is_empty())),
            None => (s, None),
        };
        match (kind, model) {
            ("claude", m) => Ok(Spec::Claude(m)),
            ("codex", m) => Ok(Spec::Codex(m)),
            ("agy", m) => Ok(Spec::Agy(m)),
            ("ollama", Some(m)) => Ok(Spec::Ollama(m)),
            ("ollama", None) => Err("«ollama» vuole il modello: ollama:<nome>".into()),
            ("cmd", Some(n)) => Ok(Spec::Cmd(n)),
            ("cmd", None) => Err("«cmd» vuole un nome: cmd:<nome> con [commands.<nome>]".into()),
            ("mock", None) => Ok(Spec::Mock),
            _ => Err(format!("backend sconosciuto: «{s}»")),
        }
    }
}

/// Sceglie il primo backend disponibile fra quelli elencati; `mock` se nessuno lo è.
pub fn resolve(specs: &[String], commands: &BTreeMap<String, CommandSpec>, probe: &Probe) -> Backend {
    specs
        .iter()
        .filter_map(|s| s.parse::<Spec>().ok())
        .find_map(|spec| available(spec, commands, probe))
        .unwrap_or(Backend::Mock)
}

fn available(spec: Spec, commands: &BTreeMap<String, CommandSpec>, probe: &Probe) -> Option<Backend> {
    match spec {
        Spec::Claude(model) => probe.has("claude").then_some(Backend::Claude { model }),
        Spec::Codex(model) => probe.has("codex").then_some(Backend::Codex { model }),
        Spec::Agy(model) => probe.has("agy").then_some(Backend::Agy { model }),
        Spec::Ollama(model) => probe.has_ollama_model(&model).then_some(Backend::Ollama { model }),
        Spec::Cmd(name) => {
            let cmd = commands.get(&name)?;
            (cmd.problem().is_none() && probe.has(&cmd.argv[0])).then(|| Backend::Cmd { name, spec: cmd.clone() })
        }
        Spec::Mock => Some(Backend::Mock),
    }
}

/// Problemi di configurazione da mostrare all'utente (invece di ignorarli in silenzio).
pub fn problems(owner: &str, specs: &[String], commands: &BTreeMap<String, CommandSpec>) -> Vec<String> {
    let mut out = Vec::new();
    for s in specs {
        match s.parse::<Spec>() {
            Err(e) => out.push(format!("{owner}: {e}")),
            Ok(Spec::Cmd(name)) if !commands.contains_key(&name) => {
                out.push(format!("{owner}: cmd:{name} ma manca [commands.{name}]"));
            }
            Ok(_) => {}
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn probe(programs: &[&str]) -> Probe {
        Probe { programs: programs.iter().map(|s| s.to_string()).collect(), ollama_models: None }
    }

    #[test]
    fn specs_parse() {
        assert_eq!("claude:opus".parse(), Ok(Spec::Claude(Some("opus".into()))));
        assert_eq!("codex".parse(), Ok(Spec::Codex(None)));
        assert_eq!("ollama:qwen3:14b".parse(), Ok(Spec::Ollama("qwen3:14b".into())));
        assert!("claud:opus".parse::<Spec>().is_err());
        assert!("ollama".parse::<Spec>().is_err());
    }

    #[test]
    fn resolve_skips_missing_programs() {
        let specs = ["claude:opus", "ollama:qwen3:14b", "codex"].map(String::from);
        assert!(matches!(resolve(&specs, &BTreeMap::new(), &probe(&["codex"])), Backend::Codex { model: None }));
        assert!(resolve(&specs, &BTreeMap::new(), &probe(&[])).is_mock());
    }

    #[test]
    fn unsafe_custom_commands_are_refused() {
        let shell = CommandSpec {
            argv: ["sh", "-c", "llama -p '{prompt}'"].map(String::from).to_vec(),
            stdin: false,
            local: true,
        };
        assert!(shell.problem().is_some());
        let relative = CommandSpec { argv: vec!["./llama".into()], stdin: true, local: true };
        assert!(relative.problem().is_some());
        let fine =
            CommandSpec { argv: ["llama-cli", "-p", "{prompt}"].map(String::from).to_vec(), stdin: false, local: true };
        assert!(fine.problem().is_none());

        let mut commands = BTreeMap::new();
        commands.insert("x".to_string(), shell);
        let specs = vec!["cmd:x".to_string()];
        assert!(resolve(&specs, &commands, &probe(&["sh"])).is_mock(), "mai usata, anche se installata");
        assert_eq!(problems("SEELE", &["cmd:y".into(), "boh".into()], &commands).len(), 2);
    }
}
