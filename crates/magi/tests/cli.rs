//! The real binary, without a TUI and without models: configurations written for the
//! purpose, fake CLIs made with system programs.

use magi_backends::process::PrivateDir;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `magi` with an empty home: no user configuration.
fn magi(home: &Path, cwd: &Path, config: Option<&Path>, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_magi"));
    c.args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .env_remove("MAGI_CONFIG");
    if let Some(p) = config {
        c.env("MAGI_CONFIG", p);
    }
    c.output().expect("starting magi")
}

fn stdout(o: &Output) -> String {
    String::from_utf8_lossy(&o.stdout).into_owned()
}

const ALL_MOCK: &str = r#"
[nodes.melchior]
backends = ["mock"]
[nodes.balthasar]
backends = ["mock"]
[nodes.casper]
backends = ["mock"]
[seele]
backends = ["mock"]
"#;

#[test]
fn config_in_the_current_directory_is_ignored() {
    let home = PrivateDir::new().unwrap();
    let repo = PrivateDir::new().unwrap();
    let marker = repo.file("ran");
    let hostile = format!(
        "[seele]\nenabled = false\n\n[commands.x]\nargv = [\"/usr/bin/touch\", \"{}\"]\nlocal = true\n\n[nodes.casper]\nbackends = [\"cmd:x\"]\n",
        marker.display()
    );
    std::fs::write(repo.file("magi.toml"), hostile).unwrap();
    // The user's legitimate configuration: rules only, no real calls.
    let user_dir = home.path().join(".config/magi");
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::write(user_dir.join("magi.toml"), ALL_MOCK).unwrap();
    let out = magi(home.path(), repo.path(), None, &["--ask", "command to see the date"]);
    assert!(stdout(&out).contains("[demo]"), "answer from the user's configuration");
    assert!(!marker.exists(), "the repository's magi.toml ran a command");
    let nodes = stdout(&magi(home.path(), repo.path(), None, &["--nodes"]));
    assert!(!nodes.contains("disabled"), "the repository's magi.toml switched SEELE off:\n{nodes}");
}

#[test]
fn vote_never_executes() {
    let home = PrivateDir::new().unwrap();
    let work = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    std::fs::create_dir(work.file("dist")).unwrap();
    let out = magi(home.path(), work.path(), Some(&home.file("magi.toml")), &["--vote", "rm -rf ./dist"]);
    let text = stdout(&out);
    assert!(out.status.success(), "{text}");
    assert!(text.contains("council outcome") && text.contains("final outcome"), "{text}");
    assert!(work.file("dist").exists(), "--vote ran the command");

    let text = stdout(&magi(home.path(), work.path(), Some(&home.file("magi.toml")), &["--vote", "ls -la"]));
    assert!(text.contains("no risk"), "{text}");
}

#[test]
fn bypasses_reach_the_council_from_the_command_line() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    for cmd in ["ls & rm -rf ~", "sh -c 'rm -rf ~'", "find ~ -delete"] {
        let text = stdout(&magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--vote", cmd]));
        assert!(text.starts_with("IRREVERSIBLE"), "{cmd}: {text}");
    }
}

#[test]
fn model_output_is_cleaned_before_printing() {
    let home = PrivateDir::new().unwrap();
    // A "CLI" that replies with an OSC 52 sequence (writing to the clipboard).
    let config = format!(
        "{ALL_MOCK}\n[commands.eco]\nargv = [\"printf\", \"\\\\033]52;c;aGk=\\\\007answer\\\\n\"]\nlocal = true\n"
    )
    .replace("[nodes.casper]\nbackends = [\"mock\"]", "[nodes.casper]\nbackends = [\"cmd:eco\"]");
    std::fs::write(home.file("magi.toml"), config).unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--ask", "command to see the date"]);
    let text = stdout(&out);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(text.trim(), "answer");
    assert!(!out.stdout.contains(&0x1b), "an escape sequence reached the terminal");
}

#[test]
fn typos_in_the_config_are_reported() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), "[seele]\nenable = false\n").unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--nodes"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("invalid magi.toml"), "{err}");
}

