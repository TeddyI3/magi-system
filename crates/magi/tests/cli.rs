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
[metatron]
enabled = false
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
fn vote_check_reports_the_decision_without_running_the_command() {
    let (home, work) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
    let config = home.file("magi.toml");
    std::fs::write(&config, ALL_MOCK).unwrap();
    let check = |cmd: &str| magi(home.path(), work.path(), Some(&config), &["--vote-check", cmd]);
    let direct = check("touch ran");
    assert!(direct.status.success() && !work.file("ran").exists(), "{}", stdout(&direct));

    std::fs::create_dir(work.file("dist")).unwrap();
    let held = check("rm -rf ./dist");
    assert_eq!(held.status.code(), Some(2), "{}", stdout(&held));
    assert!(stdout(&held).contains("final outcome: asks you") && work.file("dist").exists());
    assert_eq!(check("").status.code(), Some(1), "missing command is a usage error");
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
fn typos_in_the_config_stop_startup() {
    let home = PrivateDir::new().unwrap();
    std::fs::write(home.file("magi.toml"), "[seele]\nenable = false\n").unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("magi.toml")), &["--nodes"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("invalid magi.toml"), "{err}");
    assert!(out.stdout.is_empty(), "magi started with defaults");
}

#[test]
fn a_missing_explicit_config_never_falls_back_to_the_default_file() {
    let home = PrivateDir::new().unwrap();
    let dir = home.file(".config/magi");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("magi.toml"), ALL_MOCK).unwrap();
    let out = magi(home.path(), home.path(), Some(&home.file("missing.toml")), &["--nodes"]);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && err.contains("missing.toml"), "{err}");
    assert!(out.stdout.is_empty(), "magi started with the default file");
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
    for part in ["METATRON reads it as R&D · create", "MICHAEL writes", "asks for changes", "approves", "archived as "]
    {
        assert!(progress.contains(part), "{part} is missing:\n{progress}");
    }
}

#[test]
fn a_test_and_an_audit_print_their_report_and_leave_nothing_behind() {
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    let config = home.file("magi.toml");
    std::fs::write(&config, ALL_MOCK).unwrap();
    // Without quotes and without words, and nobody asks what to do with a report.
    for (args, kind, page) in
        [(&["--audit"][..], "aud_", "## Audit"), (&["--test", "the", "export"], "tst_", "## Tests")]
    {
        let out = magi_answering(home.path(), repo.path(), &config, args, "");
        let (text, progress) = (stdout(&out), String::from_utf8_lossy(&out.stderr).into_owned());
        assert!(out.status.success() && text.starts_with(page), "{text}\n{progress}");
        assert!(progress.contains(&format!("archived as {kind}")) && !progress.contains("discard"), "{progress}");
        assert!(
            !text.contains("SEELE") && !progress.contains("SEELE"),
            "silent when nothing is wrong:\n{text}{progress}"
        );
    }
    let state = home.file(".local/state/magi");
    assert_eq!(std::fs::read_dir(state.join("missions")).map(|d| d.count()).unwrap_or(0), 0, "no copy is left");
    let list = stdout(&magi(home.path(), repo.path(), Some(&config), &["--missions"]));
    assert!(list.contains("the export") && list.contains("Audit the security of the whole project"), "{list}");
}

#[test]
fn dispatch_only_tells_who_would_do_what() {
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    std::fs::write(home.file("magi.toml"), ALL_MOCK).unwrap();
    let out = magi(home.path(), repo.path(), Some(&home.file("magi.toml")), &["--dispatch", "add", "a", "note"]);
    let text = stdout(&out);
    for part in ["METATRON R&D · create · normal · dev (words only)", "MELCHIOR-1", "MICHAEL writes", "● "] {
        assert!(text.contains(part), "{part} is missing:\n{text}");
    }
    assert!(!home.file(".local/state/magi").exists(), "nothing starts, nothing is kept");
}

#[test]
fn an_unknown_option_starts_nothing() {
    let home = PrivateDir::new().unwrap();
    let out = magi(home.path(), home.path(), None, &["--misson", "x"]);
    assert!(!out.status.success() && String::from_utf8_lossy(&out.stderr).contains("unknown option --misson"));
}

