//! Starting the models' CLIs. Every call:
//! - receives no API keys (the CLIs stay on their subscription login);
//! - runs in its own process group, which is killed whole when time is up;
//! - has bounded output, so a CLI gone wild does not exhaust the memory;
//! - uses a private temporary folder (0700) created exclusively;
//! - can be stopped at any time (a key pressed by the user, leaving magi).

use anyhow::{Context, Result, anyhow, bail};
use magi_text::ids;
use std::io::{BufRead, Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// Beyond this amount the output is thrown away (the CLI keeps running).
pub const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

/// API keys that the CLIs would use instead of the account: magi never passes them on.
pub const API_KEY_VARS: [&str; 7] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_GENAI_API_KEY",
];

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub ok: bool,
    /// The exit code; `None` when a signal ended the program.
    pub code: Option<i32>,
}

/// A CLI to start: program and arguments, text for stdin, folder, time limit,
/// extra variables and a signal to stop it early.
pub struct Job<'a> {
    pub argv: &'a [String],
    pub stdin: Option<&'a str>,
    pub cwd: &'a Path,
    pub timeout: Duration,
    /// Extra environment variables (for example a private temporary folder).
    pub env: Vec<(&'static str, String)>,
    /// If it becomes true, the CLI is stopped with its whole process group.
    pub cancel: Option<&'a AtomicBool>,
}

