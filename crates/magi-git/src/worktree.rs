//! The separate working copies (git worktrees) where a mission writes.
//!
//! The copy starts at the last commit, outside the project. Right after creating it
//! magi reads where its git folder is; from then on it no longer trusts the copy's
//! `.git` file (whoever writes there could change it): every command names the git
//! folder and the working folder explicitly. The work enters the project only as
//! changes to files, without a commit, and only if the whole patch applies.

use super::{command, error, finish, run};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Beyond this size the patch is neither read nor applied.
pub const MAX_PATCH: u64 = 16 * 1024 * 1024;

/// Every diff: from the copy's index, no guessed renames, no external programs.
const DIFF: [&str; 5] = ["diff", "--cached", "--no-renames", "--no-ext-diff", "--no-textconv"];

#[derive(Debug)]
pub struct Worktree {
    repo: PathBuf,
    path: PathBuf,
    gitdir: PathBuf,
    base: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStat {
    pub path: String,
    /// `None` for binary files.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// `A` new, `M` modified, `D` deleted, `T` type changed.
    pub status: char,
    /// After the change the file is a symbolic link.
    pub symlink: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub files: Vec<FileStat>,
    /// The whole patch against the starting commit, binaries included. Exact bytes:
    /// files that are not UTF-8 must reach the project as they are.
    pub patch: Vec<u8>,
}

impl Snapshot {
    pub fn is_empty(&self) -> bool {
        self.files.is_empty()
    }

    pub fn added(&self) -> u32 {
        self.files.iter().filter_map(|f| f.added).sum()
    }

    pub fn removed(&self) -> u32 {
        self.files.iter().filter_map(|f| f.removed).sum()
    }

    /// The patch as text (to read it), with invalid bytes replaced.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.patch).into_owned()
    }
}

impl Worktree {
    /// A copy of the repository that contains `cwd`, at the last commit, in
    /// `parent/<name>`. `parent` is created with mode 0700 if it is missing.
    pub fn create(cwd: &Path, parent: &Path, name: &str) -> Result<Worktree, String> {
        let repo = super::toplevel(cwd).ok_or("not a git repository: a mission works on a git copy")?;
        let base = run(&repo, &["rev-parse", "--verify", "--quiet", "HEAD^{commit}"])
            .map_err(|_| "the repository has no commit to start from yet".to_string())?
            .trim()
            .to_string();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(parent)
            .map_err(|e| format!("{}: {e}", parent.display()))?;
        let path = parent.join(name);
        if path.exists() {
            return Err(format!("{} already exists", path.display()));
        }
        let mut add = command(&repo);
        add.args(["worktree", "add", "--detach", "--quiet"]).arg(&path).arg(&base);
        finish(add)?;
        // git has just written the copy's .git file: this is the only time it is read.
        let gitdir = run(&path, &["rev-parse", "--absolute-git-dir"]).map(|s| PathBuf::from(s.trim_end()));
        let common = run(&repo, &["rev-parse", "--path-format=absolute", "--git-common-dir"])
            .map(|s| PathBuf::from(s.trim_end()));
        match (gitdir, common) {
            (Ok(gitdir), Ok(common)) if gitdir.starts_with(common.join("worktrees")) => {
                Ok(Worktree { repo, path, gitdir, base })
            }
            _ => {
                let _ = remove_registered(&repo, &path);
                Err("git did not recognise the working copy".into())
            }
        }
    }

    /// The folder of the copy.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The main folder of the project.
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// The commit the copy started from.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// git on the copy, with the git folder and the working folder made explicit.
    fn git(&self) -> Command {
        let mut c = command(&self.path);
        c.arg("--git-dir").arg(&self.gitdir).arg("--work-tree").arg(&self.path);
        c
    }

    fn git_run(&self, args: &[&str]) -> Result<String, String> {
        let mut c = self.git();
        c.args(args);
        finish(c)
    }

    /// The files git tracks in the copy.
    pub fn tracked(&self) -> Vec<String> {
        self.git_run(&["ls-files", "-z"])
            .map(|out| out.split('\0').filter(|p| !p.is_empty()).map(String::from).collect())
            .unwrap_or_default()
    }