/// A folder with a fake `claude` that does what `script` says.
fn claude_that(script: &str) -> PrivateDir {
    use std::os::unix::fs::PermissionsExt;
    let bin = PrivateDir::new().unwrap();
    std::fs::write(bin.file("claude"), format!("#!/bin/sh\n{script}\n")).unwrap();
    std::fs::set_permissions(bin.file("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn mission_with(bin: &PrivateDir, home: &PrivateDir, repo: &PrivateDir, request: &str) -> Output {
    Command::new(env!("CARGO_BIN_EXE_magi"))
        .args(["--mission", request])
        .current_dir(repo.path())
        .env("HOME", home.path())
        .env("MAGI_CONFIG", home.file("magi.toml"))
        .env("PATH", format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap()))
        .env_remove("XDG_STATE_HOME")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn refusing_claude() -> PrivateDir {
    use std::os::unix::fs::PermissionsExt;
    let bin = PrivateDir::new().unwrap();
    let reply = r#"{"is_error":true,"stop_reason":"refusal","result":"API Error: Opus 5.5 safeguards flagged this session. More."}"#;
    std::fs::write(bin.file("claude"), format!("#!/bin/sh\ncat >/dev/null\necho '{reply}'\nexit 1\n")).unwrap();
    std::fs::set_permissions(bin.file("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    bin
}

fn refused_mission(home: &PrivateDir, repo: &PrivateDir, config: &str) -> Output {
    let bin = refusing_claude();
    std::fs::write(home.file("magi.toml"), config.replacen("\"mock\"", "\"claude\"", 1)).unwrap();
    Command::new(env!("CARGO_BIN_EXE_magi"))
        .args(["--mission", "write a note"])
        .current_dir(repo.path())
        .env("HOME", home.path())
        .env("MAGI_CONFIG", home.file("magi.toml"))
        .env("PATH", format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap()))
        .env_remove("XDG_STATE_HOME")
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

#[test]
fn a_local_writer_takes_over_a_provider_refusal_in_the_copy() {
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    let config = ALL_MOCK.replace(
        "[seele]\nbackends = [\"mock\"]",
        r#"[seele]
backends = ["cmd:local"]
[commands.local]
argv = ["printf", "=== FILE: note.md\nhello\n=== END\nDone."]
local = true"#,
    );
    let out = refused_mission(&home, &repo, &config);
    let progress = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{progress}");
    assert!(stdout(&out).contains("written: note.md"), "{}\n{progress}", stdout(&out));
    assert!(!repo.file("note.md").exists());
}
/// Whoever fixes starts from what was done and knows where to look; whoever reviews judges
/// the work without the reasons of who wrote it.
#[test]
fn whoever_fixes_gets_the_note_and_whoever_reviews_does_not() {
    let bin = claude_that(
        r#"case "$*" in
*MICHAEL*) who=michael; seq 30 > list.txt; say='"result":"did: list.txt\nwhy: one a line, for the reader\nleft: list.txt:29 the total"' ;;
*RAPHAEL*) who=raphael; echo total >> list.txt; say='"result":"did: the total"' ;;
*) who=raguel; say='"structured_output":{"verdict":"approve","summary":"good","issues":[]}'
   [ -e "$0.raphael" ] || say='"structured_output":{"verdict":"changes","summary":"no","issues":["H list.txt:3 no total -> add it"]}' ;;
esac
cat >> "$0.$who"
printf '%s' "{$say}""#,
    );
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    let real = ALL_MOCK.replacen("\"mock\"", "\"claude:opus\"", 1).replacen("\"mock\"", "\"claude:haiku\"", 1);
    std::fs::write(home.file("magi.toml"), format!("{real}quota = false\n[angels]\nscouts = 0\ntests = false\n"))
        .unwrap();
    let out = mission_with(&bin, &home, &repo, "write a list");
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let told = |who: &str| std::fs::read_to_string(bin.file(&format!("claude.{who}"))).unwrap();
    let note = told("raphael");
    for part in ["A list.txt  +30", "MICHAEL: did: list.txt\nwhy: one a line", "open first:\nlist.txt:1-30\n"] {
        assert!(note.contains(part), "{part:?} is missing:\n{note}");
    }
    assert!(!told("michael").contains("The work so far"), "nothing was done before");
    assert!(told("raguel").contains("+30\n") && !told("raguel").contains("for the reader"), "{}", told("raguel"));
}

/// What the writer says is worth knowing is a note in the project once the user says yes, and
/// whoever works on the next request reads it, next to what the user wants everywhere.
#[test]
fn a_mission_remembers_and_the_next_one_knows() {
    let bin = claude_that(
        r#"case "$*" in
*MICHAEL*) who=michael; seq 3 >> list.txt
   say='"result":"did: list.txt\nnote: one-a-line — One number a line, since the scale reads it so. See [[scale]]."' ;;
*) who=raguel; say='"structured_output":{"verdict":"approve","summary":"good","issues":[]}' ;;
esac
{ echo "$*"; cat; } > "$0.$who"
printf '%s' "{$say}""#,
    );
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    let real = ALL_MOCK.replacen("\"mock\"", "\"claude:opus\"", 1).replacen("\"mock\"", "\"claude:haiku\"", 1);
    std::fs::write(home.file("magi.toml"), format!("{real}quota = false\n[angels]\nscouts = 0\ntests = false\n"))
        .unwrap();
    std::fs::create_dir_all(home.file(".config/magi/notes")).unwrap();
    std::fs::write(home.file(".config/magi/notes/tabs.md"), "Tabs, not spaces.\n").unwrap();
    let path = format!("{}:{}", bin.path().display(), std::env::var("PATH").unwrap());
    let mission = |answer: &str| {
        let mut child = Command::new(env!("CARGO_BIN_EXE_magi"))
            .args(["--mission", "write a list"])
            .current_dir(repo.path())
            .env("HOME", home.path())
            .env("MAGI_CONFIG", home.file("magi.toml"))
            .env("PATH", &path)
            .env_remove("XDG_CONFIG_HOME")
            .env_remove("XDG_STATE_HOME")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(answer.as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr))
    };
    let told = |who: &str| std::fs::read_to_string(bin.file(&format!("claude.{who}"))).unwrap();
    let note = repo.file("magi-notes/one-a-line.md");

    let said = mission("n\na\n");
    assert!(said.contains("n leave the notes out") && said.contains("the notes are left out"), "{said}");
    assert!(repo.file("list.txt").exists() && !note.exists(), "the work without the note");
    let first = told("michael");
    assert!(first.contains("note: short-name") && !first.contains("What earlier work left"), "{first}");
    assert!(first.contains("What the user wants in every project") && first.contains("[[tabs]] Tabs"), "{first}");
    assert!(!told("raguel").contains("the scale reads it"), "the reviewers judge the work alone");

    let said = mission("a\n");
    assert!(said.contains("## Notes") && said.contains("- new `one-a-line`: One number a line"), "{said}");
    assert!(!said.contains("note: one-a-line"), "told once: {said}");
    assert_eq!(
        std::fs::read_to_string(&note).unwrap(),
        "One number a line, since the scale reads it so. See [[scale]].\n"
    );
    let said = mission("x\n");
    assert!(said.contains("1 note from earlier work: one-a-line"), "{said}");
    assert!(!said.contains("## Notes"), "the same words again change nothing: {said}");
    for who in ["michael", "raguel"] {
        assert!(told(who).contains("[[one-a-line]] One number a line"), "{}", told(who));
    }

    let config = home.file("magi.toml");
    let list = stdout(&magi(home.path(), repo.path(), Some(&config), &["--notes"]));
    assert!(list.contains("one-a-line  One number a line") && list.contains("tabs  Tabs, not spaces."), "{list}");
    let one = stdout(&magi(home.path(), repo.path(), Some(&config), &["--notes", "one-a-line"]));
    assert!(one.contains("→ scale  not written yet"), "{one}");
}

