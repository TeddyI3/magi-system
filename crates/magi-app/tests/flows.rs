//! The whole app without a terminal and without models: simulated keys, council
//! and SEELE in demo mode. Possible because the app does not depend on the interface.

use magi_angels::{Angel, Choir, Course};
use magi_app::{App, Key, Mode, NodeState, Stage, Tab};
use magi_backends::Backend;
use magi_backends::process::PrivateDir;
use magi_config::Config;
use magi_council::seele::Seele;
use magi_council::{Node, NodeId, Outcome};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

fn demo_app() -> App {
    demo_app_with(Config::default())
}

fn demo_app_with(mut cfg: Config) -> App {
    // Never the notes of whoever runs the tests.
    cfg.memory.dir.get_or_insert_with(|| "/nonexistent/magi-notes".into());
    let timeout = Duration::from_secs(5);
    let nodes = NodeId::ALL.map(|id| Node { id, backend: Backend::Mock, effort: "low".into(), timeout, isolate: true });
    let seele = Seele::new(&cfg.seele, Backend::Mock, timeout, true);
    App::new(cfg, nodes, seele, Choir::demo())
}

fn type_line(app: &mut App, line: &str) {
    line.chars().for_each(|c| app.on_key(Key::Char(c)));
    app.on_key(Key::Enter);
}

/// Dispatches messages until the condition holds (10 seconds at most).
fn settle(app: &mut App, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(start.elapsed() < Duration::from_secs(10), "time is up");
        std::thread::sleep(Duration::from_millis(10));
        app.drain();
    }
}

fn screen_text(app: &App) -> String {
    app.screen.rows.iter().map(|r| r.text()).collect::<Vec<_>>().join("\n")
}

#[test]
fn simple_cd_moves_compound_cd_does_not() {
    let mut app = demo_app();
    let start = app.session.cwd.clone();
    type_line(&mut app, "cd / && true");
    settle(&mut app, |a| a.running.is_none());
    assert_eq!(app.session.cwd, start, "a compound line goes whole to the shell");
    assert!(app.screen.log.iter().any(|e| e.row.text().contains("only affects that line")));

    type_line(&mut app, "cd /");
    assert_eq!(app.session.cwd, std::path::PathBuf::from("/"));
    type_line(&mut app, "cd -");
    assert_eq!(app.session.cwd, start, "cd - uses the session's previous folder");
}

#[test]
fn commands_run_and_history_remembers_them() {
    let mut app = demo_app();
    type_line(&mut app, "echo hello-magi");
    settle(&mut app, |a| a.running.is_none() && screen_text(a).contains("\nhello-magi"));
    assert_eq!(app.session.last_exit, 0);
    app.on_key(Key::Up);
    assert_eq!(app.editor.text(), "echo hello-magi");
}