impl<'a> Job<'a> {
    pub fn new(argv: &'a [String], cwd: &'a Path, timeout: Duration) -> Job<'a> {
        Job { argv, stdin: None, cwd, timeout, env: Vec::new(), cancel: None }
    }

    pub fn stdin(mut self, text: &'a str) -> Job<'a> {
        self.stdin = Some(text);
        self
    }

    pub fn env(mut self, key: &'static str, value: impl Into<String>) -> Job<'a> {
        self.env.push((key, value.into()));
        self
    }

    pub fn cancel(mut self, flag: Option<&'a AtomicBool>) -> Job<'a> {
        self.cancel = flag;
        self
    }
}

/// The command of a job, with the environment every CLI gets.
fn command(job: &Job) -> Result<Command> {
    let (prog, args) = job.argv.split_first().ok_or_else(|| anyhow!("empty command"))?;
    let mut cmd = Command::new(prog);
    for var in API_KEY_VARS {
        cmd.env_remove(var);
    }
    cmd.args(args)
        .current_dir(job.cwd)
        // The CLIs must not believe they are nested in the session that started magi.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .env("NO_COLOR", "1")
        .envs(job.env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(if job.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    Ok(cmd)
}

pub fn run(job: &Job) -> Result<Output> {
    let mut cmd = command(job)?;
    let prog = &job.argv[0];
    let mut child = cmd.spawn().with_context(|| format!("starting {prog}"))?;
    let group = child.id();

    if let (Some(text), Some(mut pipe)) = (job.stdin, child.stdin.take()) {
        let text = text.to_string();
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let out = child.stdout.take().map(capped_reader);
    let err = child.stderr.take().map(capped_reader);

    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        let cancelled = job.cancel.is_some_and(|c| c.load(Ordering::Relaxed));
        if cancelled || start.elapsed() > job.timeout {
            kill_group(group);
            let _ = child.kill();
            let _ = child.wait();
            if cancelled {
                bail!("{prog}: interrupted");
            }
            bail!("{prog}: no reply within {} s", job.timeout.as_secs());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Children left behind with the pipes open would block the reading.
    kill_group(group);
    let join = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(Output { stdout: join(out), stderr: join(err), ok: status.success(), code: status.code() })
}

/// For a CLI that works as a server and leaves when its input ends (`codex app-server`):
/// sends the job's text, keeps the input open and waits for the first line that `found`
/// recognises; then the whole group is stopped. `None` if no such line arrives in time.
pub fn first_line(job: &Job, found: impl Fn(&str) -> bool) -> Result<Option<String>> {
    let mut cmd = command(job)?;
    let mut child = cmd.stderr(Stdio::null()).spawn().with_context(|| format!("starting {}", job.argv[0]))?;
    let mut input = child.stdin.take();
    if let (Some(text), Some(pipe)) = (job.stdin, input.as_mut()) {
        // A few short lines: they fit in the pipe, the write cannot block.
        let _ = pipe.write_all(text.as_bytes()).and_then(|()| pipe.flush());
    }
    let (tx, rx) = std::sync::mpsc::channel();
    if let Some(out) = child.stdout.take() {
        std::thread::spawn(move || {
            let lines = std::io::BufReader::new(out.take(MAX_OUTPUT)).lines();
            lines.map_while(|l| l.ok()).take_while(|l| tx.send(l.clone()).is_ok()).for_each(drop);
        });
    }
    let end = Instant::now() + job.timeout;
    let line = loop {
        if job.cancel.is_some_and(|c| c.load(Ordering::Relaxed)) || Instant::now() >= end {
            break None;
        }
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(line) if found(&line) => break Some(line),
            Ok(_) | Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break None,
        }
    };
    drop(input);
    kill_group(child.id());
    let _ = child.kill();
    let _ = child.wait();
    Ok(line)
}

fn capped_reader<R: Read + Send + 'static>(pipe: R) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = pipe.take(MAX_OUTPUT);
        let _ = limited.read_to_end(&mut buf);
        // The rest is consumed and thrown away, so the CLI does not block on a full pipe.
        let _ = std::io::copy(&mut limited.into_inner(), &mut std::io::sink());
        String::from_utf8_lossy(&buf).into_owned()
    })
}

/// Kills the whole process group (the CLI and everything it started).
pub fn kill_group(group: u32) {
    let _ = Command::new("kill")
        .args(["-s", "KILL", "--", &format!("-{group}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// A private temporary folder: created exclusively (a symbolic link prepared by
/// someone else makes the creation fail), mode 0700, deleted at the end.
pub struct PrivateDir {
    path: PathBuf,
}

impl PrivateDir {
    pub fn new() -> Result<PrivateDir> {
        for _ in 0..8 {
            let path = std::env::temp_dir().join(format!("magi-{}", ids::random_hex()));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(PrivateDir { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("private temporary folder"),
            }
        }
        bail!("cannot create a private temporary folder")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }

    /// The `TMPDIR` of a CLI: what it writes there to try things goes away with the call.
    pub fn tmp(&self) -> Result<PathBuf> {
        let tmp = self.file("tmp");
        std::fs::DirBuilder::new().mode(0o700).create(&tmp).context("private temporary folder")?;
        Ok(tmp)
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sh(script: &str) -> Vec<String> {
        vec!["sh".into(), "-c".into(), script.into()]
    }

    #[test]
    #[allow(unsafe_code)] // the workspace's only exception: it simulates keys in the environment
    fn api_keys_never_reach_the_clis() {
        // SAFETY: the variables are only added; no other test reads them.
        unsafe {
            std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-test");
            std::env::set_var("OPENAI_API_KEY", "sk-test");
            std::env::set_var("GEMINI_API_KEY", "test");
        }
        let script = "echo ${ANTHROPIC_API_KEY:-none}${OPENAI_API_KEY}${GEMINI_API_KEY}";
        let out = run(&Job::new(&sh(script), Path::new("/"), Duration::from_secs(5))).unwrap();
        assert_eq!(out.stdout.trim(), "none");
    }

    #[test]
    fn timeout_kills_the_whole_group() {
        let dir = PrivateDir::new().unwrap();
        let marker = dir.file("alive");
        // A grandchild that would survive killing only the child.
        let script = format!("(sleep 2; touch {}) & sleep 30", marker.display());
        let start = Instant::now();
        assert!(run(&Job::new(&sh(&script), dir.path(), Duration::from_millis(300))).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!marker.exists(), "the grandchild process survived");
    }

    #[test]
    fn cancel_stops_the_whole_group() {
        let dir = PrivateDir::new().unwrap();
        let marker = dir.file("alive");
        let argv = sh(&format!("(sleep 2; touch {}) & sleep 30", marker.display()));
        let flag = AtomicBool::new(false);
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                flag.store(true, Ordering::Relaxed);
            });
            let err = run(&Job::new(&argv, dir.path(), Duration::from_secs(30)).cancel(Some(&flag))).unwrap_err();
            assert!(err.to_string().contains("interrupted"));
        });
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!marker.exists(), "the grandchild process survived");
    }

    #[test]
    fn a_server_is_heard_with_its_input_open_and_then_stopped() {
        // It answers only while its input is open, like `codex app-server`.
        let argv = sh("read q; echo noise; echo \"answer to $q\"; sleep 30");
        let job = Job::new(&argv, Path::new("/"), Duration::from_secs(10)).stdin("7\n");
        let start = Instant::now();
        assert_eq!(first_line(&job, |l| l.starts_with("answer")).unwrap().as_deref(), Some("answer to 7"));
        assert!(start.elapsed() < Duration::from_secs(5), "it does not wait for the server to leave");
        let silent = Job::new(&argv, Path::new("/"), Duration::from_millis(300)).stdin("7\n");
        assert!(first_line(&silent, |l| l == "never").unwrap().is_none());
        let gone = sh("echo bye");
        assert!(first_line(&Job::new(&gone, Path::new("/"), Duration::from_secs(5)), |_| false).unwrap().is_none());
    }

    #[test]
    fn extra_variables_reach_the_cli() {
        let argv = sh("echo $TMPDIR");
        let out = run(&Job::new(&argv, Path::new("/"), Duration::from_secs(5)).env("TMPDIR", "/private")).unwrap();
        assert_eq!(out.stdout.trim(), "/private");
    }

    #[test]
    fn output_is_capped() {
        let argv = sh("head -c 20000000 /dev/zero | tr '\\0' a");
        let out = run(&Job::new(&argv, Path::new("/"), Duration::from_secs(20))).unwrap();
        assert_eq!(out.stdout.len() as u64, MAX_OUTPUT);
        assert!(out.ok);
    }

    #[test]
    fn private_dir_is_private_and_temporary() {
        let dir = PrivateDir::new().unwrap();
        let path = dir.path().to_path_buf();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        drop(dir);
        assert!(!path.exists());
    }
}
