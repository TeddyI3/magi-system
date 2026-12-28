//! The separate working copies (git worktrees) where a mission writes.
//!
//! The copy starts from what the project holds now: the last commit, plus the changes
//! not committed yet and the new files (not the ignored ones), recorded in the copy as
//! its starting point. Right after creating it magi reads where its git folder is;
//! from then on it no longer trusts the copy's `.git` file (whoever writes there could
//! change it): every command names the git folder and the working folder explicitly.
//! The work enters the project only as changes to files, without a commit, and only if
//! the whole patch applies. A file moved without changes travels as a rename, without
//! its content, whatever its size.

use super::{command, error, finish, run};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Beyond this size the patch is neither read nor applied.
pub const MAX_PATCH: u64 = 16 * 1024 * 1024;

/// Every diff: from the copy's index, renames only for identical content, no external
/// programs.
const DIFF: [&str; 5] = ["diff", "--cached", "--find-renames=100%", "--no-ext-diff", "--no-textconv"];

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
    /// `A` new, `M` modified, `D` deleted, `T` type changed, `R` moved unchanged.
    pub status: char,
    /// After the change the file is a symbolic link.
    pub symlink: bool,
    /// Where a moved file was (`R`).
    pub from: Option<String>,
}

/// A moment in the life of a copy.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark(String);

/// See [`Worktree::still`].
#[derive(Debug)]
pub struct Still(PathBuf);