#[test]
fn risky_commands_go_to_the_council_and_s_never_executes() {
    let mut app = demo_app();
    type_line(&mut app, "rm -rf ./magi-test-folder");
    assert!(app.deliberation.is_some(), "a destructive command opens the vote");
    settle(&mut app, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
    let d = app.deliberation.as_ref().unwrap();
    assert_eq!(d.outcome, Some(Outcome::Conditional), "in demo mode: 1 approves, 2 conditional");
    assert_eq!(d.safer.as_deref(), Some("gio trash ./magi-test-folder"));

    app.on_key(Key::Char('s'));
    assert!(app.deliberation.is_none());
    assert!(app.running.is_none(), "the safer version does not run by itself");
    assert_eq!(app.editor.text(), "gio trash ./magi-test-folder");
    assert!(app.node_state.iter().all(|s| *s == NodeState::Idle));
}

#[test]
fn escape_cancels_a_deliberation() {
    let mut app = demo_app();
    type_line(&mut app, "git push --force origin main");
    settle(&mut app, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
    assert_eq!(app.deliberation.as_ref().unwrap().outcome, Some(Outcome::Blocked));
    app.on_key(Key::Esc);
    assert!(app.deliberation.is_none() && app.running.is_none());
    assert!(screen_text(&app).contains("command cancelled"));
}

#[test]
fn answers_offer_a_suggestion_that_tab_inserts() {
    let mut app = demo_app();
    type_line(&mut app, "?? command to see the date");
    settle(&mut app, |a| a.suggestion.is_some());
    assert!(app.suggestion.as_ref().unwrap().held.is_none(), "no alarm: nothing to hold");
    app.on_key(Key::Tab);
    assert_eq!(app.editor.text(), "magi --nodes");
    assert!(app.running.is_none(), "Tab inserts, it does not run");
}

// ── missions ────────────────────────────────────────────────────────────────

/// A real repository with a first commit.
fn git_repo() -> PrivateDir {
    let dir = PrivateDir::new().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=test", "-c", "user.email=test@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.file("README.md"), "project\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "start"]);
    dir
}

/// The demo app, with the mission copies in a temporary folder, inside `project`.
fn mission_app(state: &Path, project: &Path) -> App {
    let mut cfg = Config::default();
    cfg.mission.dir = Some(state.to_path_buf());
    let mut app = demo_app_with(cfg);
    type_line(&mut app, &format!("cd {}", project.display()));
    app
}

fn ready(app: &App) -> bool {
    app.mission.as_ref().is_some_and(|m| m.stage == Stage::Ready)
}

/// The working copies left in the state folder (the archive sits next to them).
fn copies(state: &Path) -> usize {
    std::fs::read_dir(state).map(|d| d.flatten().filter(|e| e.file_name() != "archive").count()).unwrap_or(0)
}

/// The ids in the archive.
fn archived(state: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(state.join("archive"))
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    ids.sort();
    ids
}

#[test]
fn a_mission_waits_for_the_user_and_then_applies() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":mission write a test note");
    assert!(app.mission.as_ref().is_some_and(|m| m.open), "the page opens at once");
    settle(&mut app, ready);
    let m = app.mission.as_ref().unwrap();
    assert!(m.report.as_ref().unwrap().clean_approval());
    assert!(m.casting.is_some() && !m.findings.is_empty(), "who works and what is there come before the code");
    assert_eq!(m.round, 2, "the demo reviewer asks for a change, the writer fixes it");
    assert!(m.timeline.iter().any(|e| e.row.text().contains("asks for changes")));
    assert_eq!(m.tab, Tab::Review, "the page follows the mission");
    assert!(m.at_work().next().is_none() && m.agents.len() == 6, "two rounds of agents, all back");
    assert!(m.agents.iter().any(|a| a.angel == Angel::Raphael), "Raphael fixed what Raguel found");
    assert!(!m.diff.is_empty());
    assert!(!project.file("MISSION-DEMO.md").exists(), "nothing in the project before the yes");

    app.on_key(Key::Char('a'));
    assert!(app.mission.is_none());
    let note = std::fs::read_to_string(project.file("MISSION-DEMO.md")).unwrap();
    assert!(note.contains("write a test note") && note.contains("Revised"));
    assert!(screen_text(&app).contains("applied"));
    settle(&mut app, |_| copies(state.path()) == 0);
}

/// What a mission would remember goes in with the work, or stays out by itself; the next
/// mission and the questions read it.
#[test]
fn a_note_goes_in_only_with_the_users_yes() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    let note = project.file("magi-notes/demo-file.md");
    let files = |a: &App| {
        let r = a.mission.as_ref().unwrap().report.as_ref().unwrap();
        r.snapshot.files.iter().map(|f| f.path.clone()).collect::<Vec<_>>()
    };
    type_line(&mut app, ":mission write a test note (demo: the writer leaves a note)");
    settle(&mut app, ready);
    let m = app.mission.as_ref().unwrap();
    assert!(m.has_notes() && m.report.as_ref().unwrap().clean_approval());
    assert!(m.timeline.iter().any(|e| e.row.text().starts_with("new note demo-file: The demo has no model")));
    assert_eq!(files(&app), ["MISSION-DEMO.md", "magi-notes/demo-file.md"]);
    app.on_key(Key::Char('n'));
    assert_eq!(files(&app), ["MISSION-DEMO.md"], "the work without the note");
    assert!(!app.mission.as_ref().unwrap().diff.iter().any(|l| l.text.contains("magi-notes")));
    app.on_key(Key::Char('n'));
    app.on_key(Key::Char('a'));
    assert!(app.mission.is_none() && project.file("MISSION-DEMO.md").exists() && !note.exists());

    type_line(&mut app, ":mission write it again (demo: the writer leaves a note)");
    settle(&mut app, ready);
    app.on_key(Key::Char('a'));
    assert!(note.exists(), "with the user's yes it is in the project");
    type_line(&mut app, ":mission write one more");
    let told = |a: &App| a.mission.as_ref().unwrap().timeline.iter().map(|e| e.row.text()).collect::<Vec<_>>();
    assert!(told(&app).iter().any(|l| l == "1 note from earlier work: demo-file"), "{:?}", told(&app));
    settle(&mut app, ready);
}

