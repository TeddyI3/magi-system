//! What is installed on this machine: detected once, at startup.

use super::{Hold, browser};
use super::process::{Job, PrivateDir, run};
use super::spec::CommandSpec;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// What the configuration wants to know about this machine.
#[derive(Debug, Clone, Default)]
pub struct Wishes {
    /// `[security] agy_without_cage`.
    pub agy_without_cage: bool,
    /// `[security] agy_in_missions`.
    pub agy_in_missions: bool,
    /// The CLIs some list of backends names: only these are asked whether they are signed in.
    pub used: Vec<String>,
    /// Where magi remembers that agy is signed in: asking takes it seconds.
    pub state: Option<PathBuf>,
}

#[derive(Debug, Clone, Default)]
pub struct Probe {
    /// Installed and, as far as magi can tell, signed in.
    pub programs: Vec<String>,
    /// Installed, but without a login: as if they were not there.
    pub signed_out: Vec<String>,
    pub ollama_models: Option<Vec<String>>,
    /// Bubblewrap works: the CLIs that do not contain themselves can be used.
    pub cage: bool,
    /// The user lets agy run without a cage (`[security] agy_without_cage`).
    pub agy_without_cage: bool,
    /// And lets it work in missions like that (`[security] agy_in_missions`).
    pub agy_in_missions: bool,
    /// Blood Browser, the web of claude.
    pub browser: Option<PathBuf>,
    /// claude is among the CLIs in use: without the browser it has no web.
    pub wants_browser: bool,
}

/// The CLIs with an account, and the command that signs in.
pub const ACCOUNTS: [(&str, &str); 3] =
    [("claude", "claude auth login"), ("codex", "codex login"), ("agy", "agy login")];

/// Longest wait for a CLI to say whether it is signed in. Without a login agy says so in half
/// a second; with one it goes on to ask its server, and that is answer enough.
const LOGIN_TIME: Duration = Duration::from_millis(1500);
const REMEMBERED: Duration = Duration::from_secs(24 * 3600);

impl Probe {
    pub fn detect(commands: &BTreeMap<String, CommandSpec>, wishes: &Wishes) -> Probe {
        let mut wanted: Vec<String> = ["claude", "codex", "agy", "ollama"].map(String::from).to_vec();
        wanted.extend(commands.values().filter_map(|c| c.argv.first().cloned()));
        wanted.dedup();
        let found: Vec<String> = wanted.into_iter().filter(|p| on_path(p)).collect();
        let asked = |p: &&String| wishes.used.contains(p) && ACCOUNTS.iter().any(|(name, _)| name == p);
        let signed_out: Vec<String> = std::thread::scope(|s| {
            let state = wishes.state.as_deref();
            let asking: Vec<_> =
                found.iter().filter(asked).map(|p| (p, s.spawn(move || signed_out(p, state)))).collect();
            asking.into_iter().filter_map(|(p, h)| h.join().unwrap_or(false).then(|| p.clone())).collect()
        });
        let programs: Vec<String> = found.into_iter().filter(|p| !signed_out.contains(p)).collect();
        let ollama_models = programs.iter().any(|p| p == "ollama").then(list_ollama).flatten();
        let cage = programs.iter().any(|p| p == "agy") && super::cage::works();
        let browser = find(browser::PROGRAM);
        if let Some(program) = &browser {
            browser::enable(program.clone());
        }
        let wants_browser = programs.iter().any(|p| p == "claude") && wishes.used.iter().any(|p| p == "claude");
        Probe {
            programs,
            signed_out,
            ollama_models,
            cage,
            agy_without_cage: wishes.agy_without_cage,
            agy_in_missions: wishes.agy_in_missions,
            browser,
            wants_browser,
        }
    }

    /// What keeps agy on this machine, once it may be used.
    pub(crate) fn hold(&self) -> Hold {
        match (self.cage, self.agy_in_missions) {
            (true, _) => Hold::Cage,
            (false, true) => Hold::Missions,
            (false, false) => Hold::Council,
        }
    }

    pub fn has(&self, program: &str) -> bool {
        self.programs.iter().any(|p| p == program)
    }

