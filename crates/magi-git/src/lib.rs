//! git per magi, sempre in una forma che non esegue niente del repository:
//!
//! - niente fsmonitor (in un repository ostile può avviare un programma) e
//!   niente hook (`core.hooksPath` punta a /dev/null);
//! - i diff non usano programmi esterni né textconv;
//! - nessun lock facoltativo, nessuna richiesta di credenziali, nessuna
//!   variabile `GIT_DIR` & co. ereditata dall'ambiente.
//!
//! - questo modulo: ramo e stato, per il prompt e per il consiglio
//! - [`worktree`]: le copie di lavoro separate in cui scrivono le missioni

pub mod worktree;

pub use worktree::{FileStat, Snapshot, Worktree};

use magi_text as text;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Variabili che sposterebbero i comandi su un altro repository o farebbero
/// partire un programma esterno per i diff.
const INHERITED: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_EXTERNAL_DIFF",
];

/// Un comando git che non esegue nulla del repository.
fn command(dir: &Path) -> Command {
    let mut c = Command::new("git");
    c.args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", "-c", "core.hooksPath=/dev/null"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(dir)
        .stdin(Stdio::null());
    for var in INHERITED {
        c.env_remove(var);
    }
    c
}

/// Esegue il comando: stdout se è andato bene, altrimenti l'errore di git in una riga.
fn finish(mut c: Command) -> Result<String, String> {
    let out = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| format!("git: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(error(&out.stderr)) }
}

fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = command(dir);
    c.args(args);
    finish(c)
}

/// Le righe di errore di git, ripulite, in una riga sola.
fn error(stderr: &[u8]) -> String {
    let cleaned = text::clean(&String::from_utf8_lossy(stderr));
    let lines: Vec<&str> = cleaned.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let msg = if lines.is_empty() { "errore".to_string() } else { lines.join(" · ") };
    format!("git: {}", text::one_line(&msg, 300))
}

pub fn branch(cwd: &Path) -> Option<String> {
    run(cwd, &["rev-parse", "--abbrev-ref", "HEAD"]).ok().map(|s| text::one_line(&s, 80))
}

pub fn status(cwd: &Path) -> String {
    run(cwd, &["status", "-sb", "--ahead-behind"])
        .map(|s| text::clean(&s).lines().take(25).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
}

/// La cartella principale del repository che contiene `cwd`.
pub fn toplevel(cwd: &Path) -> Option<PathBuf> {
    run(cwd, &["rev-parse", "--show-toplevel"]).ok().map(|s| PathBuf::from(s.trim_end_matches('\n')))
}

/// Il repository ha modifiche non registrate in un commit (file nuovi compresi)?
pub fn is_dirty(repo: &Path) -> bool {
    run(repo, &["status", "--porcelain"]).is_ok_and(|s| !s.trim().is_empty())
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// Una cartella temporanea che sparisce alla fine del test.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-git-prova-{}", magi_text::ids::random_hex()));
            std::fs::create_dir(&p).unwrap();
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// git "normale", senza le protezioni di magi: serve a preparare i casi.
    pub fn plain_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=prova", "-c", "user.email=prova@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// Un repository con un primo commit che contiene questi file.
    pub fn repo_with(files: &[(&str, &[u8])]) -> TempDir {
        let t = TempDir::new();
        plain_git(&t.0, &["init", "-q", "-b", "main"]);
        for (path, content) in files {
            std::fs::write(t.0.join(path), content).unwrap();
        }
        plain_git(&t.0, &["add", "-A"]);
        plain_git(&t.0, &["-c", "core.hooksPath=/dev/null", "commit", "-qm", "inizio"]);
        t
    }
}

#[cfg(test)]
mod tests {
    use super::testing::*;
    use super::*;

    #[test]
    fn branch_status_and_dirtiness() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        assert_eq!(branch(&repo.0).as_deref(), Some("main"));
        assert!(!is_dirty(&repo.0));
        std::fs::write(repo.0.join("b.txt"), "b").unwrap();
        assert!(is_dirty(&repo.0), "un file nuovo conta");
        assert!(status(&repo.0).contains("?? b.txt"));
        let outside = TempDir::new();
        assert!(branch(&outside.0).is_none() && toplevel(&outside.0).is_none());
    }
}