/// What Remiel writes while the reviewers read reaches them in the round after, and what it
/// had found is settled only by whoever looks at the last fix.
#[test]
fn the_reviewers_are_told_what_happened_while_they_were_reading() {
    // `last`: what the reviewer does the third time, on the last fix.
    let mission = |last: &str| {
        let script = r#"case "$*" in
*MICHAEL*) who=michael; echo one > list.txt; say='"result":"did: list.txt"' ;;
*RAPHAEL*) who=raphael; echo more >> list.txt; say='"result":"did: more"' ;;
*REMIEL*) who=remiel; echo "a test by remiel" > test_list.txt
   say='"structured_output":{"command":"test $(wc -l < list.txt) -ge 3","covered":"the lines","failures":["H list.txt:1 the total is missing -> add it"]}' ;;
*RAGUEL*) n=$(cat "$0.turns" 2>/dev/null | wc -l | tr -d ' '); echo >> "$0.turns"; who=raguel$n
   say='"structured_output":{"verdict":"changes","summary":"no","issues":["M list.txt:1 too short -> add"]}'
   [ "$n" = 2 ] && LAST ;;
*) who=other; say='"result":""' ;;
esac
cat > "$0.$who"
printf '%s' "{$say}""#;
        let bin = claude_that(&script.replace("LAST", last));
        let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
        let real = ALL_MOCK.replacen("\"mock\"", "\"claude:opus\"", 1).replacen("\"mock\"", "\"claude:haiku\"", 1);
        let config = format!("{real}quota = false\n[angels]\nscouts = 0\nreviewers = 1\n");
        std::fs::write(home.file("magi.toml"), config).unwrap();
        let out = mission_with(&bin, &home, &repo, "write a list");
        (bin, format!("{}{}", stdout(&out), String::from_utf8_lossy(&out.stderr)))
    };
    let (bin, said) = mission(r#"say='"structured_output":{"verdict":"approve","summary":"good","issues":[]}'"#);
    let told = |who: &str| std::fs::read_to_string(bin.file(&format!("claude.{who}"))).unwrap();
    assert!(!told("raguel0").contains("a test by remiel"), "it was not there yet");
    let (second, last) = (told("raguel1"), told("raguel2"));
    assert!(second.contains("only what changed since") && second.contains("+a test by remiel"), "{second}");
    assert!(last.contains("had found this before") && last.contains("the total is missing"), "{last}");
    assert!(!last.contains("a test by remiel") && last.contains("+more"), "the test was seen before: {last}");
    assert!(said.contains("a apply"), "approved, tested, and nothing left: {said}");

    let (_, said) = mission("exit 1");
    assert!(said.contains("no reviewer saw it") && said.contains("! apply"), "nobody said it is solved: {said}");
}

