//! L'app intera senza terminale e senza modelli: tasti simulati, consiglio e
//! SEELE in modalità demo. Possibile perché l'app non dipende dall'interfaccia.

use magi_app::{App, Key, NodeState};
use magi_backends::Backend;
use magi_config::Config;
use magi_council::seele::Seele;
use magi_council::{Node, NodeId, Outcome};
use std::time::{Duration, Instant};

fn demo_app() -> App {
    let cfg = Config::default();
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