impl Still {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Still {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// What [`Worktree::create`] brought from the project besides the last commit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Carried {
    /// Paths changed, new or deleted in the project and the same in the copy.
    pub paths: Vec<String>,
    /// Paths changed or new in the project that the copy does not have (refused by
    /// the caller, or not a file).
    pub left: Vec<String>,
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
    /// A copy of the repository that contains `cwd`, in `parent/<name>`, as the project
    /// is now: `carry` says which uncommitted files may come along (a new file it refuses
    /// stays out of the copy). `parent` is created with mode 0700 if it is missing.
    pub fn create(
        cwd: &Path,
        parent: &Path,
        name: &str,
        carry: &dyn Fn(&str) -> bool,
    ) -> Result<(Worktree, Carried), String> {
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
                let mut wt = Worktree { repo, path, gitdir, base };
                match wt.carry_over(carry) {
                    Ok(carried) => Ok((wt, carried)),
                    Err(e) => {
                        let _ = wt.remove();
                        Err(e)
                    }
                }
            }
            _ => {
                let _ = remove_registered(&repo, &path);
                Err("git did not recognise the working copy".into())
            }
        }
    }

    /// Brings the project's uncommitted state into the copy and records it there as a
    /// commit (never on a branch, never in the project): the starting point of the diff.
    fn carry_over(&mut self, carry: &dyn Fn(&str) -> bool) -> Result<Carried, String> {
        let status = run(&self.repo, &["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])?;
        let mut carried = Carried::default();
        for rel in parse_porcelain(&status) {
            let (from, to) = (self.repo.join(&rel), self.path.join(&rel));
            if !plain_relative(&rel) {
                carried.left.push(rel);
                continue;
            }
            match std::fs::symlink_metadata(&from) {
                Ok(meta) if meta.is_file() || meta.file_type().is_symlink() => {
                    if !carry(&rel) {
                        carried.left.push(rel);
                        continue;
                    }
                    copy_entry(&from, &to, meta.file_type().is_symlink()).map_err(|e| format!("{rel}: {e}"))?;
                    carried.paths.push(rel);
                }
                Ok(_) => carried.left.push(rel),
                Err(_) => {
                    remove_entry(&to).map_err(|e| format!("{rel}: {e}"))?;
                    carried.paths.push(rel);
                }
            }
        }
        if carried.paths.is_empty() {
            return Ok(carried);
        }
        self.git_run(&["add", "--all"])?;
        let tree = self.git_run(&["write-tree"])?.trim().to_string();
        let mut c = self.git();
        c.args([
            "commit-tree",
            "--no-gpg-sign",
            &tree,
            "-p",
            &self.base,
            "-m",
            "magi: the project's uncommitted state",
        ]);
        for var in ["GIT_AUTHOR_NAME", "GIT_COMMITTER_NAME"] {
            c.env(var, "magi");
        }
        for var in ["GIT_AUTHOR_EMAIL", "GIT_COMMITTER_EMAIL"] {
            c.env(var, "magi@localhost");
        }
        let base = finish(c)?.trim().to_string();
        self.git_run(&["update-ref", "--no-deref", "HEAD", &base])?;
        self.base = base;
        Ok(carried)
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

    /// The copy as it is now, to compare with later: [`Worktree::since`].
    pub fn mark(&self) -> Result<Mark, String> {
        self.git_run(&["add", "--all"])?;
        Ok(Mark(self.git_run(&["write-tree"])?.trim().to_string()))
    }

    /// What changed in the copy after `mark`, as a patch to read (never to apply).
    pub fn since(&self, mark: &Mark) -> Result<String, String> {
        self.git_run(&["add", "--all"])?;
        self.patch_from(&mark.0).map(|p| String::from_utf8_lossy(&p).into_owned())
    }

    /// The files as they are now in a folder of their own, without git, that stays still while
    /// the copy changes. It goes away with the value.
    pub fn still(&self) -> Result<Still, String> {
        let mut name = self.path().file_name().unwrap_or_default().to_os_string();
        name.push("-still");
        let still = Still(self.path().with_file_name(name));
        self.git_run(&["add", "--all"])?;
        self.git_run(&["checkout-index", "--all", "--force", &format!("--prefix={}/", still.0.display())])?;
        Ok(still)
    }

    /// The copy as it was before anybody worked in it.
    pub fn start(&self) -> Mark {
        Mark(self.base.clone())
    }

    /// Puts the copy back as it was at `mark`: what a run of the tests left behind is not
    /// the mission's work. The ignored files (caches, builds) stay, for the next run.
    pub fn rewind(&self, mark: &Mark) -> Result<(), String> {
        self.git_run(&["read-tree", "--reset", &mark.0])?;
        self.git_run(&["checkout-index", "--all", "--force"])?;
        self.git_run(&["clean", "-d", "--force", "--quiet"]).map(|_| ())
    }

    fn patch(&self) -> Result<Vec<u8>, String> {
        self.patch_from(&self.base)
    }

    fn patch_from(&self, tree: &str) -> Result<Vec<u8>, String> {
        let mut c = self.git();
        c.args(DIFF)
            .args(["--binary", "--full-index", "--no-color", tree])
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

/// A path as git gives it: relative, without `..`.
fn plain_relative(rel: &str) -> bool {
    !rel.is_empty() && !rel.starts_with('/') && rel.split('/').all(|c| !c.is_empty() && c != "." && c != "..")
}

/// Copies a file (content and permissions) or a symbolic link, replacing what is there.
fn copy_entry(from: &Path, to: &Path, symlink: bool) -> std::io::Result<()> {
    remove_entry(to)?;
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if symlink {
        std::os::unix::fs::symlink(std::fs::read_link(from)?, to)
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// Removes a file, a link or a folder, if there is one.
fn remove_entry(path: &Path) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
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

/// Joins `--raw -z` (status and mode of each file) and `--numstat -z` (lines). A
/// rename has two paths: in `--numstat` after an empty one, in `--raw` after the status.
fn parse_stats(numstat: &str, raw: &str) -> Vec<FileStat> {
    let mut lines: HashMap<&str, (Option<u32>, Option<u32>)> = HashMap::new();
    let mut entries = numstat.split('\0');
    while let Some(entry) = entries.next() {
        let mut parts = entry.splitn(3, '\t');
        if let (Some(a), Some(r), Some(path)) = (parts.next(), parts.next(), parts.next()) {
            let path = if path.is_empty() { entries.nth(1).unwrap_or("") } else { path };
            lines.insert(path, (a.parse().ok(), r.parse().ok()));
        }
    }
    let mut out = Vec::new();
    let mut tokens = raw.split('\0');
    while let Some(head) = tokens.next() {
        let Some(head) = head.strip_prefix(':') else { continue };
        let Some(first) = tokens.next() else { break };
        let fields: Vec<&str> = head.split(' ').collect();
        let status = fields.get(4).and_then(|s| s.chars().next()).unwrap_or('M');
        let (from, path) = match status {
            'R' | 'C' => match tokens.next() {
                Some(to) => (Some(first.to_string()), to),
                None => break,
            },
            _ => (None, first),
        };
        let symlink = fields.get(1).is_some_and(|mode| *mode == "120000");
        let (added, removed) = lines.get(path).copied().unwrap_or((None, None));
        out.push(FileStat { path: path.to_string(), added, removed, status, symlink, from });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::testing::*;
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn worktree_of(repo: &TempDir, parent: &TempDir) -> Worktree {
        Worktree::create(&repo.0, &parent.0.join("missions"), "test", &|_| true).unwrap().0
    }

    #[test]
    fn a_still_copy_does_not_move_with_the_work() {
        let (repo, parent) = (repo_with(&[("a.txt", b"one\n"), (".gitignore", b"cache/\n")]), TempDir::new());
        let wt = worktree_of(&repo, &parent);
        std::fs::create_dir_all(wt.path().join("src")).unwrap();
        std::fs::write(wt.path().join("src/new.txt"), "x\n").unwrap();
        let still = wt.still().unwrap();
        std::fs::write(wt.path().join("a.txt"), "changed\n").unwrap();
        std::fs::remove_file(wt.path().join("src/new.txt")).unwrap();
        let read = |f: &str| std::fs::read_to_string(still.path().join(f)).unwrap();
        assert_eq!((read("a.txt").as_str(), read("src/new.txt").as_str()), ("one\n", "x\n"));
        assert!(!still.path().join(".git").exists() && !still.path().starts_with(wt.path()));
        let folder = still.path().to_path_buf();
        drop(still);
        assert!(!folder.exists() && wt.path().join("a.txt").exists());
        wt.remove().unwrap();
    }

    #[test]
    fn a_mark_shows_what_came_after_and_brings_the_copy_back() {
        let (repo, parent) = (repo_with(&[("a.txt", b"one\n"), (".gitignore", b"cache/\n")]), TempDir::new());
        let wt = worktree_of(&repo, &parent);
        let file = |name: &str| wt.path().join(name);
        std::fs::write(file("a.txt"), "one\ntwo\n").unwrap();
        std::fs::write(file("new.txt"), "x\n").unwrap();
        let mark = wt.mark().unwrap();
        assert!(wt.since(&mark).unwrap().is_empty());

        // The tests run: they change, delete and leave files.
        std::fs::write(file("a.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::remove_file(file("new.txt")).unwrap();
        std::fs::create_dir_all(file("out/deep")).unwrap();
        std::fs::write(file("out/deep/report.log"), "left by the tests\n").unwrap();
        std::fs::create_dir(file("cache")).unwrap();
        std::fs::write(file("cache/built"), "x").unwrap();
        let later = wt.since(&mark).unwrap();
        assert!(later.contains("+three") && later.contains("report.log") && !later.contains("+two"), "{later}");
        wt.rewind(&mark).unwrap();
        assert_eq!(std::fs::read_to_string(file("a.txt")).unwrap(), "one\ntwo\n");
        assert!(file("new.txt").exists() && !file("out").exists() && file("cache/built").exists());
        assert!(wt.since(&mark).unwrap().is_empty());

        // Back to the start, and to the work again.
        wt.rewind(&wt.start()).unwrap();
        assert!(std::fs::read_to_string(file("a.txt")).unwrap() == "one\n" && !file("new.txt").exists());
        wt.rewind(&mark).unwrap();
        let work = wt.snapshot().unwrap().text();
        assert!(work.contains("+two") && work.contains("new.txt") && !work.contains("three"), "{work}");
        wt.remove().unwrap();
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
    fn the_copy_starts_from_the_project_as_it_is() {
        let repo = repo_with(&[("a.txt", b"a\n"), ("b.txt", b"b\n")]);
        std::fs::write(repo.0.join("a.txt"), "a, edited\n").unwrap();
        std::fs::remove_file(repo.0.join("b.txt")).unwrap();
        std::fs::create_dir(repo.0.join("raw")).unwrap();
        std::fs::write(repo.0.join("raw/note.md"), "new\n").unwrap();
        std::fs::write(repo.0.join(".env"), "TOKEN=x\n").unwrap();
        let parent = TempDir::new();
        let (wt, carried) = Worktree::create(&repo.0, &parent.0, "c", &|p: &str| p != ".env").unwrap();
        assert_eq!(carried.paths, ["a.txt", "b.txt", "raw/note.md"]);
        assert_eq!(carried.left, [".env"]);
        assert_eq!(std::fs::read_to_string(wt.path().join("a.txt")).unwrap(), "a, edited\n");
        assert!(!wt.path().join("b.txt").exists() && !wt.path().join(".env").exists());
        assert!(wt.changed().is_empty(), "the carried state is the starting point, not work");
        assert!(wt.snapshot().unwrap().is_empty());

        std::fs::write(wt.path().join("raw/note.md"), "new\nmore\n").unwrap();
        let snap = wt.snapshot().unwrap();
        wt.apply(&snap).unwrap();
        assert_eq!(std::fs::read_to_string(repo.0.join("raw/note.md")).unwrap(), "new\nmore\n");
        assert_eq!(std::fs::read_to_string(repo.0.join("a.txt")).unwrap(), "a, edited\n", "the user's edit stays");
        assert!(plain_git(&repo.0, &["log", "--oneline"]).lines().count() == 1, "no commit in the project");
        wt.remove().unwrap();
    }

    #[test]
    fn a_moved_file_travels_as_a_rename_whatever_its_size() {
        let repo = repo_with(&[("README.md", b"r\n")]);
        std::fs::create_dir(repo.0.join("raw")).unwrap();
        let mut seed = 7u64;
        let big: Vec<u8> = (0..MAX_PATCH + (1 << 20))
            .map(|_| {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                (seed >> 56) as u8
            })
            .collect();
        std::fs::write(repo.0.join("raw/book.pdf"), &big).unwrap();
        let parent = TempDir::new();
        let (wt, _) = Worktree::create(&repo.0, &parent.0, "m", &|_| true).unwrap();
        std::fs::create_dir(wt.path().join("output")).unwrap();
        std::fs::rename(wt.path().join("raw/book.pdf"), wt.path().join("output/book_COMPILED.pdf")).unwrap();
        let snap = wt.snapshot().unwrap();
        assert_eq!(snap.files.len(), 1);
        let f = &snap.files[0];
        assert_eq!(
            (f.status, f.path.as_str(), f.from.as_deref()),
            ('R', "output/book_COMPILED.pdf", Some("raw/book.pdf"))
        );
        assert!(snap.patch.len() < 1024, "a rename carries no content: {} bytes", snap.patch.len());
        wt.apply(&snap).unwrap();
        assert!(!repo.0.join("raw/book.pdf").exists());
        assert_eq!(std::fs::read(repo.0.join("output/book_COMPILED.pdf")).unwrap(), big);
        wt.remove().unwrap();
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
        assert!(Worktree::create(&empty.0, &parent.0, "x", &|_| true).unwrap_err().contains("commit"));
        let outside = TempDir::new();
        assert!(Worktree::create(&outside.0, &parent.0, "x", &|_| true).is_err());
    }
}