#[test]
fn a_safety_refusal_is_explained_and_leaves_nothing_behind() {
    let (home, repo) = (PrivateDir::new().unwrap(), git_repo());
    let out = refused_mission(&home, &repo, ALL_MOCK);
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(err.contains("safety filters") && err.contains("safeguards flagged this session"), "{err}");
    let copies = std::fs::read_dir(home.file(".local/state/magi/missions")).map(|d| d.count()).unwrap_or(0);
    assert_eq!(copies, 0, "the copy was removed");
}

/// magi in a terminal of its own (`script` makes one), as in the window of an emulator.
struct Terminal {
    script: std::process::Child,
    home: PrivateDir,
}

impl Terminal {
    /// The whole interface. `None` when `script` is not installed.
    fn open() -> Option<Terminal> {
        let home = PrivateDir::new().unwrap();
        let cwd = home.path().to_path_buf();
        let t = Terminal::start("", ALL_MOCK, home, &cwd)?;
        t.wait("magi starts", |t| t.name() == "magi");
        std::thread::sleep(std::time::Duration::from_millis(700));
        assert_eq!(t.name(), "magi", "it is running, not gone by itself");
        Some(t)
    }

    /// `magi` with these words, as a shell reads them.
    fn start(args: &str, config: &str, home: PrivateDir, cwd: &Path) -> Option<Terminal> {
        if Command::new("script").arg("--version").output().is_err() {
            eprintln!("script is not installed: skipped");
            return None;
        }
        std::fs::write(home.file("magi.toml"), config).unwrap();
        let (pid, magi) = (home.file("pid"), env!("CARGO_BIN_EXE_magi"));
        let inside = format!("stty rows 40 cols 120; echo $$ > {}; exec {magi} {args}", pid.display());
        let mut script = Command::new("script");
        // BSD script takes the command after the output file.
        #[cfg(target_os = "macos")]
        script.args(["-q", "/dev/null", "/bin/sh", "-c", &inside]);
        #[cfg(not(target_os = "macos"))]
        script.args(["-qfec", &inside, "/dev/null"]);
        let script = script
            .current_dir(cwd)
            .env("HOME", home.path())
            .env("SHELL", "/bin/sh")
            .env("TERM", "xterm-256color")
            .env("MAGI_CONFIG", home.file("magi.toml"))
            .env_remove("XDG_STATE_HOME")
            .stdin(Stdio::piped())
            .stdout(std::fs::File::create(home.file("screen")).unwrap())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Some(Terminal { script, home })
    }

    fn says(&self, what: &str) {
        self.wait(what, |t| t.written().contains(what));
    }

    /// The program that runs in it.
    fn name(&self) -> String {
        let pid = std::fs::read_to_string(self.home.file("pid")).unwrap_or_default();
        let ps = Command::new("ps").args(["-o", "comm=", "-p", pid.trim()]).output().unwrap();
        String::from_utf8_lossy(&ps.stdout).trim().rsplit('/').next().unwrap_or_default().to_string()
    }

