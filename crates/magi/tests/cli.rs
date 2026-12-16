//! Il binario vero, senza TUI e senza modelli: configurazioni scritte apposta,
//! CLI finte fatte con programmi di sistema.

use magi_backends::process::PrivateDir;
use std::path::Path;
use std::process::{Command, Output};

/// `magi` con una casa vuota: nessuna configurazione dell'utente.
fn magi(home: &Path, cwd: &Path, config: Option<&Path>, args: &[&str]) -> Output {
    let mut c = Command::new(env!("CARGO_BIN_EXE_magi"));
    c.args(args).current_dir(cwd).env("HOME", home).env_remove("XDG_CONFIG_HOME").env_remove("MAGI_CONFIG");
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
    assert!(!nodes.contains("disattivato"), "il magi.toml del repository ha spento SEELE:\n{nodes}");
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
    assert!(text.contains("esito del consiglio") && text.contains("esito finale"), "{text}");
    assert!(work.file("dist").exists(), "--vote ha eseguito il comando");

    let text = stdout(&magi(home.path(), work.path(), Some(&home.file("magi.toml")), &["--vote", "ls -la"]));
    assert!(text.contains("nessun rischio"), "{text}");
}

#[test]
fn bypasses_reach_the_council_from_the_command_line() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    for cmd in ["ls & rm -rf ~", "sh -c 'rm -rf ~'", "find ~ -delete"] {
        let text = stdout(&magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--vote", cmd]));
        assert!(text.starts_with("IRREVERSIBILE"), "{cmd}: {text}");
    }
}

#[test]
fn model_output_is_cleaned_before_printing() {
    let home = PrivateDir::new().unwrap();
    // Una "CLI" che risponde con una sequenza OSC 52 (scrittura negli appunti).
    let config = format!(
        "{ALL_MOCK}\n[commands.eco]\nargv = [\"printf\", \"\\\\033]52;c;aGk=\\\\007risposta\\\\n\"]\nlocal = true\n"
    )
    .replace("[nodes.casper]\nbackends = [\"mock\"]", "[nodes.casper]\nbackends = [\"cmd:eco\"]");
    std::fs::write(home.file("magi.toml"), config).unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--ask", "comando per vedere la data"]);
    let text = stdout(&out);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert_eq!(text.trim(), "risposta");
    assert!(!out.stdout.contains(&0x1b), "una sequenza di escape è arrivata al terminale");
}

#[test]
fn typos_in_the_config_are_reported() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), "[seele]\nenable = false\n").unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--nodes"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(err.contains("non valido"), "{err}");
}
