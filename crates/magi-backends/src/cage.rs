//! A cage for the CLIs that do not contain themselves (bubblewrap): the whole
//! disk is read-only except the folders named here, and the usual places for
//! keys and credentials are empty. It is the kernel that enforces it, not the
//! model: whatever a file or a prompt talks it into, the writes fail.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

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

/// Runs `command` with `sh -c` in `folder`, caged and without network: only `folder`
/// (except the `frozen` files) and a private temporary folder can change. For a local
/// model that has no sandbox of its own.
pub fn run_in(
    folder: &Path,
    frozen: &[PathBuf],
    command: &str,
    timeout: std::time::Duration,
    cancel: Option<&std::sync::atomic::AtomicBool>,
) -> anyhow::Result<crate::process::Output> {
    use crate::process::{Job, PrivateDir, run};
    let tmp = PrivateDir::new()?;
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let writable = [folder.to_path_buf(), tmp.path().to_path_buf()];
    let mut argv = wrap(vec!["sh".into(), "-c".into(), command.into()], home.as_deref(), &writable, frozen);
    argv.insert(1, "--unshare-net".into());
    // Leftovers of running (Python's bytecode) would end up in the diff as if written.
    let job = Job::new(&argv, folder, timeout)
        .env("TMPDIR", tmp.path().display().to_string())
        .env("PYTHONDONTWRITEBYTECODE", "1")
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
        let o = run_in(folder.path(), &[folder.file("keep")], &script, Duration::from_secs(20), None).unwrap();
        assert!(!o.ok, "the writes outside fail");
        assert_eq!(std::fs::read_to_string(folder.file("made.txt")).unwrap(), "hi\n");
        assert!(!outside.file("escaped.txt").exists());
        assert_eq!(std::fs::read_to_string(folder.file("keep")).unwrap(), "x", "frozen stays as it was");
        let net = run_in(
            folder.path(),
            &[],
            "tail -n +3 /proc/net/dev | cut -d: -f1 | tr -d ' '",
            Duration::from_secs(20),
            None,
        )
        .unwrap();
        assert_eq!(net.stdout.trim(), "lo", "no network inside: only the loopback");
    }
}
