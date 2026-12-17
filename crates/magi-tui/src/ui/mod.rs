//! Il disegno. Legge lo stato dell'[`App`] e non lo modifica mai.
//!
//! - `terminal`: scrollback, suggerimento, riga di comando
//! - `panel`: il consiglio (SEELE, esagoni, carico, registro)
//! - `modal`: la finestra di deliberazione
//! - `mission`: la finestra della missione
//! - `widgets`: esagoni, barre, stati dei nodi, conversione delle righe

mod mission;
mod modal;
mod panel;
mod terminal;
mod widgets;

use crate::theme::*;
use magi_app::{App, Lamp, Stage};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};
use unicode_width::UnicodeWidthStr;

/// Sotto questa larghezza il pannello del consiglio non entra.
const PANEL_MIN_WIDTH: u16 = 100;
const PANEL_WIDTH: u16 = 48;

/// Ciò che serve a disegnare: lo stato dell'app e il contatore delle animazioni.
pub(crate) struct View<'a> {
    pub app: &'a App,
    pub tick: u64,
}

pub fn draw(f: &mut Frame, app: &App, tick: u64) {
    let v = View { app, tick };
    let area = f.area();
    f.render_widget(Block::new().style(Style::new().bg(BG).fg(TEXT)), area);
    let [head, body, foot] =
        Layout::vertical([Constraint::Length(1), Constraint::Min(5), Constraint::Length(1)]).areas(area);
    header(f, app, head);
    footer(f, app, foot);

    let side = app.screen.show_council && body.width >= PANEL_MIN_WIDTH;
    let [main, side_area] = if side {
        Layout::horizontal([Constraint::Min(40), Constraint::Length(PANEL_WIDTH)]).areas(body)
    } else {
        [body, Rect::default()]
    };
    terminal::draw(f, app, main);
    if side {
        panel::draw(f, &v, side_area);
    }
    if app.deliberation.is_some() {
        modal::draw(f, &v, area);
    } else if app.mission.as_ref().is_some_and(|m| m.open) {
        mission::draw(f, &v, area);
    }
}

fn header(f: &mut Frame, app: &App, area: Rect) {
    let badge = |text: &'static str, bg| Span::styled(text, Style::new().bg(bg).fg(INK).add_modifier(Modifier::BOLD));
    let state = if matches!(app.supervisor.lamp, Lamp::Reviewing | Lamp::Answering) {
        badge(" SEELE 審査 ", CRIMSON)
    } else if app.deliberation.is_some() {
        badge(" 審議中 DELIBERAZIONE ", RED)
    } else if let Some(m) = &app.mission {
        if m.stage == Stage::Ready { badge(" 任務 PRONTA · F3 ", AMBER) } else { badge(" 任務 MISSIONE ", TEAL) }
    } else if app.running.is_some() {
        badge(" IN ESECUZIONE ", TEAL)
    } else {
        Span::styled(" NORMALE ", Style::new().fg(AMBER).add_modifier(Modifier::BOLD))
    };
    let local = app.usage.local_share().map(|p| format!("{p}% locale")).unwrap_or_else(|| "—".into());
    let line = Line::from(vec![
        Span::styled(" MAGI ", Style::new().fg(AMBER).add_modifier(Modifier::BOLD)),
        Span::styled("三賢者 ", Style::new().fg(RED).add_modifier(Modifier::BOLD)),
        Span::styled(format!("shell v{}  ", env!("CARGO_PKG_VERSION")), Style::new().fg(DIM)),
        Span::styled("stima ", Style::new().fg(DIM)),
        Span::styled(format!("${:.3}/${:.2}  ", app.usage.spent_usd, app.cfg.budget_usd), Style::new().fg(TEXT)),
        Span::styled("mix ", Style::new().fg(DIM)),
        Span::styled(format!("{local}  "), Style::new().fg(TEAL)),
        state,
    ]);
    f.render_widget(Paragraph::new(line).style(Style::new().bg(PANEL)), area);
}

fn footer(f: &mut Frame, app: &App, area: Rect) {
    let mission = app.mission.as_ref();
    let keys = if app.deliberation.is_some() {
        " s versione sicura   y esegui comunque   n/Esc annulla"
    } else if let Some(m) = mission.filter(|m| m.open) {
        match &m.report {
            None => " x annulla la missione   Esc nascondi (continua sotto)",
            Some(r) if r.clean_approval() => " a applica   d diff   t tieni la copia   r scarta   Esc nascondi",
            Some(_) => " ! applica comunque   d diff   t tieni la copia   r scarta   Esc nascondi",
        }
    } else if mission.is_some() {
        " F3 missione   F2 consiglio   ?? chiedi   !cmd diretto   Tab suggerimento   :aiuto   Ctrl+D esci"
    } else {
        " F2 consiglio   ?? chiedi   :missione   !cmd diretto   Tab suggerimento   :nodi   :aiuto   Ctrl+D esci"
    };
    let live = app.nodes.iter().filter(|n| !n.backend.is_mock()).count();
    let right = format!("MAGI · {live}/3 nodi · SEELE {} ", app.supervisor.seele.label());
    let pad = (area.width as usize).saturating_sub(keys.width() + right.width());
    let line = Line::from(vec![Span::raw(keys), Span::raw(" ".repeat(pad)), Span::raw(right)]);
    f.render_widget(Paragraph::new(line).style(Style::new().bg(AMBER).fg(INK).add_modifier(Modifier::BOLD)), area);
}
