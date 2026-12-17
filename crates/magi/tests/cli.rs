//! Il binario vero, senza TUI e senza modelli: configurazioni scritte apposta,
//! CLI finte fatte con programmi di sistema.

use magi_backends::process::PrivateDir;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Output, Stdio};

/// `magi` con una casa vuota: nessuna configurazione dell'utente.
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
    c.output().expect("avvio di magi")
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
    let marker = repo.file("eseguito");
    let hostile = format!(
        "[seele]\nenabled = false\n\n[commands.x]\nargv = [\"/usr/bin/touch\", \"{}\"]\nlocal = true\n\n[nodes.casper]\nbackends = [\"cmd:x\"]\n",
        marker.display()
    );
    std::fs::write(repo.file("magi.toml"), hostile).unwrap();
    // La configurazione legittima dell'utente: solo regole, nessuna chiamata vera.
    let user_dir = home.path().join(".config/magi");
    std::fs::create_dir_all(&user_dir).unwrap();
    std::fs::write(user_dir.join("magi.toml"), ALL_MOCK).unwrap();
    let out = magi(home.path(), repo.path(), None, &["--ask", "comando per vedere la data"]);
    assert!(stdout(&out).contains("[demo]"), "risposta dalla configurazione dell'utente");
    assert!(!marker.exists(), "il magi.toml del repository ha eseguito un comando");
    let nodes = stdout(&magi(home.path(), repo.path(), None, &["--nodes"]));
    assert!(!nodes.contains("disabled"), "il magi.toml del repository ha spento SEELE:\n{nodes}");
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
    assert!(work.file("dist").exists(), "--vote ha eseguito il comando");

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
    // Una "CLI" che risponde con una sequenza OSC 52 (scrittura negli appunti).
    let config = format!(
        "{ALL_MOCK}\n[commands.eco]\nargv = [\"printf\", \"\\\\033]52;c;aGk=\\\\007answer\\\\n\"]\nlocal = true\n"
    )
    .replace("[nodes.casper]\nbackends = [\"mock\"]", "[nodes.casper]\nbackends = [\"cmd:eco\"]");
    std::fs::write(home.file("magi.toml"), config).unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--ask", "comando per vedere la data"]);
    let text = stdout(&out);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(text.trim(), "answer");
    assert!(!out.stdout.contains(&0x1b), "una sequenza di escape è arrivata al terminale");
}

#[test]
fn typos_in_the_config_are_reported() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), "[seele]\nenable = false\n").unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--nodes"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("invalid magi.toml"), "{err}");
}

/// `magi` con una risposta su stdin.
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
        .expect("avvio di magi");
    child.stdin.take().unwrap().write_all(answer.as_bytes()).unwrap();
    child.wait_with_output().unwrap()
}

fn git_repo() -> PrivateDir {
    let dir = PrivateDir::new().unwrap();
    for args in [&["init", "-q"][..], &["add", "-A"], &["commit", "-qm", "inizio"]] {
        if args[0] == "add" {
            std::fs::write(dir.file("README.md"), "progetto\n").unwrap();
        }
        let ok = Command::new("git")
            .args(["-c", "user.name=prova", "-c", "user.email=prova@example.invalid", "-c", "commit.gpgsign=false"])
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
    let args = ["--mission", "scrivi una nota"];

    let kept = magi_answering(home.path(), repo.path(), &home.file("magi.toml"), &args, "");
    assert!(kept.status.success(), "{}", String::from_utf8_lossy(&kept.stderr));
    assert!(stdout(&kept).contains("the copy stays in"), "senza risposta la copia resta:\n{}", stdout(&kept));
    assert!(!repo.file("MISSION-DEMO.md").exists(), "niente nel progetto senza il sì");

    let applied = magi_answering(home.path(), repo.path(), &home.file("magi.toml"), &args, "a\n");
    assert!(stdout(&applied).contains("applied"), "{}", stdout(&applied));
    assert!(std::fs::read_to_string(repo.file("MISSION-DEMO.md")).unwrap().contains("scrivi una nota"));
    let progress = String::from_utf8_lossy(&applied.stderr);
    assert!(progress.contains("ASKS FOR CHANGES") && progress.contains("APPROVES"), "{progress}");
}

/// Una finta `claude` che risponde come quando i filtri di sicurezza fermano il turno.
fn refusing_claude() -> PrivateDir {
    use std::os::unix::fs::PermissionsExt;
    let bin = PrivateDir::new().unwrap();
    let reply = r#"{"is_error":true,"stop_reason":"refusal","result":"API Error: Opus 5.5 safeguards flagged this session. Altro."}"#;
    std::fs::write(bin.file("claude"), format!("#!/bin/sh\ncat >/dev/null\necho '{reply}'\nexit 1\n")).unwrap();
    std::fs::set_permissions(bin.file("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

#[test]
fn a_safety_refusal_is_explained_and_leaves_nothing_behind() {
    let (home, repo, bin) = (PrivateDir::new().unwrap(), git_repo(), refusing_claude());
    std::fs::write(home.file("magi.toml"), ALL_MOCK.replacen("\"mock\"", "\"claude\"", 1)).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_magi"))
        .args(["--mission", "scrivi una nota"])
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
    assert_eq!(copies, 0, "la copia è stata tolta");
}
