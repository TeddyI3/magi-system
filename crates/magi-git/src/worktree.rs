//! Le copie di lavoro separate (git worktree) in cui scrive una missione.
//!
//! La copia nasce all'ultimo commit, fuori dal progetto. Subito dopo la
//! creazione magi legge dove sta la sua cartella git; da lì in poi non si fida
//! più del file `.git` della copia (chi ci scrive potrebbe cambiarlo): ogni
//! comando indica in modo esplicito la cartella git e quella di lavoro.
//! Il lavoro entra nel progetto solo come modifiche ai file, senza commit, e
//! solo se la patch si applica tutta.

use super::{command, error, finish, run};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Oltre questa dimensione la patch non viene letta né applicata.
pub const MAX_PATCH: u64 = 16 * 1024 * 1024;

/// Ogni diff: dall'indice della copia, niente rinomine indovinate, niente programmi esterni.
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
    /// `None` per i file binari.
    pub added: Option<u32>,
    pub removed: Option<u32>,
    /// `A` nuovo, `M` modificato, `D` cancellato, `T` cambio di tipo.
    pub status: char,
    /// Dopo la modifica il file è un collegamento simbolico.
    pub symlink: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub files: Vec<FileStat>,
    /// La patch completa rispetto al commit di partenza, binari compresi.
    /// Byte esatti: i file non UTF-8 devono arrivare al progetto come sono.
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

    /// La patch come testo (per leggerla), con i byte non validi sostituiti.
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.patch).into_owned()
    }
}

impl Worktree {
    /// Una copia del repository che contiene `cwd`, all'ultimo commit, in `parent/<name>`.
    /// `parent` viene creata con permessi 0700 se non c'è.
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
        // Il file .git della copia l'ha appena scritto git: è l'unica volta che lo si legge.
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

    /// La cartella della copia.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// La cartella principale del progetto.
    pub fn repo(&self) -> &Path {
        &self.repo
    }

    /// Il commit da cui è partita la copia.
    pub fn base(&self) -> &str {
        &self.base
    }

    /// git sulla copia, con la cartella git e quella di lavoro esplicite.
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

    /// I file cambiati finora, per mostrare l'avanzamento. Non tocca l'indice.
    pub fn changed(&self) -> Vec<String> {
        self.git_run(&["status", "--porcelain=v1", "-z", "--untracked-files=all", "--no-renames"])
            .map(|out| parse_porcelain(&out))
            .unwrap_or_default()
    }

    /// Registra nell'indice della copia tutto ciò che contiene (file nuovi
    /// compresi, ignorati esclusi) e restituisce il diff dal commit di partenza.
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

    /// Applica il lavoro al progetto: solo i file, senza commit e senza toccare
    /// l'indice. Prima controlla che la patch si applichi tutta: se no, non cambia niente.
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

    /// Toglie la copia e la sua registrazione nel repository.
    pub fn remove(self) -> Result<(), String> {
        remove_registered(&self.repo, &self.path)
    }

    /// Lascia la copia dov'è, per guardarla a mano; restituisce la sua cartella.
    pub fn keep(self) -> PathBuf {
        self.path
    }
}

fn remove_registered(repo: &Path, path: &Path) -> Result<(), String> {
    let mut c = command(repo);
    c.args(["worktree", "remove", "--force", "--force"]).arg(path);
    // Se git non ci riesce (cartella già sparita o danneggiata), si toglie a mano.
    let _ = finish(c);
    if path.exists() {
        let _ = std::fs::remove_dir_all(path);
    }
    let _ = run(repo, &["worktree", "prune"]);
    if path.exists() { Err(format!("{} could not be removed", path.display())) } else { Ok(()) }
}

/// `XY percorso\0` per ogni voce di `git status --porcelain=v1 -z`.
fn parse_porcelain(out: &str) -> Vec<String> {
    let mut paths: Vec<String> = out.split('\0').filter(|e| e.len() > 3).map(|e| e[3..].to_string()).collect();
    paths.sort();
    paths.dedup();
    paths
}

