//! What is installed on this machine: detected once, at startup.

use super::spec::CommandSpec;
use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

pub struct Probe {
    pub programs: Vec<String>,
    pub ollama_models: Option<Vec<String>>,
    /// Bubblewrap works: the CLIs that do not contain themselves can be used.
    pub cage: bool,
    /// The user lets agy run without a cage (`[security] agy_without_cage`).
    pub agy_without_cage: bool,
}

impl Probe {
    pub fn detect(commands: &BTreeMap<String, CommandSpec>, agy_without_cage: bool) -> Probe {
        let mut wanted: Vec<String> = ["claude", "codex", "agy", "ollama"].map(String::from).to_vec();
        wanted.extend(commands.values().filter_map(|c| c.argv.first().cloned()));
        wanted.dedup();
        let programs: Vec<String> = wanted.into_iter().filter(|p| on_path(p)).collect();
        let ollama_models = programs.iter().any(|p| p == "ollama").then(list_ollama).flatten();
        let cage = programs.iter().any(|p| p == "agy") && super::cage::works();
        Probe { programs, ollama_models, cage, agy_without_cage }
    }

    pub fn has(&self, program: &str) -> bool {
        self.programs.iter().any(|p| p == program)
    }

    /// What the user should know about the CLIs of this machine.
    pub fn warnings(&self) -> Vec<String> {
        if !self.has("agy") || self.cage {
            return Vec::new();
        }
        let warning = if self.agy_without_cage {
            "agy runs without a cage (agy_without_cage): it can write anywhere; it votes and answers, but takes no part \
             in missions"
        } else {
            "agy is not used: it can write anywhere and bubblewrap (bwrap), which contains it, does not work here \
             (to use it all the same: agy_without_cage in [security])"
        };
        vec![warning.into()]
    }

    pub fn has_ollama_model(&self, model: &str) -> bool {
        self.ollama_models
            .as_ref()
            .is_some_and(|models| models.iter().any(|m| m == model || m.strip_suffix(":latest") == Some(model)))
    }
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
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| d.is_absolute() && d.join(program).is_file()))
        .unwrap_or(false)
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
}