    /// The files changed so far, to show the progress. It does not touch the index.
    pub fn changed(&self) -> Vec<String> {
        self.git_run(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])
            .map(|out| parse_porcelain(&out))
            .unwrap_or_default()
    }

    /// Records in the copy's index everything it contains (new files included, ignored
    /// ones excluded) and returns the diff from the starting commit.
    pub fn snapshot(&self) -> Result<Snapshot, String> {
        self.git_run(&["add", "--all"])?;
        let base = self.base.as_str();
        let numstat = self.git_run(&[&DIFF[..], &["--numstat", "-z", base]].concat())?;
        let raw = self.git_run(&[&DIFF[..], &["--raw", "-z", base]].concat())?;
        Ok(Snapshot { files: parse_stats(&numstat, &raw), patch: self.patch()? })
    }

    fn patch(&self) -> Result<Vec<u8>, String> {
        let mut c = self.git();
        c.args(DIFF)
            .args(["--binary", "--full-index", "--no-color", self.base.as_str()])
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| format!("git: {e}"))?;
        let mut buf = Vec::new();
        let read = child.stdout.take().map(|out| out.take(MAX_PATCH + 1).read_to_end(&mut buf));
        if buf.len() as u64 > MAX_PATCH {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("diff over {} MiB: too large to review", MAX_PATCH >> 20));
        }
        let ok = child.wait().is_ok_and(|s| s.success());
        match read {
            Some(Ok(_)) if ok => Ok(buf),
            _ => Err("git diff failed".into()),
        }
    }

    /// Applies the work to the project: only the files, without a commit and without
    /// touching the index. It first checks that the whole patch applies: if not,
    /// nothing changes.
    pub fn apply(&self, snapshot: &Snapshot) -> Result<(), String> {
        if snapshot.patch.is_empty() {
            return Ok(());
        }
        self.apply_patch(&snapshot.patch, true)?;
        self.apply_patch(&snapshot.patch, false)
    }

    fn apply_patch(&self, patch: &[u8], check_only: bool) -> Result<(), String> {
        let mut c = command(&self.repo);
        c.args(["apply", "--whitespace=nowarn"]);
        if check_only {
            c.arg("--check");
        }
        c.arg("-").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = c.spawn().map_err(|e| format!("git: {e}"))?;
        let writer = child.stdin.take().map(|mut pipe| {
            let data = patch.to_vec();
            std::thread::spawn(move || {
                let _ = pipe.write_all(&data);
            })
        });
        let out = child.wait_with_output().map_err(|e| format!("git: {e}"))?;
        if let Some(w) = writer {
            let _ = w.join();
        }
        if out.status.success() { Ok(()) } else { Err(error(&out.stderr)) }
    }

    /// Removes the copy and its registration in the repository.
    pub fn remove(self) -> Result<(), String> {
        remove_registered(&self.repo, &self.path)
    }

    /// Leaves the copy where it is, to look at it by hand; returns its folder.
    pub fn keep(self) -> PathBuf {
        self.path
    }
}

fn remove_registered(repo: &Path, path: &Path) -> Result<(), String> {
    let mut c = command(repo);
    c.args(["worktree", "remove", "--force", "--force"]).arg(path);
    // If git cannot do it (folder already gone or damaged), it is removed by hand.
    let _ = finish(c);
    if path.exists() {
        let _ = std::fs::remove_dir_all(path);
    }
    let _ = run(repo, &["worktree", "prune"]);
    if path.exists() { Err(format!("{} could not be removed", path.display())) } else { Ok(()) }
}

