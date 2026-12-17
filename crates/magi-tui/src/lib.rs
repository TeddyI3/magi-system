//! L'interfaccia nel terminale: traduce i tasti di Crossterm per l'app,
//! disegna con Ratatui ciò che l'app descrive, e cede il terminale reale ai
//! programmi interattivi. È l'unico crate che conosce la libreria grafica.
//!
//! - `keys`: tasti di Crossterm → [`magi_app::Key`]
//! - `theme`: palette e inchiostri → colori
//! - `ui`: il disegno (terminale, pannello, finestra di deliberazione)

mod keys;
mod theme;
mod ui;

use anyhow::Result;
use magi_app::App;
use magi_app::view::{Ink, Row, Seg};
use magi_backends::Probe;
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::{execute, terminal};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Cosa mostrare all'avvio sulla configurazione.
pub struct Startup<'a> {
    pub config_path: Option<&'a Path>,
    pub config_error: Option<&'a str>,
    pub warnings: &'a [String],
    pub probe: &'a Probe,
}

pub fn banner(app: &mut App, s: &Startup) {
    app.screen.push(Row::new(vec![
        Seg::new("MAGI ", Ink::Accent),
        Seg::new("三賢者 ", Ink::Alert),
        Seg::new(format!("shell {} — il consiglio è riunito", env!("CARGO_PKG_VERSION")), Ink::Muted),
    ]));
    app.show_nodes();
    let screen = &mut app.screen;
    match (s.config_error, s.config_path) {
        (Some(e), _) => screen.say(format!("magi.toml non valido, uso i valori predefiniti: {e}"), Ink::Alert),
        (None, Some(p)) => screen.say(format!("configurazione: {}", p.display()), Ink::Muted),
        (None, None) => {}
    }
    for w in s.warnings {
        screen.say(format!("attenzione: {w}"), Ink::Accent);
    }
    if s.probe.programs.is_empty() {
        screen.say("nessuna CLI trovata (claude, codex, agy, ollama): modalità demo con regole locali.", Ink::Accent);
    } else {
        screen.say(format!("CLI trovate: {}", s.probe.programs.join(", ")), Ink::Muted);
    }
    screen.say(
        "?? domanda → chiedi al consiglio · :missione richiesta → uno scrive, un altro rivede · !cmd · :aiuto",
        Ink::Muted,
    );
    screen.push(Row::blank());
    screen.log(vec![Seg::new("sessione avviata", Ink::Soft)]);
}

/// La shell nel terminale. `stop` diventa vero se magi riceve un segnale di
/// chiusura (terminale chiuso, `kill`): si esce in ordine, fermando le CLI.
pub fn run(mut app: App, stop: Arc<AtomicBool>) -> Result<()> {
    let mut term = ratatui::init();
    let result = event_loop(&mut term, &mut app, &stop);
    // Una missione in corso viene annullata e la sua copia tolta prima di uscire.
    let farewell = app.shutdown();
    ratatui::restore();
    for line in farewell {
        eprintln!("{line}");
    }
    result
}

fn event_loop(term: &mut ratatui::DefaultTerminal, app: &mut App, stop: &AtomicBool) -> Result<()> {
    // Il contatore delle animazioni è stato dell'interfaccia, non dell'app.
    let mut tick: u64 = 0;
    loop {
        term.draw(|f| ui::draw(f, app, tick))?;
        if event::poll(Duration::from_millis(50))?
            && let Event::Key(k) = event::read()?
            && k.kind == KeyEventKind::Press
            && let Some(key) = keys::translate(k)
        {
            app.on_key(key);
        }
        app.drain();
        tick = tick.wrapping_add(1);

        if let Some(cmd) = app.pending_direct.take() {
            hand_over(term, app, &cmd)?;
        }
        if app.quit || stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}

/// Cede il terminale reale a un programma interattivo e lo riprende dopo.
fn hand_over(term: &mut ratatui::DefaultTerminal, app: &mut App, cmd: &str) -> Result<()> {
    terminal::disable_raw_mode()?;
    execute!(std::io::stdout(), terminal::LeaveAlternateScreen)?;
    let s = &app.session;
    let code = magi_shell::run_direct(&app.cfg.shell, cmd, &s.cwd, &s.env);
    execute!(std::io::stdout(), terminal::EnterAlternateScreen)?;
    terminal::enable_raw_mode()?;
    // Ridisegno completo; se il terminale non risponde alla richiesta della
    // posizione del cursore, pulisce lo schermo a mano.
    if term.clear().is_err() {
        execute!(std::io::stdout(), terminal::Clear(terminal::ClearType::All))?;
    }
    app.after_direct(cmd, code);
    Ok(())
}
