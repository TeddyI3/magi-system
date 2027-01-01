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

pub use worktree::{Carried, FileStat, Mark, Snapshot, Worktree};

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

/// Exact reference for scoping remembered work. A detached checkout is its own scope.
pub fn revision(cwd: &Path) -> Option<(String, String)> {
    let commit = run(cwd, &["rev-parse", "--verify", "HEAD^{commit}"]).ok()?.trim().to_owned();
    let branch =
        run(cwd, &["symbolic-ref", "--quiet", "HEAD"]).map(|s| s.trim().to_owned()).unwrap_or_else(|_| commit.clone());
    Some((branch, commit))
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

/// The files git knows in the project that contains `cwd`, new ones included and ignored
/// ones not: what a mission would find in its copy.
pub fn files(cwd: &Path) -> Vec<String> {
    let dir = toplevel(cwd).unwrap_or_else(|| cwd.to_path_buf());
    run(&dir, &["ls-files", "-z", "--cached", "--others", "--exclude-standard"])
        .map(|out| out.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
        .unwrap_or_default()
}

/// Does the repository have changes not recorded in a commit (new files included)?
pub fn is_dirty(repo: &Path) -> bool {
    run(repo, &["status", "--porcelain"]).is_ok_and(|s| !s.trim().is_empty())
}

/// The name of the remote: `origin` if there is one, else the first.
pub fn remote(repo: &Path) -> Option<String> {
    let names = run(repo, &["remote"]).ok()?;
    names.lines().find(|n| *n == "origin").or_else(|| names.lines().next()).map(|n| text::one_line(n, 80))
}

/// Does the current branch know where to push?
pub fn has_upstream(repo: &Path) -> bool {
    run(repo, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{upstream}"]).is_ok()
}

/// Makes `dir` a repository a mission can work on: `git init` if it is in none, and a
/// first commit if the repository has none yet, with every file git does not ignore
/// except those `keep` refuses (they stay as they are, uncommitted). Local only: no
/// remote is added. Returns whether anything was created.
pub fn init(dir: &Path, keep: &dyn Fn(&str) -> bool) -> Result<bool, String> {
    let repo = match toplevel(dir) {
        Some(repo) => repo,
        None => {
            run(dir, &["init", "--quiet"])?;
            toplevel(dir).ok_or("git init did not make a repository")?
        }
    };
    if run(&repo, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"]).is_ok() {
        return Ok(false);
    }
    run(&repo, &["add", "--all"])?;
    let staged = run(&repo, &["diff", "--cached", "--name-only", "-z"])?;
    for path in staged.split('\0').filter(|p| !p.is_empty() && !keep(p)) {
        run(&repo, &["rm", "--cached", "--quiet", "--", path])?;
    }
    let mut c = command(&repo);
    if run(&repo, &["config", "--get", "user.email"]).is_err() {
        c.args(["-c", "user.name=magi", "-c", "user.email=magi@localhost"]);
    }
    c.args(["commit", "--quiet", "--no-verify", "--no-gpg-sign", "--allow-empty", "-m", "magi: first commit"]);
    finish(c)?;
    Ok(true)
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
    fn a_folder_becomes_a_repository_without_its_secrets() {
        let dir = TempDir::new();
        std::fs::write(dir.0.join("notes.md"), "trip\n").unwrap();
        std::fs::write(dir.0.join(".env"), "TOKEN=x\n").unwrap();
        assert!(toplevel(&dir.0).is_none());
        assert!(init(&dir.0, &|p: &str| p != ".env").unwrap());
        assert_eq!(plain_git(&dir.0, &["ls-files"]), "notes.md\n");
        assert!(dir.0.join(".env").exists(), "kept on disk, out of the commit");
        assert_eq!(plain_git(&dir.0, &["remote"]), "", "local only");
        assert!(!init(&dir.0, &|_| true).unwrap(), "nothing to do the second time");

        let empty = TempDir::new();
        plain_git(&empty.0, &["init", "-q"]);
        assert!(init(&empty.0, &|_| true).unwrap(), "a repository without commits gets one");
        assert_eq!(plain_git(&empty.0, &["rev-list", "--count", "HEAD"]).trim(), "1");
    }

    #[test]
    fn revision_distinguishes_a_branch_from_a_detached_checkout() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let head = plain_git(&repo.0, &["rev-parse", "HEAD"]).trim().to_owned();
        assert_eq!(revision(&repo.0), Some(("refs/heads/main".into(), head.clone())));
        plain_git(&repo.0, &["checkout", "--detach", "-q"]);
        assert_eq!(revision(&repo.0), Some((head.clone(), head)));
    }

    #[test]
    fn branch_status_and_dirtiness() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        assert_eq!(branch(&repo.0).as_deref(), Some("main"));
        assert!(!is_dirty(&repo.0));
        std::fs::write(repo.0.join("b.txt"), "b").unwrap();
        assert!(is_dirty(&repo.0), "a new file counts");
        assert!(status(&repo.0).contains("?? b.txt"));
        let known = files(&repo.0);
        assert!(known.len() == 2 && known.contains(&"b.txt".to_string()), "a new file counts: {known:?}");
        let outside = TempDir::new();
        assert!(branch(&outside.0).is_none() && toplevel(&outside.0).is_none());
    }
}