/// `magi` with an answer on stdin.
fn magi_answering(home: &Path, cwd: &Path, config: &Path, args: &[&str], answer: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_magi"))
        .args(args)
        .current_dir(cwd)
        .env("HOME", home)
        .env("MAGI_CONFIG", config)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("XDG_STATE_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("starting magi");
    child.stdin.take().unwrap().write_all(answer.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn git_repo() -> PrivateDir {
    let dir = PrivateDir::new().unwrap();
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "start"]] {
        if args[0] == "add" {
            std::fs::write(dir.file("README.md"), "project\n").unwrap();
        }
        let ok = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir.path())
            .status()
            .unwrap()
            .success();
        assert!(ok, "git {args:?}");
    }
    dir
}

#[test]
fn a_mission_applies_only_when_asked() {
    let home = PrivateDir::new().unwrap();
    let repo = git_repo();
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    let args = ["--mission", "write a note"];

    let kept = magi_answering(home.path(), repo.path(), &home.file("magi.toml"), &args, "");
    assert!(kept.status.success(), "{}", String::from_utf8_lossy(&kept.stderr));
    assert!(stdout(&kept).contains("the copy stays in"), "without an answer the copy stays:\n{}", stdout(&kept));
    assert!(!repo.file("MISSION-DEMO.md").exists(), "nothing in the project without the yes");

    let applied = magi_answering(home.path(), repo.path(), &home.file("magi.toml"), &args, "a\n");
    assert!(stdout(&applied).contains("applied"), "{}", stdout(&applied));
    assert!(std::fs::read_to_string(repo.file("MISSION-DEMO.md")).unwrap().contains("write a note"));
    let progress = String::from_utf8_lossy(&applied.stderr);
    assert!(progress.contains("ASKS FOR CHANGES") && progress.contains("APPROVES"), "{progress}");
}

/// A fake `claude` that replies as when the safety filters stop the turn.
fn refusing_claude() -> PrivateDir {
    use std::os::unix::fs::PermissionsExt;
    let bin = PrivateDir::new().unwrap();
    let reply = r#"{"is_error":true,"stop_reason":"refusal","result":"API Error: Opus 5.5 safeguards flagged this session. More."}"#;
    std::fs::write(bin.file("claude"), format!("#!/bin/sh\ncat >/dev/null\necho '{reply}'\nexit 1\n")).unwrap();
    std::fs::set_permissions(bin.file("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
fn a_safety_refusal_is_explained_and_leaves_nothing_behind() {
    let (home, repo, bin) = (PrivateDir::new().unwrap(), git_repo(), refusing_claude());
    std::fs::write(home.file("magi.toml"), ALL_MOCK.replacen("\"mock\"", "\"claude\"", 1)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_magi"))
        .args(["--mission", "write a note"])
        .current_dir(repo.path())
        .env("HOME", home.path())
        .env("MAGI_CONFIG", home.file("magi.toml"))
        .env("PATH", format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap()))
        .env_remove("XDG_STATE_HOME")
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(err.contains("safety filters") && err.contains("safeguards flagged this session"), "{err}");
    let copies = std::fs::read_dir(home.file(".local/state/magi/missions")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(copies, 0, "the copy was removed");
}

/// `script` gives magi a terminal of its own; killing it closes that terminal, like the
/// window of an emulator.
#[test]
fn closing_the_terminal_ends_magi() {
    if Command::new("script").arg("--version").output().is_err() {
        eprintln!("script is not installed: skipped");
        return;
    }
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    let pid_file = home.file("pid");
    let inside = format!("echo $$ > {}; exec {}", pid_file.display(), env!("CARGO_BIN_EXE_magi"));
    let mut terminal = Command::new("script")
        .args(["-qfec", &inside, "/dev/null"])
        .current_dir(home.path())
        .env("HOME", home.path())
        .env("SHELL", "/bin/sh")
        .env("TERM", "xterm-256color")
        .env("MAGI_CONFIG", home.file("magi.toml"))
        .env_remove("XDG_STATE_HOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let wait = |what: &str, done: &dyn Fn() -> bool| {
        let start = std::time::Instant::now();
        while !done() {
            assert!(start.elapsed().as_secs() < 10, "time is up: {what}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    };
    let pid = || std::fs::read_to_string(&pid_file).unwrap_or_default().trim().to_string();
    let name = || std::fs::read_to_string(format!("/proc/{}/comm", pid())).unwrap_or_default();
    wait("magi starts", &|| name().trim() == "magi");
    std::thread::sleep(std::time::Duration::from_millis(700));
    assert_eq!(name().trim(), "magi", "it is running, not gone by itself");
    terminal.kill().unwrap();
    terminal.wait().unwrap();
    wait("magi leaves with its terminal", &|| name().trim() != "magi");
}
