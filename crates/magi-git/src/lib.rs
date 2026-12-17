//! git for magi, always in a form that runs nothing from the repository:
//!
//! - no fsmonitor (in a hostile repository it can start a program) and no hooks
//!   (`core.hooksPath` points to /dev/null);
//! - diffs use no external programs and no textconv;
//! - no optional locks, no credential prompts, no `GIT_DIR` & co. inherited from
//!   the environment.
//!
//! - this module: branch and status, for the prompt and the council
//! - [`worktree`]: the separate working copies where missions write

pub mod worktree;

pub use worktree::{FileStat, Snapshot, Worktree};

use magi_text as text;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Variables that would move the commands to another repository or start an
/// external program for the diffs.
const INHERITED: [&str; 7] = [
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_EXTERNAL_DIFF",
];

/// A git command that runs nothing from the repository.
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

/// Runs the command: stdout if it went well, otherwise git's error in one line.
fn finish(mut c: Command) -> Result<String, String> {
    let out = c.stdout(Stdio::piped()).stderr(Stdio::piped()).output().map_err(|e| format!("git: {e}"))?;
    if out.status.success() { Ok(String::from_utf8_lossy(&out.stdout).into_owned()) } else { Err(error(&out.stderr)) }
}

fn run(dir: &Path, args: &[&str]) -> Result<String, String> {
    let mut c = command(dir);
    c.args(args);
    finish(c)
}

/// git's error lines, cleaned, in a single line.
fn error(stderr: &[u8]) -> String {
    let cleaned = text::clean(&String::from_utf8_lossy(stderr));
    let lines: Vec<&str> = cleaned.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let msg = if lines.is_empty() { "error".to_string() } else { lines.join(" · ") };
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

/// The main folder of the repository that contains `cwd`.
pub fn toplevel(cwd: &Path) -> Option<PathBuf> {
    run(cwd, &["rev-parse", "--show-toplevel"]).ok().map(|s| PathBuf::from(s.trim_end_matches('\n')))
}

/// Does the repository have changes not recorded in a commit (new files included)?
pub fn is_dirty(repo: &Path) -> bool {
    run(repo, &["status", "--porcelain"]).is_ok_and(|s| !s.trim().is_empty())
}

#[cfg(test)]
pub(crate) mod testing {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// A temporary folder that goes away at the end of the test.
    pub struct TempDir(pub PathBuf);

    impl TempDir {
        pub fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-git-test-{}", magi_text::ids::random_hex()));
            std::fs::create_dir(&p).unwrap();
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// "Plain" git, without magi's protections: used to prepare the cases.
    pub fn plain_git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8_lossy(&out.stdout).into_owned()
    }

    /// A repository whose first commit contains these files.
    pub fn repo_with(files: &[(&str, &[u8])]) -> TempDir {
        let t = TempDir::new();
        plain_git(&t.0, &["init", "-q", "-b", "main"]);
        for (path, content) in files {
            std::fs::write(t.0.join(path), content).unwrap();
        }
        plain_git(&t.0, &["add", "-A"]);
        plain_git(&t.0, &["-c", "core.hooksPath=/dev/null", "commit", "-qm", "start"]);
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
        assert!(is_dirty(&repo.0), "a new file counts");
        assert!(status(&repo.0).contains("?? b.txt"));
        let outside = TempDir::new();
        assert!(branch(&outside.0).is_none() && toplevel(&outside.0).is_none());
    }
}