/// Unisce `--raw -z` (stato e modo di ogni file) e `--numstat -z` (righe).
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
        Worktree::create(&repo.0, &parent.0.join("missions"), "prova").unwrap()
    }

    #[test]
    fn a_mission_copy_from_start_to_finish() {
        let repo = repo_with(&[("README.md", b"a\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        assert!(wt.path().starts_with(&parent.0) && wt.path().join("README.md").exists());

        std::fs::write(wt.path().join("README.md"), "a\nb\n").unwrap();
        std::fs::create_dir(wt.path().join("src")).unwrap();
        std::fs::write(wt.path().join("src/nuovo.txt"), "x\n").unwrap();
        assert_eq!(wt.changed(), ["README.md", "src/nuovo.txt"]);

        let snap = wt.snapshot().unwrap();
        let by_path = |p: &str| snap.files.iter().find(|f| f.path == p).cloned().unwrap();
        assert_eq!(by_path("README.md").status, 'M');
        assert_eq!((by_path("src/nuovo.txt").status, by_path("src/nuovo.txt").added), ('A', Some(1)));
        assert_eq!((snap.added(), snap.removed()), (2, 0));

        wt.apply(&snap).unwrap();
        assert_eq!(std::fs::read_to_string(repo.0.join("README.md")).unwrap(), "a\nb\n");
        assert_eq!(std::fs::read_to_string(repo.0.join("src/nuovo.txt")).unwrap(), "x\n");
        assert!(plain_git(&repo.0, &["diff", "--cached"]).is_empty(), "niente nell'indice del progetto");
        assert!(plain_git(&repo.0, &["log", "--oneline"]).lines().count() == 1, "nessun commit");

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
        std::fs::write(wt.path().join(".git"), "gitdir: /nessun/posto\n").unwrap();
        std::fs::write(wt.path().join("b.txt"), "b\n").unwrap();
        let snap = wt.snapshot().unwrap();
        assert_eq!(snap.files.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(), ["b.txt"]);
        wt.remove().unwrap();
    }

    #[test]
    fn hooks_never_run() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let parent = TempDir::new();
        let marker = parent.0.join("hook-eseguito");
        let hook = repo.0.join(".git/hooks/post-checkout");
        std::fs::write(&hook, format!("#!/bin/sh\ntouch '{}'\n", marker.display())).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
        // Con git normale l'hook parte davvero: il caso è valido.
        plain_git(&repo.0, &["worktree", "add", "-q", "--detach", parent.0.join("normale").to_str().unwrap()]);
        assert!(marker.exists(), "l'hook di prova non è eseguibile");
        std::fs::remove_file(&marker).unwrap();

        let wt = worktree_of(&repo, &parent);
        assert!(!marker.exists(), "magi ha eseguito un hook del repository");
        wt.remove().unwrap();
    }

    #[test]
    fn apply_is_all_or_nothing() {
        let repo = repo_with(&[("a.txt", b"1\n2\n3\n"), ("b.txt", b"x\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        std::fs::write(wt.path().join("a.txt"), "1\ndue\n3\n").unwrap();
        std::fs::write(wt.path().join("b.txt"), "y\n").unwrap();
        let snap = wt.snapshot().unwrap();
        // Nel frattempo l'utente ha cambiato la stessa riga.
        std::fs::write(repo.0.join("a.txt"), "1\nDUE\n3\n").unwrap();
        assert!(wt.apply(&snap).is_err());
        assert_eq!(std::fs::read_to_string(repo.0.join("b.txt")).unwrap(), "x\n", "nessun file a metà");
        wt.remove().unwrap();
    }

    #[test]
    fn bytes_symlinks_and_binaries_survive() {
        let repo = repo_with(&[("a.txt", b"a\n")]);
        let parent = TempDir::new();
        let wt = worktree_of(&repo, &parent);
        let latin1: &[u8] = b"caff\xe8\n";
        let binary: &[u8] = &[0, 159, 146, 150, 0, 1];
        std::fs::write(wt.path().join("latino.txt"), latin1).unwrap();
        std::fs::write(wt.path().join("dati.bin"), binary).unwrap();
        std::os::unix::fs::symlink("/etc/passwd", wt.path().join("collegamento")).unwrap();
        let snap = wt.snapshot().unwrap();
        let get = |p: &str| snap.files.iter().find(|f| f.path == p).cloned().unwrap();
        assert!(get("collegamento").symlink);
        assert_eq!(get("dati.bin").added, None, "binary");
        wt.apply(&snap).unwrap();
        assert_eq!(std::fs::read(repo.0.join("latino.txt")).unwrap(), latin1);
        assert_eq!(std::fs::read(repo.0.join("dati.bin")).unwrap(), binary);
        assert!(std::fs::symlink_metadata(repo.0.join("collegamento")).unwrap().file_type().is_symlink());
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