    fn keys(&mut self, keys: &str) {
        self.script.stdin.as_mut().unwrap().write_all(keys.as_bytes()).unwrap();
    }

    /// Everything written to the terminal so far.
    fn written(&self) -> String {
        String::from_utf8_lossy(&std::fs::read(self.home.file("screen")).unwrap_or_default()).into_owned()
    }

    fn wait(&self, what: &str, done: impl Fn(&Terminal) -> bool) {
        let start = std::time::Instant::now();
        while !done(self) {
            assert!(start.elapsed().as_secs() < 10, "time is up: {what}\n{:?}", self.written());
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        let _ = self.script.kill();
        let _ = self.script.wait();
    }
}

/// A mission whose writer asks first, and whose reviewer wants one more round.
fn asking(repo: &Path) -> Option<Terminal> {
    let config = format!("{ALL_MOCK}\n[mission]\nplan = false\nrounds = 1\n");
    let request = "--mission 'write a note\nLACKS decision: which colour? | red | blue'";
    let t = Terminal::start(request, &config, PrivateDir::new().unwrap(), repo)?;
    t.says("MICHAEL of MELCHIOR-1 asks: which colour?");
    t.says("Enter for 1 >");
    Some(t)
}

fn copies(t: &Terminal) -> usize {
    std::fs::read_dir(t.home.file(".local/state/magi/missions")).map(|d| d.count()).unwrap_or(0)
}

#[test]
fn a_question_is_answered_and_what_is_left_fixed_from_the_command_line() {
    let repo = git_repo();
    let Some(mut t) = asking(repo.path()) else { return };
    t.keys("7\r");
    t.says("from 1 to 2");
    t.keys("2\r");
    t.says("which colour? → blue");
    t.says("f fix what is left · ! apply anyway (a reviewer did not approve it)");
    t.keys("f\r");
    t.says("RAPHAEL");
    t.says("a apply · x discard");
    t.keys("a\r");
    t.says("git add -A && git commit -m \"\"");
    t.wait("magi leaves", |t| t.name() != "magi");
    assert!(std::fs::read_to_string(repo.file("MISSION-DEMO.md")).unwrap().contains("Revised"));
    assert_eq!(copies(&t), 0);
}

#[test]
fn ctrl_c_at_a_question_cancels_the_mission() {
    let repo = git_repo();
    let Some(mut t) = asking(repo.path()) else { return };
    assert_eq!(copies(&t), 1);
    t.keys("\x03");
    t.says("mission cancelled");
    t.wait("magi leaves", |t| t.name() != "magi");
    assert!(copies(&t) == 0 && !repo.file("MISSION-DEMO.md").exists());
}

/// Killing `script` closes its terminal.
#[test]
fn closing_the_terminal_ends_magi() {
    let Some(mut t) = Terminal::open() else { return };
    t.script.kill().unwrap();
    t.script.wait().unwrap();
    t.wait("magi leaves with its terminal", |t| t.name() != "magi");
}

/// The text alone goes to the terminal's own screen; the clipboard only when asked.
#[test]
fn the_text_is_shown_alone_to_be_copied() {
    const LEAVE: &str = "\x1b[?1049l";
    const ENTER: &str = "\x1b[?1049h";
    let Some(mut t) = Terminal::open() else { return };
    let long = "x".repeat(150);
    // The word is whole only in what the command prints, not in the line that is typed.
    t.keys(&format!("printf 'one {long}\\nt%so\\n' w\r"));
    t.wait("the command ran", |t| t.written().contains("two"));
    std::thread::sleep(std::time::Duration::from_millis(400));
    t.keys(":copy\r");
    t.wait("the copy view", |t| t.written().contains("select with the mouse"));
    let shown = t.written().rsplit_once(LEAVE).expect("magi left its screen").1.to_string();
    assert!(shown.contains(&format!("\r\none {long}\r\ntwo\r\n")), "whole lines, no margins:\n{shown:?}");
    assert!(!shown.contains('│') && !shown.contains("\x1b]52"), "no frame, and the clipboard is untouched:\n{shown:?}");
    t.keys("y");
    // "one xxx…\ntwo" in base64: it ends in `\ntwo`.
    t.wait("the clipboard", |t| t.written().contains("\x1b]52;c;b25l") && t.written().contains("is in the clipboard"));
    t.keys("\x1b");
    t.wait("back to magi", |t| t.written().rsplit_once(LEAVE).is_some_and(|(_, after)| after.contains(ENTER)));
    t.keys("exit\r");
    t.wait("magi leaves", |t| t.name() != "magi");
}