#[test]
fn notes_are_written_and_read_from_the_command_line() {
    let (project, own) = (git_repo(), PrivateDir::new().unwrap());
    let mut cfg = Config::default();
    cfg.memory.dir = Some(own.file("notes"));
    let mut app = demo_app_with(cfg);
    type_line(&mut app, &format!("cd {}", project.path().display()));
    type_line(&mut app, ":note don't use floats: they lose a cent");
    assert!(project.file("magi-notes/don-t-use-floats.md").exists(), "{}", screen_text(&app));
    type_line(&mut app, ":p indent: tabs, not spaces");
    assert_eq!(std::fs::read_to_string(own.file("notes/indent.md")).unwrap(), "tabs, not spaces\n");
    app.screen.rows.clear();
    type_line(&mut app, ":notes");
    let text = screen_text(&app);
    for part in
        ["this project  1 note", "don-t-use-floats  don't use floats", "in every project  1 note", "indent  tabs"]
    {
        assert!(text.contains(part), "{part:?} is missing:\n{text}");
    }
    app.screen.rows.clear();
    type_line(&mut app, ":notes indent");
    assert!(screen_text(&app).contains("  tabs, not spaces") && !screen_text(&app).contains("floats"));
    type_line(&mut app, "?? why do we lose a cent?");
    settle(&mut app, |a| a.node_state.iter().all(|s| *s == NodeState::Idle));
    assert!(app.screen.log.iter().any(|e| e.row.text() == "notes don-t-use-floats"), "the question gets it");
    type_line(&mut app, "cd /");
    type_line(&mut app, ":note x y");
    assert!(screen_text(&app).contains("not noted: / is not a project"), "{}", screen_text(&app));
}

#[test]
fn a_test_and_an_audit_end_in_their_report() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    for (line, kind, page) in [(":audit", "aud_", "## Audit"), (":test the export", "tst_", "## Tests")] {
        type_line(&mut app, line);
        settle(&mut app, |a| a.mission.is_none());
        let m = app.shown().expect("it stays open to be read");
        assert_eq!((m.closed.as_deref(), m.tab), (Some("report"), Tab::Review), "nothing to decide");
        assert!(m.name.as_deref().is_some_and(|n| n.starts_with(kind)), "{:?}", m.name);
        assert!(m.page().starts_with(page), "{}", m.page());
        app.on_key(Key::Esc);
        assert!(app.shown().is_none());
    }
    assert!(screen_text(&app).contains(": report · 2 low problems · 2 confirmed · F3 to read it"));
    assert_eq!(archived(state.path()).len(), 2);
    settle(&mut app, |_| copies(state.path()) == 0);

    // What it found can be fixed by naming it: nobody has to look for it again.
    let audit = archived(state.path()).into_iter().find(|n| n.starts_with("aud_")).unwrap();
    type_line(&mut app, &format!(":mission fix what {audit} found"));
    settle(&mut app, ready);
    let m = app.mission.as_mut().unwrap();
    m.tab = Tab::Activity;
    assert!(m.page().contains(&format!("what {audit} found comes along")), "{}", m.page());
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

#[test]
fn an_errand_for_git_starts_no_mission_and_runs_nothing() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    std::fs::write(project.file("new.txt"), "x").unwrap();
    let mut app = mission_app(state.path(), project.path());
    for line in [":mission commit and push", ":dispatch commit and push"] {
        type_line(&mut app, line);
        assert!(app.mission.is_none() && archived(state.path()).is_empty(), "{line}");
        let shown = screen_text(&app);
        assert!(shown.contains("No mission started") && shown.contains("git push -u origin HEAD"), "{shown}");
        // The first command waits for the message, with the cursor between the quotes.
        assert_eq!(app.editor.text(), "git add -A && git commit -m \"\"");
        app.on_key(Key::Char('m'));
        assert!(app.editor.text().ends_with("\"m\""), "{}", app.editor.text());
        app.on_key(Key::Ctrl('u'));
    }
    type_line(&mut app, ":mission write a note and push");
    settle(&mut app, ready);
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

/// A project that looks like magi's source.
fn magi_source() -> PrivateDir {
    let repo = git_repo();
    for f in ["crates/magi-mission/src/base.rs", "crates/magi-council/src/seele/mod.rs"] {
        std::fs::create_dir_all(repo.file(f).parent().unwrap()).unwrap();
        std::fs::write(repo.file(f), "// magi\n").unwrap();
    }
    repo
}

