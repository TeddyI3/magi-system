//! The interface in the terminal: it translates Crossterm's keys for the app, draws
//! with Ratatui what the app describes, and hands the real terminal over to
//! interactive programs. It is the only crate that knows the graphics library.
//!
//! - `input`: the keyboard, in a thread of its own
//! - `copy`: the text by itself, on the terminal's own screen, to select and copy it
//! - `keys`: Crossterm keys → [`magi_app::Key`]
//! - `meters`: the video memory, for the LOAD box
//! - `theme`: palette and inks → colours
//! - `ui`: the drawing (transcript, command line, council, vote, mission, help)

mod copy;
mod input;
mod keys;
mod meters;
mod theme;
mod ui;

use anyhow::Result;
use magi_app::App;
use magi_app::view::{Ink, Role, Row, Seg};
use magi_backends::Probe;
use ratatui::Terminal;
use ratatui::backend::Backend;
use ratatui::crossterm::event::{DisableBracketedPaste, EnableBracketedPaste, Event, KeyEventKind};
use ratatui::crossterm::{execute, terminal};
use std::io::Write;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// What to show at startup about the configuration.
pub struct Startup<'a> {
    pub config_path: Option<&'a Path>,
    pub config_error: Option<&'a str>,
    pub warnings: &'a [String],
    pub probe: &'a Probe,
}

pub fn banner(app: &mut App, s: &Startup) {
    app.screen.push(
        Row::new(vec![
            Seg::new("MAGI ", Ink::Accent).bold(),
            Seg::new("三賢者", Ink::Alert).bold(),
            Seg::new(format!("  {} · the council is in session", env!("CARGO_PKG_VERSION")), Ink::Muted),
        ])
        .gutter(Ink::Accent),
    );
    app.screen.push(Row::blank());
    app.show_nodes();
    app.screen.push(Row::blank());
    let screen = &mut app.screen;
    match (s.config_error, s.config_path) {
        (Some(e), _) => {
            screen.push(Row::one(format!("invalid magi.toml, using the defaults: {e}"), Ink::Alert).gutter(Ink::Alert))
        }
        (None, Some(p)) => screen.say(format!("configuration: {}", p.display()), Ink::Muted),
        (None, None) => {}
    }
    for w in s.warnings {
        screen.push(Row::one(format!("warning: {w}"), Ink::Accent).gutter(Ink::Accent));
    }
    if s.probe.programs.is_empty() {
        screen.push(
            Row::one("no CLI found (claude, codex, agy, ollama): demo mode, with local rules", Ink::Accent)
                .gutter(Ink::Accent),
        );
    }
    for (key, what) in [
        ("?? request", "an answer, a command to run, or work: METATRON tells which"),
        (":mission work", "the archangels make it in a copy, then you decide"),
        (":test  :audit", "try something, or look for its holes: a report"),
        ("F1", "everything else"),
    ] {
        screen.push(Row::new(vec![Seg::new(format!("{key:<16}"), Ink::Accent), Seg::new(what, Ink::Soft)]).hang(16));
    }
    // The greeting is not something to copy.
    screen.rows.iter_mut().for_each(|r| r.role = Role::Note);
    screen.log(vec![Seg::new("session started", Ink::Soft)]);
}

/// The shell in the terminal. `stop` becomes true when magi receives a closing
/// signal (terminal closed, `kill`): it leaves in order, stopping the CLIs.
pub fn run(mut app: App, stop: Arc<AtomicBool>) -> Result<()> {
    let mut term = ratatui::init();
    // Pasted text arrives whole: its newlines must not press Enter.
    let _ = execute!(std::io::stdout(), EnableBracketedPaste);
    let result = event_loop(&mut term, &mut app, &stop);
    // A running mission is cancelled and its copy removed before leaving.
    let farewell = app.shutdown();
    let _ = execute!(std::io::stdout(), DisableBracketedPaste);
    // The terminal may be gone: what cannot be written is not an error.
    let _ = ratatui::try_restore();
    for line in farewell {
        let _ = writeln!(std::io::stderr(), "{line}");
    }
    result
}

fn event_loop(term: &mut ratatui::DefaultTerminal, app: &mut App, stop: &AtomicBool) -> Result<()> {
    // The animation counter belongs to the interface, not to the app.
    let start = Instant::now();
    let mut meters = meters::Meters::default();
    let keyboard = input::Keyboard::start();
    loop {
        meters.refresh();
        let tick = (start.elapsed().as_millis() / 50) as u64;
        let mut limits = ui::Limits::default();
        term.draw(|f| limits = ui::draw(f, app, tick, &meters))?;
        app.clamp_scroll(limits.transcript, limits.mission);
        // Everything already typed goes in before the next drawing.
        let mut wait = Duration::from_millis(50);
        while app.pending_direct.is_none() && app.pending_copy.is_none() && !app.quit {
            let Some(e) = keyboard.next(wait)? else { break };
            match e {
                Event::Key(k) if k.kind == KeyEventKind::Press => {
                    if let Some(key) = keys::translate(k) {
                        app.on_key(key);
                    }
                }
                Event::Paste(text) => app.on_paste(&text),
                _ => {}
            }
            wait = Duration::ZERO;
        }
        app.drain();

        if let Some(cmd) = app.pending_direct.take() {
            keyboard.lend(|| hand_over(term, app, &cmd))?;
        }
        if let Some(plain) = app.pending_copy.take() {
            copy::show(&plain, &keyboard, stop)?;
            redraw(term)?;
        }
        if app.quit || stop.load(Ordering::Relaxed) {
            return Ok(());
        }
    }
}

/// After somebody else used the screen: it is cleared, and the next drawing starts from
/// nothing. `Terminal::clear` would first ask the terminal where the cursor is, and one that
/// does not answer keeps it waiting for two seconds and leaves the page half drawn.
fn redraw<B: Backend>(term: &mut Terminal<B>) -> Result<(), B::Error> {
    term.backend_mut().clear()?;
    term.swap_buffers();
    Ok(())
}

/// Hands the real terminal over to an interactive program and takes it back afterwards.
fn hand_over(term: &mut ratatui::DefaultTerminal, app: &mut App, cmd: &str) -> Result<()> {
    terminal::disable_raw_mode()?;
    execute!(std::io::stdout(), DisableBracketedPaste, terminal::LeaveAlternateScreen)?;
    let s = &app.session;
    let code = magi_shell::run_direct(&app.cfg.shell, cmd, &s.cwd, &s.env);
    execute!(std::io::stdout(), terminal::EnterAlternateScreen, EnableBracketedPaste)?;
    terminal::enable_raw_mode()?;
    redraw(term)?;
    app.after_direct(cmd, code);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;
    use ratatui::widgets::Paragraph;

    #[test]
    fn after_somebody_else_used_the_screen_the_whole_page_is_drawn() {
        let mut term = Terminal::new(TestBackend::new(9, 1)).unwrap();
        let page = |term: &mut Terminal<TestBackend>| {
            term.draw(|f| f.render_widget(Paragraph::new("same page"), f.area())).unwrap();
        };
        page(&mut term);
        redraw(&mut term).unwrap();
        term.backend().assert_buffer_lines(["         "]);
        page(&mut term);
        term.backend().assert_buffer_lines(["same page"]);
    }
}
