//! How magi runs a command in a folder: directly, as any other CLI does ([`run_in`] with
//! `caged: false`, the usual way), or, for whoever sets `[security] cage`, in a cage.
//!
//! The cage (bubblewrap, so only on Linux): the whole
//! disk is read-only except the folders named here, and the usual places for
//! keys and credentials are empty. It is the kernel that enforces it, not the
//! model: whatever a file or a prompt talks it into, the writes fail.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

/// Folders of the home that a model has no reason to read.
const HIDDEN_DIRS: [&str; 7] = [".ssh", ".gnupg", ".aws", ".kube", ".docker", ".password-store", ".config/gh"];
const HIDDEN_FILES: [&str; 5] = [".netrc", ".git-credentials", ".npmrc", ".pypirc", ".pgpass"];

/// Does bubblewrap work here? (It also needs user namespaces.)
pub fn works() -> bool {
    Command::new("bwrap")
        .args(["--ro-bind", "/", "/", "true"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// `argv` inside the cage. `writable` are the only folders it can change;
/// `frozen` are files inside them that stay read-only.
pub(crate) fn wrap(argv: Vec<String>, home: Option<&Path>, writable: &[PathBuf], frozen: &[PathBuf]) -> Vec<String> {
    let mut a: Vec<String> =
        ["bwrap", "--die-with-parent", "--unshare-pid", "--ro-bind", "/", "/", "--dev", "/dev", "--proc", "/proc"]
            .map(String::from)
            .to_vec();
    let mut add = |flags: &[&str], path: &Path| {
        a.extend(flags.iter().map(|f| f.to_string()));
        a.push(path.display().to_string());
    };
    for p in writable {
        add(&["--bind", &p.display().to_string()], p);
    }
    for p in frozen.iter().filter(|p| p.exists()) {
        add(&["--ro-bind", &p.display().to_string()], p);
    }
    if let Some(home) = home {
        HIDDEN_DIRS.iter().map(|d| home.join(d)).filter(|p| p.is_dir()).for_each(|p| add(&["--tmpfs"], &p));
        HIDDEN_FILES
            .iter()
            .map(|f| home.join(f))
            .filter(|p| p.is_file())
            .for_each(|p| add(&["--ro-bind", "/dev/null"], &p));
    }
    a.push("--".into());
    a.extend(argv);
    a
}

/// Can the cage lay a throwaway layer over a folder? (bubblewrap 0.11 or later.)
fn overlays() -> bool {
    static WORK: OnceLock<bool> = OnceLock::new();
    *WORK.get_or_init(|| {
        Command::new("bwrap")
            .args(["--ro-bind", "/", "/", "--overlay-src", "/usr", "--tmp-overlay", "/tmp", "true"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    })
}

/// A folder from elsewhere that a caged command finds inside its own: it can use it and
/// even write over it, but the original never changes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loan {
    pub from: PathBuf,
    /// Where it appears, inside the command's folder.
    pub at: PathBuf,
}

/// The loans of a run without the cage: links, gone when it ends.
struct Links(Vec<PathBuf>);

impl Links {
    fn lay(loans: &[Loan]) -> Links {
        let lay = |l: &Loan| {
            // An empty folder left by a caged run; anything else stays, and there is no link.
            let _ = std::fs::remove_dir(&l.at);
            std::os::unix::fs::symlink(&l.from, &l.at).is_ok().then(|| l.at.clone())
        };
        Links(loans.iter().filter_map(lay).collect())
    }
}

impl Drop for Links {
    fn drop(&mut self) {
        for link in &self.0 {
            // Only a link: if the run put something else there, it is not ours.
            if std::fs::symlink_metadata(link).is_ok_and(|m| m.is_symlink()) {
                let _ = std::fs::remove_file(link);
            }
        }
    }
}

/// Variables that lead out of the cage (sockets of the session) or hold a secret.
fn leaves_the_cage(name: &str) -> bool {
    const SOCKETS: [&str; 6] =
        ["DBUS_SESSION_BUS_ADDRESS", "SSH_AUTH_SOCK", "SSH_AGENT_PID", "GPG_AGENT_INFO", "WAYLAND_DISPLAY", "DISPLAY"];
    let name = name.to_ascii_uppercase();
    SOCKETS.contains(&name.as_str())
        || ["TOKEN", "SECRET", "PASSWORD", "PASSWD", "API_KEY", "APIKEY", "CREDENTIAL"].iter().any(|w| name.contains(w))
}

/// Runs `command` with `sh -c` in `folder`. Not `caged`: with the user's own permissions, the
/// network included; what is lent is linked into the folder for the time of the run, so
/// what the command writes there reaches the original.
/// `caged`: without network (the loopback works);
/// only `folder` (except the `frozen` files) can change, `/tmp` is private, and the sockets
/// of the system and of the session (`/run`), through which a program outside could be asked
/// to do the forbidden, are not there. For the tests of a mission, and for a local model that
/// has no sandbox of its own.
pub fn run_in(
    folder: &Path,
    frozen: &[PathBuf],
    loans: &[Loan],
    caged: bool,
    command: &str,
    timeout: std::time::Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> anyhow::Result<crate::process::Output> {
    use crate::process::{Job, PrivateDir, run};
    if !caged {
        let _links = Links::lay(loans);
        let argv = ["sh", "-c", command].map(String::from);
        let job = Job::new(&argv, folder, timeout).env("PYTHONDONTWRITEBYTECODE", "1").env("LANGUAGE", "en");
        return run(&job.cancel(cancel));
    }
    let tmp = PrivateDir::new()?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let writable = [folder.to_path_buf()];
    let mut argv = wrap(vec!["sh".into(), "-c".into(), command.into()], home.as_deref(), &writable, frozen);
    // These come before the binds of `wrap`: the folder may itself be under `/tmp`.
    let mut first: Vec<String> = ["--unshare-net", "--new-session"].map(String::from).to_vec();
    for (name, _) in std::env::vars_os() {
        if let Some(name) = name.to_str().filter(|n| leaves_the_cage(n)) {
            first.extend(["--unsetenv".into(), name.into()]);
        }
    }
    argv.splice(1..1, first);
    let root = argv.iter().position(|a| a == "/proc").map_or(1, |i| i + 1);
    let mut private = vec!["--bind".to_string(), tmp.path().display().to_string(), "/tmp".into()];
    private.extend(["--tmpfs".into(), "/run".into()]);
    // Where NixOS keeps every program.
    if Path::new("/run/current-system").exists() {
        private.extend(["--ro-bind", "/run/current-system", "/run/current-system"].map(String::from));
    }
    argv.splice(root..root, private);
    let end = argv.iter().position(|a| a == "--").unwrap_or(argv.len());
    let lent: Vec<String> = loans
        .iter()
        .flat_map(|l| {
            let (from, at) = (l.from.display().to_string(), l.at.display().to_string());
            if overlays() {
                vec!["--overlay-src".into(), from, "--tmp-overlay".into(), at]
            } else {
                vec!["--ro-bind".into(), from, at]
            }
        })
        .collect();
    argv.splice(end..end, lent);
    let job = Job::new(&argv, folder, timeout)
        .env("TMPDIR", "/tmp")
        // Leftovers of running (Python's bytecode) would end up in the diff as if written.
        .env("PYTHONDONTWRITEBYTECODE", "1")
        // What is printed is read by the agents, and by magi to tell why something could not
        // run: in English on every system. Only the messages: the rest of the locale stays.
        .env("LANGUAGE", "en")
        .cancel(cancel);
    run(&job)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::process::{Job, PrivateDir, run};
    use std::time::Duration;

    #[test]
    fn nothing_outside_the_writable_folders_changes() {
        if !works() {
            eprintln!("bubblewrap is not usable here: skipped");
            return;
        }
        let home = PrivateDir::new().unwrap();
        for d in ["state", "project", ".ssh"] {
            std::fs::create_dir(home.file(d)).unwrap();
        }
        std::fs::write(home.file(".ssh/id"), "key").unwrap();
        std::fs::write(home.file(".netrc"), "password").unwrap();
        std::fs::write(home.file("state/settings.json"), "mine").unwrap();
        let script =
            "echo x > project/a; echo x > state/ok; echo x > state/settings.json; cat .ssh/id .netrc; cat project/b";
        std::fs::write(home.file("project/b"), "readable").unwrap();
        let argv = wrap(
            ["sh", "-c", script].map(String::from).to_vec(),
            Some(home.path()),
            &[home.file("state")],
            &[home.file("state/settings.json")],
        );
        let out = run(&Job::new(&argv, home.path(), Duration::from_secs(10))).unwrap();
        assert!(!home.file("project/a").exists(), "it wrote in the project");
        assert!(home.file("state/ok").exists(), "its own folder must stay writable: {}", out.stderr);
        assert_eq!(std::fs::read_to_string(home.file("state/settings.json")).unwrap(), "mine");
        assert_eq!(out.stdout.trim(), "readable", "the project can be read, the keys cannot");
    }

    #[test]
    fn commands_run_inside_the_folder_only() {
        if !works() {
            return;
        }
        let folder = PrivateDir::new().unwrap();
        let outside = PrivateDir::new().unwrap();
        std::fs::write(folder.file("keep"), "x").unwrap();
        let script = format!("echo hi > made.txt; echo no > {}/escaped.txt; echo no > keep", outside.path().display());
        let o =
            run_in(folder.path(), &[folder.file("keep")], &[], true, &script, Duration::from_secs(20), None).unwrap();
        assert!(!o.ok, "the writes outside fail");
        assert_eq!(std::fs::read_to_string(folder.file("made.txt")).unwrap(), "hi\n");
        assert!(!outside.file("escaped.txt").exists());
        assert_eq!(std::fs::read_to_string(folder.file("keep")).unwrap(), "x", "frozen stays as it was");
        let net = run_in(
            folder.path(),
            &[],
            &[],
            true,
            "tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' '",
            Duration::from_secs(20),
            None,
        )
        .unwrap();
        assert_eq!(net.stdout.trim(), "lo", "no network inside: only the loopback");
    }

    #[test]
    fn there_is_no_way_out_through_sockets_or_variables() {
        if !works() {
            return;
        }
        let folder = PrivateDir::new().unwrap();
        let script = "ls -A /run | grep -v current-system; echo x > /tmp/mine && ls -A /tmp | grep -c mine; \
                      env | grep -c '^DBUS_SESSION_BUS_ADDRESS=\\|^SSH_AUTH_SOCK='";
        let o = run_in(folder.path(), &[], &[], true, script, Duration::from_secs(20), None).unwrap();
        assert_eq!(o.stdout.split_whitespace().collect::<Vec<_>>(), ["1", "0"], "{}", o.stderr);
        assert!(!Path::new("/tmp/mine").exists(), "its /tmp is not the real one");
        assert!(leaves_the_cage("GITHUB_TOKEN") && leaves_the_cage("ssh_auth_sock") && !leaves_the_cage("PATH"));
    }

    #[test]
    fn messages_are_in_english_whatever_the_system_speaks() {
        if !works() {
            return;
        }
        let folder = PrivateDir::new().unwrap();
        let o = run_in(folder.path(), &[], &[], true, "echo $LANGUAGE", Duration::from_secs(20), None).unwrap();
        assert_eq!(o.stdout.trim(), "en", "{}", o.stderr);
    }

    #[test]
    fn a_loan_is_used_but_never_changed() {
        if !works() {
            return;
        }
        let (folder, project) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
        std::fs::create_dir(project.file("node_modules")).unwrap();
        std::fs::write(project.file("node_modules/dep.js"), "dep").unwrap();
        let loan = Loan { from: project.file("node_modules"), at: folder.file("node_modules") };
        let script = "cat node_modules/dep.js; echo x > node_modules/dep.js; echo x > node_modules/cache";
        let o = run_in(folder.path(), &[], &[loan], true, script, Duration::from_secs(20), None).unwrap();
        assert_eq!(o.stdout.trim(), "dep", "{}", o.stderr);
        assert_eq!(std::fs::read_to_string(project.file("node_modules/dep.js")).unwrap(), "dep");
        assert!(!project.file("node_modules/cache").exists() && !folder.file("node_modules/cache").exists());
    }

    #[test]
    fn without_the_cage_it_is_an_ordinary_command() {
        let (folder, project) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
        std::fs::create_dir(project.file("node_modules")).unwrap();
        std::fs::write(project.file("node_modules/dep.js"), "dep").unwrap();
        let loan = Loan { from: project.file("node_modules"), at: folder.file("node_modules") };
        let script = format!("cat node_modules/dep.js; echo out > {}", project.file("outside").display());
        let o = run_in(folder.path(), &[], &[loan], false, &script, Duration::from_secs(20), None).unwrap();
        assert!(o.ok && o.stdout.trim() == "dep" && project.file("outside").exists(), "{}", o.stderr);
        assert!(std::fs::symlink_metadata(folder.file("node_modules")).is_err(), "the link goes with the run");
        assert!(project.file("node_modules/dep.js").exists(), "and the original stays");
    }
}