#[test]
fn base_development_works_on_magi_and_learns_from_the_archive() {
    let (source, state) = (magi_source(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), source.path());
    type_line(&mut app, ":base");
    assert!(app.mission.is_none() && screen_text(&app).contains("nothing went wrong"), "{}", screen_text(&app));

    // Whatever is asked in magi's own source is Base Development, `:mission` too.
    for line in [":mission write a note", ":base write a note"] {
        type_line(&mut app, line);
        settle(&mut app, ready);
        let m = app.mission.as_ref().unwrap();
        assert!(m.name.as_deref().is_some_and(|n| n.starts_with("mag_")), "{:?}", m.name);
        assert!(m.timeline.iter().any(|l| l.row.text().contains("Base Development · create")), "{line}");
        app.on_key(Key::Char('x'));
        app.on_key(Key::Char('x'));
        settle(&mut app, |a| a.mission.is_none());
    }

    let failed = state.path().join("archive/dev_261220");
    std::fs::create_dir(&failed).unwrap();
    let meta = r#"{"outcome":"failed: MICHAEL did not change any file. private words","started":1}"#;
    std::fs::write(failed.join("mission.json"), meta).unwrap();
    type_line(&mut app, ":base");
    settle(&mut app, ready);
    assert_eq!(app.mission.as_ref().unwrap().brief, magi_mission::base::IMPROVE);
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

#[test]
fn metatron_tells_who_would_do_what_without_starting_anything() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":dispatch write a test note");
    settle(&mut app, |a| !a.editor.is_empty());
    let text = screen_text(&app);
    for part in
        ["METATRON Combat · create · normal", "MELCHIOR-1", "URIEL explores", "MICHAEL writes", "RAGUEL reviews", "● "]
    {
        assert!(text.contains(part), "{part} is missing:\n{text}");
    }
    assert!(app.mission.is_none() && copies(state.path()) == 0 && archived(state.path()).is_empty());
    assert_eq!(app.editor.text(), ":m write a test note", "Enter starts it");
    app.on_key(Key::Enter);
    assert!(app.mission.is_some());
    settle(&mut app, ready);
    let m = app.mission.as_mut().unwrap();
    m.tab = Tab::Angels;
    let page = m.page();
    assert!(page.contains("## Casting") && page.contains("MICHAEL writes") && page.contains("## Agents"), "{page}");
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

#[test]
fn what_is_on_screen_can_be_copied_without_the_rest() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = demo_app();
    app.on_key(Key::F(4));
    assert!(app.pending_copy.is_none(), "nothing to copy yet");
    type_line(&mut app, "printf 'one\\ntwo\\n'; exit 3");
    settle(&mut app, |a| a.running.is_none());
    type_line(&mut app, ":copy");
    let plain = app.pending_copy.take().unwrap();
    assert_eq!((plain.pick.as_str(), plain.what), ("one\ntwo", "the last output"), "no exit code, no prompt");
    assert!(plain.text.ends_with("exit 3\none\ntwo"), "{}", plain.text);

    type_line(&mut app, "?? command to see the date");
    settle(&mut app, |a| a.suggestion.is_some());
    app.on_key(Key::F(4));
    let plain = app.pending_copy.take().unwrap();
    assert!(plain.what == "the last answer" && !plain.pick.contains("MELCHIOR-1 · "), "{plain:?}");

    type_line(&mut app, "git push --force origin main");
    settle(&mut app, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
    app.on_key(Key::F(4));
    let text = app.pending_copy.take().unwrap().text;
    assert!(text.starts_with("git push --force origin main\n") && text.contains("BALTHASAR-2 "), "{text}");

    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":mission write a note");
    settle(&mut app, ready);
    app.on_key(Key::Char('6'));
    app.on_key(Key::F(4));
    let patch = app.pending_copy.take().unwrap().pick;
    assert!(patch.starts_with("diff --git a/MISSION-DEMO.md") && patch.contains("\n+# Mission (demo)"), "{patch}");
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