/// `XY path\0` for every entry of `git status --porcelain=v1 -z`.
fn parse_porcelain(out: &str) -> Vec<String> {
    let mut paths: Vec<String> = out.split('\0').filter(|e| e.len() > 3).map(|e| e[3..].to_string()).collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Joins `--raw -z` (status and mode of each file) and `--numstat -z` (lines).
fn parse_stats(numstat: &str, raw: &str) -> Vec<FileStat> {
    let mut lines: HashMap<&str, (Option<u32>, Option<u32>)> = HashMap::new();
    for entry in numstat.split('\0') {
        let mut parts = entry.splitn(3, '\t');
        if let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) {
            lines.insert(path, (a.parse().ok(), r.parse().ok()));
        }
    }
    let mut out = Vec::new();
    let mut tokens = raw.split('\0');
    while let Some(head) = tokens.next() {
        let Some(head) = head.strip_prefix(':') else { continue };
        let Some(path) = tokens.next() else { break };
        let fields: Vec<&str> = head.split(' ').collect();
        let status = fields.get(4).and_then(|s| s.chars().next()).unwrap_or('M');
        let symlink = fields.get(1).is_some_and(|mode| *mode == "120000");
        let (added, removed) = lines.get(path).copied().unwrap_or((None, None));
        out.push(FileStat { path: path.to_string(), added, removed, status, symlink });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn worktree_of(repo: &TempDir, parent: &TempDir) -> Worktree {
        Worktree::create(&repo.0, &parent.0.join("missions"), "test").unwrap()
    }

    #[test]
    fn a_mission_copy_from_start_to_finish() {
        let repo = repo_with(&[("README.md", b"a\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        assert!(wt.path().starts_with(&parent.0) && wt.path().join("README.md").exists());

        std::fs::write(wt.path().join("README.md"), "a\nb\n").unwrap();
        std::fs::create_dir(wt.path().join("src")).unwrap();
        std::fs::write(wt.path().join("src/new.txt"), "x\n").unwrap();
        assert_eq!(wt.changed(), ["README.md", "src/new.txt"]);

        let snap = wt.snapshot().unwrap();
        let by_path = |p: &str| snap.files.iter().find(|f| f.path == p).cloned().unwrap();
        assert_eq!(by_path("README.md").status, 'M');
        assert_eq!((by_path("src/new.txt").status, by_path("src/new.txt").added), ('A', Some(1)));
        assert_eq!((snap.added(), snap.removed()), (2, 0));

        wt.apply(&snap).unwrap();
        assert_eq!(std::fs::read_to_string(repo.0.join("README.md")).unwrap(), "a\nb\n");
        assert_eq!(std::fs::read_to_string(repo.0.join("src/new.txt")).unwrap(), "x\n");
        assert!(plain_git(&repo.0, &["diff", "--cached"]).is_empty(), "nothing in the project's index");
        assert!(plain_git(&repo.0, &["log", "--oneline"]).lines().count() == 1, "no commit");

        let path = wt.path().to_path_buf();
        wt.remove().unwrap();
        assert!(!path.exists());
        assert_eq!(plain_git(&repo.0, &["worktree", "list", "--porcelain"]).matches("worktree ").count(), 1);
    }

    #[test]
    fn the_copy_cannot_redirect_git() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        std::fs::write(wt.path().join(".git"), "gitdir: /no/where\n").unwrap();
        std::fs::write(wt.path().join("b.txt"), "b\n").unwrap();
        let snap = wt.snapshot().unwrap();
        assert_eq!(snap.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
        wt.remove().unwrap();
    }

    #[test]
    fn hooks_never_run() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let parent = TempDir::new();
        let marker = parent.0.join("hook-ran");
        let hook = repo.0.join(".git/hooks/post-checkout");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        // With plain git the hook really runs: the case is valid.
        plain_git(&repo.0, &["worktree", "add", "-q", "--detach", parent.0.join("plain").to_str().unwrap()]);
        assert!(marker.exists(), "the test hook is not executable");
        std::fs::remove_file(&marker).unwrap();

        let wt = worktree_of(&repo, &parent);
        assert!(!marker.exists(), "magi ran one of the repository's hooks");
        wt.remove().unwrap();
    }

    #[test]
    fn apply_is_all_or_nothing() {
        let repo = repo_with(&[("a.txt", b"1\n2\n3\n"), ("b.txt", b"x\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        std::fs::write(wt.path().join("a.txt"), "1\ntwo\n3\n").unwrap();
        std::fs::write(wt.path().join("b.txt"), "y\n").unwrap();
        let snap = wt.snapshot().unwrap();
        // Meanwhile the user changed the same line.
        std::fs::write(repo.0.join("a.txt"), "1\nTWO\n3\n").unwrap();
        assert!(wt.apply(&snap).is_err());
        assert_eq!(std::fs::read_to_string(repo.0.join("b.txt")).unwrap(), "x\n", "no file left halfway");
        wt.remove().unwrap();
    }

    #[test]
    fn bytes_symlinks_and_binaries_survive() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        let latin1: &[u8] = b"caff\xe8\n";
        let binary: &[u8] = &[0, 159, 146, 150, 0, 1];
        std::fs::write(wt.path().join("latin.txt"), latin1).unwrap();
        std::fs::write(wt.path().join("data.bin"), binary).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", wt.path().join("link")).unwrap();
        let snap = wt.snapshot().unwrap();
        let get = |p: &str| snap.files.iter().find(|f| f.path == p).cloned().unwrap();
        assert!(get("link").symlink);
        assert_eq!(get("data.bin").added, None, "binary");
        wt.apply(&snap).unwrap();
        assert_eq!(std::fs::read(repo.0.join("latin.txt")).unwrap(), latin1);
        assert_eq!(std::fs::read(repo.0.join("data.bin")).unwrap(), binary);
        assert!(std::fs::symlink_metadata(repo.0.join("link")).unwrap().file_type().is_symlink());
        wt.remove().unwrap();
    }

    #[test]
    fn no_commit_means_no_mission() {
        let empty = TempDir::new();
        plain_git(&empty.0, &["init", "-q"]);
        let parent = TempDir::new();
        assert!(Worktree::create(&empty.0, &parent.0, "x").unwrap_err().contains("commit"));
        let outside = TempDir::new();
        assert!(Worktree::create(&outside.0, &parent.0, "x").is_err());
    }
}
