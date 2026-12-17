//! L'app intera senza terminale e senza modelli: tasti simulati, consiglio e
//! SEELE in modalità demo. Possibile perché l'app non dipende dall'interfaccia.

use magi_app::{App, Key, NodeState, Stage};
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

fn demo_app_with(cfg: Config) -> App {
    let timeout = Duration::from_secs(5);
    let nodes = NodeId::ALL.map(|id| Node { id, backend: Backend::Mock, effort: "low".into(), timeout, isolate: true });
    let seele = Seele::new(&cfg.seele, Backend::Mock, timeout, true);
    App::new(cfg, nodes, seele)
}

fn type_line(app: &mut App, line: &str) {
    line.chars().for_each(|c| app.on_key(Key::Char(c)));
    app.on_key(Key::Enter);
}

/// Smista i messaggi finché la condizione non è vera (al massimo 10 secondi).
fn settle(app: &mut App, done: impl Fn(&App) -> bool) {
    let start = Instant::now();
    while !done(app) {
        assert!(start.elapsed() < Duration::from_secs(10), "tempo scaduto");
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
    assert_eq!(app.session.cwd, start, "una riga composta va intera alla shell");
    assert!(app.screen.log.iter().any(|e| e.row.text().contains("vale solo per quella riga")));

    type_line(&mut app, "cd /");
    assert_eq!(app.session.cwd, std::path::PathBuf::from("/"));
    type_line(&mut app, "cd -");
    assert_eq!(app.session.cwd, start, "cd - usa la cartella precedente della sessione");
}

#[test]
fn commands_run_and_history_remembers_them() {
    let mut app = demo_app();
    type_line(&mut app, "echo ciao-magi");
    settle(&mut app, |a| a.running.is_none() && screen_text(a).contains("\nciao-magi"));
    assert_eq!(app.session.last_exit, 0);
    app.on_key(Key::Up);
    assert_eq!(app.editor.text(), "echo ciao-magi");
}

#[test]
fn risky_commands_go_to_the_council_and_s_never_executes() {
    let mut app = demo_app();
    type_line(&mut app, "rm -rf ./cartella-di-prova-magi");
    assert!(app.deliberation.is_some(), "un comando distruttivo apre la deliberazione");
    settle(&mut app, |a| a.deliberation.as_ref().is_some_and(|d| d.outcome.is_some()));
    let d = app.deliberation.as_ref().unwrap();
    assert_eq!(d.outcome, Some(Outcome::Conditional), "in demo: 1 approva, 2 condizionati");
    assert_eq!(d.safer.as_deref(), Some("gio trash ./cartella-di-prova-magi"));

    app.on_key(Key::Char('s'));
    assert!(app.deliberation.is_none());
    assert!(app.running.is_none(), "la versione sicura non parte da sola");
    assert_eq!(app.editor.text(), "gio trash ./cartella-di-prova-magi");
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
    assert!(screen_text(&app).contains("comando annullato"));
}

#[test]
fn answers_offer_a_suggestion_that_tab_inserts() {
    let mut app = demo_app();
    type_line(&mut app, "?? comando per vedere la data");
    settle(&mut app, |a| a.suggestion.is_some());
    assert!(app.suggestion.as_ref().unwrap().held.is_none(), "nessun allarme: niente da trattenere");
    app.on_key(Key::Tab);
    assert_eq!(app.editor.text(), "magi --nodes");
    assert!(app.running.is_none(), "Tab inserisce, non esegue");
}

// ── missioni ────────────────────────────────────────────────────────────────

/// Un repository vero con un primo commit.
fn git_repo() -> PrivateDir {
    let dir = PrivateDir::new().unwrap();
    let git = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=prova", "-c", "user.email=prova@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir.path())
            .output()
            .unwrap();
        assert!(out.status.success(), "git {args:?}");
    };
    git(&["init", "-q"]);
    std::fs::write(dir.file("README.md"), "progetto\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "inizio"]);
    dir
}

/// L'app demo, con le copie delle missioni in una cartella temporanea, dentro `project`.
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

fn copies(state: &Path) -> usize {
    std::fs::read_dir(state).map(|d| d.count()).unwrap_or(0)
}

#[test]
fn a_mission_waits_for_the_user_and_then_applies() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":missione scrivi una nota di prova");
    assert!(app.mission.as_ref().is_some_and(|m| m.open), "la finestra si apre subito");
    settle(&mut app, ready);
    let m = app.mission.as_ref().unwrap();
    assert!(m.report.as_ref().unwrap().clean_approval());
    assert_eq!(m.round, 2, "il revisore demo chiede una modifica, lo scrittore corregge");
    assert!(m.timeline.iter().any(|e| e.row.text().contains("CHIEDE MODIFICHE")));
    assert!(!project.file("MISSIONE-DEMO.md").exists(), "niente nel progetto prima del sì");

    app.on_key(Key::Char('a'));
    assert!(app.mission.is_none());
    let note = std::fs::read_to_string(project.file("MISSIONE-DEMO.md")).unwrap();
    assert!(note.contains("scrivi una nota di prova") && note.contains("Rivisto"));
    assert!(screen_text(&app).contains("applicata"));
    settle(&mut app, |_| copies(state.path()) == 0);
}

#[test]
fn escape_only_hides_a_mission_and_r_discards_it() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":missione scrivi una nota");
    app.on_key(Key::Esc);
    assert!(app.mission.as_ref().is_some_and(|m| !m.open), "Esc nasconde, la missione continua");
    settle(&mut app, ready);
    assert!(app.mission.as_ref().is_some_and(|m| m.open), "pronta e utente libero: si riapre da sola");
    app.on_key(Key::Char('d'));
    assert!(app.mission.as_ref().is_some_and(|m| !m.open), "d chiude la finestra e mostra il diff");
    assert!(screen_text(&app).contains("+# Missione (demo)"), "il diff nella scrollback");
    app.on_key(Key::F(3));
    app.on_key(Key::Char('r'));
    assert!(app.mission.is_none());
    assert!(!project.file("MISSIONE-DEMO.md").exists());
    settle(&mut app, |_| copies(state.path()) == 0);
}

#[test]
fn quitting_with_a_mission_open_asks_twice_and_keeps_a_ready_copy() {
    let (project, state) = (git_repo(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), project.path());
    type_line(&mut app, ":missione scrivi una nota");
    settle(&mut app, ready);
    app.on_key(Key::Esc);
    app.on_key(Key::Ctrl('d'));
    assert!(!app.quit, "il primo Ctrl+D avvisa");
    app.on_key(Key::Ctrl('d'));
    assert!(app.quit);
    let farewell = app.shutdown();
    assert!(farewell[0].contains("resta in"), "{farewell:?}");
    assert_eq!(copies(state.path()), 1, "una missione pronta non si butta uscendo");
}

#[test]
fn missions_need_a_repository() {
    let (outside, state) = (PrivateDir::new().unwrap(), PrivateDir::new().unwrap());
    let mut app = mission_app(state.path(), outside.path());
    type_line(&mut app, ":missione scrivi qualcosa");
    settle(&mut app, |a| a.mission.is_none());
    assert!(screen_text(&app).contains("non riuscita"), "{}", screen_text(&app));
    assert_eq!(copies(state.path()), 0);
}

#[test]
fn work_disguised_as_a_question_gets_a_hint() {
    let mut app = demo_app();
    type_line(&mut app, "?? crea una webapp per le note");
    assert!(screen_text(&app).contains(":missione"));
    settle(&mut app, |a| a.node_state.iter().all(|s| *s == NodeState::Idle));
}