#[test]
fn escape_only_hides_a_mission_and_discarding_takes_two_keys() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":mission write a note");
    app.on_key(Key::Esc);
    assert!(app.mission.as_ref().is_some_and(|m| !m.open), "Esc hides it, the mission goes on");
    settle(&mut app, ready);
    assert!(app.mission.as_ref().is_some_and(|m| m.open), "ready and the user is idle: it opens again");
    app.on_key(Key::Char('6'));
    assert_eq!(app.mission.as_ref().unwrap().tab, Tab::Diff);
    app.on_key(Key::Char('x'));
    assert!(app.mission.is_some(), "one x only asks");
    app.on_key(Key::Down);
    app.on_key(Key::Char('x'));
    assert!(app.mission.is_some(), "another key in between takes the question back");
    app.on_key(Key::Char('x'));
    assert!(app.mission.is_none());
    assert!(!project.file("MISSION-DEMO.md").exists());
    settle(&mut app, |_| copies(state.path()) == 0);
}

#[test]
fn quitting_with_a_mission_open_asks_twice_and_keeps_a_ready_copy() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":mission write a note");
    settle(&mut app, ready);
    app.on_key(Key::Esc);
    app.on_key(Key::Ctrl('d'));
    assert!(!app.quit, "the first Ctrl+D warns");
    type_line(&mut app, "true");
    settle(&mut app, |a| a.running.is_none());
    app.on_key(Key::Ctrl('d'));
    assert!(!app.quit, "a command in between takes the warning back");
    type_line(&mut app, ":q");
    assert!(app.quit, "`:q` is the same");
    let farewell = app.shutdown();
    assert!(farewell[0].contains("stays in"), "{farewell:?}");
    assert_eq!(copies(state.path()), 1, "a ready mission is not thrown away on leaving");
}

#[test]
fn a_folder_without_git_gets_a_local_repository() {
    let (folder, state) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
    std::fs::write(folder.file("trip.md"), "Rome, March\n").unwrap();
    std::fs::write(folder.file(".env"), "TOKEN=x\n").unwrap();
    let mut app = mission_app(state.path(), folder.path());
    type_line(&mut app, ":mission write a note");
    settle(&mut app, ready);
    let m = app.mission.as_ref().unwrap();
    assert!(m.timeline.iter().any(|l| l.row.text().contains("made a local repository")), "the user is told");
    let tracked = Command::new("git").args(["ls-files"]).current_dir(folder.path()).output().unwrap();
    assert_eq!(String::from_utf8_lossy(&tracked.stdout), "trip.md\n", "credentials stay out of the commit");
    let remotes = Command::new("git").args(["remote"]).current_dir(folder.path()).output().unwrap();
    assert!(remotes.stdout.is_empty(), "local only");
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
}

#[test]
fn every_mission_is_archived_and_opens_again() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":mission write a note");
    settle(&mut app, ready);
    let name = app.mission.as_ref().and_then(|m| m.name.clone()).expect("named when the kind is known");
    assert!(name.starts_with("wri_") || name.starts_with("dev_"), "{name}");
    app.on_key(Key::Char('x'));
    app.on_key(Key::Char('x'));
    assert!(app.mission.is_none());
    assert_eq!(archived(state.path()), std::slice::from_ref(&name));
    let report = std::fs::read_to_string(state.path().join("archive").join(&name).join("report.md")).unwrap();
    assert!(report.contains("> write a note") && report.contains("discarded") && report.contains("## Reviews"));

    // F3 opens it again, whole, only to read.
    app.on_key(Key::F(3));
    let m = app.shown().expect("the last mission opens");
    assert_eq!((m.name.as_deref(), m.closed.as_deref()), (Some(name.as_str()), Some("discarded")));
    assert!(!m.findings.is_empty() && !m.diff.is_empty());
    app.on_key(Key::Char('a'));
    app.on_key(Key::Char('6'));
    assert_eq!(app.shown().unwrap().tab, Tab::Diff, "the pages move, nothing else");
    app.on_key(Key::Esc);
    assert!(app.shown().is_none() && !project.file("MISSION-DEMO.md").exists());

    // A new session reads it back from the archive.
    let mut later = mission_app(state.path(), project.path());
    type_line(&mut later, ":missions");
    assert!(screen_text(&later).contains(&name), "{}", screen_text(&later));
    type_line(&mut later, &format!(":missions {name}"));
    let m = later.shown().expect("opened from the archive");
    assert!(m.record.iter().any(|l| l.contains("write a note")) && !m.diff.is_empty());
    later.on_key(Key::Esc);
    type_line(&mut later, ":missions dev_000000");
    assert!(later.shown().is_none() && screen_text(&later).contains("no mission dev_000000"));
}

