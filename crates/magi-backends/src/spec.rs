//! The configuration strings of the backends (`claude:opus`, `cmd:llama`, …):
//! reading, checking and choosing the first one available.

use super::Backend;
#[cfg(test)]
use super::Hold;
use super::probe::Probe;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::str::FromStr;

/// An arbitrary CLI. Placeholders in `argv`: `{prompt}`, `{system}`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CommandSpec {
    pub argv: Vec<String>,
    /// If true, the prompt (system + user) goes to stdin instead of `{prompt}`.
    #[serde(default)]
    pub stdin: bool,
    /// If true, the model runs on this machine (nothing needs to be redacted).
    #[serde(default)]
    pub local: bool,
}

const SHELLS: [&str; 9] = ["sh", "bash", "zsh", "fish", "dash", "ksh", "mksh", "ash", "busybox"];

impl CommandSpec {
    /// Why this CLI must not be used, if there is a reason.
    pub fn problem(&self) -> Option<String> {
        let Some(prog) = self.argv.first() else {
            return Some("argv is empty".into());
        };
        if prog.contains('/') && !prog.starts_with('/') {
            return Some(format!("\"{prog}\": use an absolute path or a name on PATH"));
        }
        let name = prog.rsplit('/').next().unwrap_or(prog);
        let placeholder = self.argv.iter().any(|a| a.contains("{prompt}") || a.contains("{system}"));
        if SHELLS.contains(&name) && placeholder {
            return Some(format!(
                "\"{name}\" with {{prompt}}/{{system}}: a shell would interpret the models' text; pass the prompt on \
         stdin (stdin = true) or call the program directly"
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
            ("ollama", None) => Err("\"ollama\" needs a model: ollama:<name>".into()),
            ("cmd", Some(n)) => Ok(Spec::Cmd(n)),
            ("cmd", None) => Err("\"cmd\" needs a name: cmd:<name> with [commands.<name>]".into()),
            ("mock", None) => Ok(Spec::Mock),
            _ => Err(format!("unknown backend: \"{s}\"")),
        }
    }
}

/// Picks the first available backend among those listed; `mock` if none is.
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
        // Where the cage works agy is always in it, whatever the configuration says.
        Spec::Agy(model) => (probe.has("agy") && (probe.cage || probe.agy_without_cage))
            .then(|| Backend::Agy { model, hold: probe.hold() }),
        Spec::Ollama(model) => probe.has_ollama_model(&model).then_some(Backend::Ollama { model }),
        Spec::Cmd(name) => {
            let cmd = commands.get(&name)?;
            (cmd.problem().is_none() && probe.has(&cmd.argv[0])).then(|| Backend::Cmd { name, spec: cmd.clone() })
        }
        Spec::Mock => Some(Backend::Mock),
    }
}

/// Configuration problems to show to the user (instead of ignoring them silently).
pub fn problems(owner: &str, specs: &[String], commands: &BTreeMap<String, CommandSpec>) -> Vec<String> {
    let mut out = Vec::new();
    for s in specs {
        match s.parse::<Spec>() {
            Err(e) => out.push(format!("{owner}: {e}")),
            Ok(Spec::Cmd(name)) if !commands.contains_key(&name) => {
                out.push(format!("{owner}: cmd:{name} but [commands.{name}] is missing"));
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
        Probe {
            programs: programs.iter().map(|s| s.to_string()).collect(),
            cage: true,
            ..Default::default()
        }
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
        let agy = ["agy".to_string()];
        assert!(matches!(resolve(&agy, &BTreeMap::new(), &probe(&["agy"])), Backend::Agy { .. }));
        let open = Probe { cage: false, ..probe(&["agy"]) };
        assert!(resolve(&agy, &BTreeMap::new(), &open).is_mock(), "no cage, no agy");
        assert_eq!(open.warnings().len(), 1);
    }

    #[test]
    fn agy_leaves_the_cage_only_if_the_user_says_so_and_there_is_none() {
        let agy = ["agy".to_string()];
        let allowed = Probe { cage: false, agy_without_cage: true, ..probe(&["agy"]) };
        assert!(matches!(resolve(&agy, &BTreeMap::new(), &allowed), Backend::Agy { hold: Hold::Council, .. }));
        assert!(allowed.warnings()[0].contains("without a cage"), "never silently");
        let missions = Probe { agy_in_missions: true, ..allowed.clone() };
        assert!(matches!(resolve(&agy, &BTreeMap::new(), &missions), Backend::Agy { hold: Hold::Missions, .. }));
        assert!(missions.warnings()[0].contains("missions too"));
        let works = Probe { cage: true, ..allowed.clone() };
        assert!(matches!(resolve(&agy, &BTreeMap::new(), &works), Backend::Agy { hold: Hold::Cage, .. }));
        assert!(works.warnings().is_empty());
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
        assert!(resolve(&specs, &commands, &probe(&["sh"])).is_mock(), "never used, even if installed");
        assert_eq!(problems("SEELE", &["cmd:y".into(), "boh".into()], &commands).len(), 2);
    }
}