    /// What the user should know about the CLIs of this machine.
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (name, login) in ACCOUNTS.iter().filter(|(name, _)| self.signed_out.iter().any(|p| p == name)) {
            out.push(format!("{name} is not signed in: the next model of each list takes its place (to use it: {login})"));
        }
        if self.wants_browser && self.browser.is_none() {
            out.push("blood-browser is not installed: claude has no web (magi --doctor says how)".into());
        }
        if self.has("agy") && !self.cage {
            out.push(if self.agy_without_cage && self.agy_in_missions {
                "agy runs without a cage, in missions too (agy_in_missions): it reads the project and can write anywhere"
                    .into()
            } else if self.agy_without_cage {
                "agy runs without a cage (agy_without_cage): it can write anywhere; it votes and answers, but takes \
                 no part in missions"
                    .into()
            } else {
                "agy is not used: it can write anywhere and bubblewrap (bwrap), which contains it, does not work here \
                 (to use it all the same: agy_without_cage in [security])"
                    .into()
            });
        }
        out
    }

    pub fn has_ollama_model(&self, model: &str) -> bool {
        self.ollama_models
            .as_ref()
            .is_some_and(|models| models.iter().any(|m| m == model || m.strip_suffix(":latest") == Some(model)))
    }
}

/// Does `program` say that nobody is signed in? Any other answer, or none in time, is not a
/// reason to leave it out.
fn signed_out(program: &str, state: Option<&Path>) -> bool {
    let argv: &[&str] = match program {
        "claude" => &["claude", "auth", "status"],
        "codex" => &["codex", "login", "status"],
        "agy" => &["agy", "usage"],
        _ => return false,
    };
    let note = state.filter(|_| program == "agy").map(|s| s.join("agy-signed-in"));
    let age = |p: &PathBuf| p.metadata().and_then(|m| m.modified()).ok()?.elapsed().ok();
    let fresh = |p: &PathBuf| age(p).is_some_and(|age| age < REMEMBERED);
    if note.as_ref().is_some_and(fresh) {
        return false;
    }
    let Ok(dir) = PrivateDir::new() else { return false };
    let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    let out = run(&Job::new(&argv, dir.path(), LOGIN_TIME)).is_ok_and(|o| says_signed_out(&o.stdout, &o.stderr));
    if let Some(note) = note.filter(|_| !out) {
        // Only a shortcut: if it cannot be written, agy is asked again next time.
        let _ = note.parent().map(std::fs::create_dir_all);
        let _ = std::fs::write(note, "");
    }
    out
}

fn says_signed_out(stdout: &str, stderr: &str) -> bool {
    let claude = serde_json::from_str::<serde_json::Value>(stdout.trim()).is_ok_and(|v| v["loggedIn"] == false);
    claude || [stdout, stderr].iter().any(|s| s.contains("Not logged in") || s.contains("Please sign in"))
}

/// The absolute path of a program on `PATH`.
fn find(program: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths).filter(|d| d.is_absolute()).map(|d| d.join(program)).find(|p| p.is_file())
}

/// A name on `PATH` or an absolute path to an existing file.
pub fn on_path(program: &str) -> bool {
    if program.starts_with('/') {
        return Path::new(program).is_file();
    }
    if program.contains('/') {
        // Relative paths would depend on the current folder. Never.
        return false;
    }
    find(program).is_some()
}

fn list_ollama() -> Option<Vec<String>> {
    let out = Command::new("ollama").arg("list").stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .skip(1)
            .filter_map(|l| l.split_whitespace().next().map(String::from))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn relative_programs_are_never_found() {
        assert!(on_path("sh"));
        assert!(on_path("/bin/sh") || on_path("/usr/bin/sh"));
        assert!(!on_path("./sh"));
        assert!(!on_path("bin/sh"));
        assert!(!on_path("program-that-does-not-exist-magi"));
    }

    #[test]
    fn only_a_clear_no_is_a_missing_login() {
        assert!(says_signed_out(r#"{"loggedIn": false}"#, ""), "claude");
        assert!(says_signed_out("", "Not logged in\n"), "codex");
        assert!(says_signed_out("Error: Please sign in to view account usage.", ""), "agy");
        for fine in [r#"{"loggedIn": true}"#, "Logged in using ChatGPT", "Gemini Models\tWeekly", "", "network error"] {
            assert!(!says_signed_out(fine, ""), "{fine}");
        }
        let out = Probe { signed_out: vec!["codex".into()], ..Default::default() };
        assert!(!out.has("codex") && out.warnings()[0].contains("codex login"));
    }
}