#[test]
fn a_failed_mission_is_archived_too() {
    // magi does not turn / into a repository: the mission fails and gives the request back.
    let state = PrivateDir::new().unwrap();
    let mut app = mission_app(state.path(), Path::new("/"));
    type_line(&mut app, ":mission fix the login bug");
    settle(&mut app, |a| a.mission.is_none());
    assert!(screen_text(&app).contains("failed"), "{}", screen_text(&app));
    assert_eq!(app.editor.text(), ":m fix the login bug");
    assert_eq!(copies(state.path()), 0);
    let ids = archived(state.path());
    assert!(ids.len() == 1 && ids[0].starts_with("fix_"), "{ids:?}");
    app.on_key(Key::F(3));
    assert!(app.shown().and_then(|m| m.closed.as_deref()).is_some_and(|c| c.starts_with("failed")));
}

#[test]
fn work_disguised_as_a_question_gets_a_hint() {
    let mut app = demo_app();
    type_line(&mut app, "?? build a web app for notes");
    assert!(screen_text(&app).contains("use :m <request>"));
    settle(&mut app, |a| a.node_state.iter().all(|s| *s == NodeState::Idle));
}

/// What the helper, the help and the manual name is there: it never ends up in the shell.
#[test]
fn every_command_in_the_list_exists() {
    for name in magi_app::commands::COMMANDS.iter().flat_map(|c| [c.short().to_string(), c.word()]) {
        // The missions are told by the router (and alone some would start).
        if matches!(magi_router::classify(&name), magi_router::Intent::Shell { .. }) {
            let mut app = demo_app();
            type_line(&mut app, &name);
            assert!(app.running.is_none() && app.deliberation.is_none(), "{name} went to the shell");
        }
    }
}

#[test]
fn the_command_line_knows_what_enter_will_do() {
    let mut app = demo_app();
    let mut mode = |line: &str| {
        app.editor.set(line);
        app.mode()
    };
    assert!(matches!(mode("ls -la"), Mode::Command));
    assert!(matches!(mode("?why"), Mode::Question) && matches!(mode("?? why"), Mode::Question));
    assert!(matches!(mode(":mission x"), Mode::Mission(None)) && matches!(mode(":m x"), Mode::Mission(None)));
    assert!(matches!(mode(":a"), Mode::Mission(Some(Course::Audit))));
    assert!(matches!(mode(":dispatch x"), Mode::Dispatch));
    assert!(matches!(mode(":n x"), Mode::Note { own: false }) && matches!(mode(":p x"), Mode::Note { own: true }));
    assert!(matches!(mode(":notes x"), Mode::Command));
    assert!(matches!(mode("!rm -rf x"), Mode::Bypass));
    assert!(matches!(mode("rm -rf x"), Mode::Risky(_)));
}

#[test]
fn pasted_lines_never_run_by_themselves() {
    let mut app = demo_app();
    app.on_paste("rm -rf a\nrm -rf b\n");
    assert!(app.running.is_none() && app.deliberation.is_none());
    assert_eq!(app.editor.text(), "rm -rf a\nrm -rf b");

    // Konsole and most terminals paste newlines as carriage returns.
    let mut app = demo_app();
    app.on_paste("first line\rsecond line\r\nthird line\r");
    assert_eq!(app.editor.text(), "first line\nsecond line\nthird line", "no line erases the one before");
}

#[test]
fn failures_say_how_they_ended() {
    let mut app = demo_app();
    type_line(&mut app, "exit_code_test() { return 3; }; exit_code_test");
    settle(&mut app, |a| a.running.is_none());
    assert!(screen_text(&app).contains("✕ exit 3"));
}

#[test]
fn a_command_of_the_project_guide_needs_its_approval() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    std::fs::write(
        project.file("MAGI.md"),
        "## Role\nYou keep a library.\n\n## Workflow: Compile\nCommand: `compilekb`\n\nRead raw/, write core/.\n",
    )
    .unwrap();
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":guide");
    let text = screen_text(&app);
    assert!(
        text.contains("not approved") && text.contains("compilekb") && text.contains("Workflow: Compile"),
        "{text}"
    );
    type_line(&mut app, "compilekb raw/book.pdf");
    assert!(app.mission.is_none(), "an approval is needed first");
    assert!(app.running.is_none(), "and it does not go to the shell either");
    assert!(screen_text(&app).contains("which you have not approved"), "{}", screen_text(&app));
    assert_eq!(copies(state.path()), 0);
}
