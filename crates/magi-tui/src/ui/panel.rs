//! Il pannello del consiglio: il monolite di SEELE, i tre esagoni, il carico
//! della sessione, la missione in corso e il registro del router.

use super::View;
use super::widgets::{bar, busy, hexagon, line, spinner, status_line, truncate};
use crate::theme::*;
use magi_app::{Lamp, Stage};
use magi_council::NodeId;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use unicode_width::UnicodeWidthStr;

pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) {
    let block =
        Block::new().borders(Borders::LEFT).border_style(Style::new().fg(RULE)).style(Style::new().bg(PANEL_DEEP));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let inner = Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner };

    let mission_rows = if v.app.mission.is_some() { 5 } else { 0 };
    let [title, watcher, top, bottom, _, stats, task, log] = Layout::vertical([
        Constraint::Length(2),
        Constraint::Length(3),
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Length(5),
        Constraint::Length(mission_rows),
        Constraint::Min(3),
    ])
    .areas(inner);

    let t = Line::from(vec![
        Span::styled("CONSIGLIO", Style::new().fg(AMBER).add_modifier(Modifier::BOLD)),
        Span::styled("  提訴 · 決議", Style::new().fg(DIM)),
    ]);
    f.render_widget(Paragraph::new(t), title);
    seele(f, v, watcher);

    let hw = 24.min(top.width);
    node_hex(f, v, NodeId::Balthasar, Rect { x: top.x + (top.width - hw) / 2, width: hw, ..top });
    let bw = (bottom.width.saturating_sub(2) / 2).min(22);
    let gap = bottom.width.saturating_sub(bw * 2);
    node_hex(f, v, NodeId::Casper, Rect { width: bw, ..bottom });
    node_hex(f, v, NodeId::Melchior, Rect { x: bottom.x + bw + gap, width: bw, ..bottom });

    load(f, v, stats);
    mission(f, v, task);
    router_log(f, v, log);
}

/// La missione in corso, in quattro righe: F3 la apre.
fn mission(f: &mut Frame, v: &View, area: Rect) {
    let Some(m) = &v.app.mission else { return };
    let secs = m.started.elapsed().as_secs();
    let spin = spinner(v);
    let (who, what) = match m.stage {
        Stage::Preparing => (String::new(), format!("{spin} prepara la copia")),
        Stage::Writing => (m.crew.writer.id.name().to_string(), format!("{spin} ✎ scrive · {} file", m.files.len())),
        Stage::Reviewing => (m.crew.reviewer.id.name().to_string(), format!("{spin} ◎ rivede")),
        Stage::Supervising => ("SEELE".to_string(), format!("{spin} esamina il diff")),
        Stage::Ready => (String::new(), m.report.as_ref().map(|r| r.stat()).unwrap_or_default()),
    };
    let hint = if m.running() { "F3 per seguirla" } else { "pronta · F3 per decidere" };
    let lines = vec![
        Line::from(vec![
            Span::styled(format!("MISSIONE #{:04}", m.id), Style::new().fg(AMBER).add_modifier(Modifier::BOLD)),
            Span::styled(
                format!("  giro {}/{} · {:02}:{:02}", m.round.max(1), m.crew.rounds, secs / 60, secs % 60),
                Style::new().fg(DIM),
            ),
        ]),
        Line::from(vec![
            Span::styled(format!("{who} "), Style::new().fg(TEXT).add_modifier(Modifier::BOLD)),
            Span::styled(what, Style::new().fg(if m.running() { AMBER } else { TEAL })),
        ]),
        Line::styled(truncate(&format!("«{}»", m.brief), area.width as usize), Style::new().fg(DIM)),
        Line::styled(hint, Style::new().fg(if m.running() { DIM } else { AMBER }).add_modifier(Modifier::BOLD)),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

/// SEELE: un monolite sopra il consiglio, spento finché non scatta un allarme.
fn seele(f: &mut Frame, v: &View, area: Rect) {
    let sup = &v.app.supervisor;
    let spin = spinner(v);
    let (state, color) = match sup.lamp {
        _ if !sup.seele.enabled => ("○ disattivato".to_string(), DIM),
        Lamp::Asleep => ("◌ dorme".to_string(), DIM),
        Lamp::Reviewing => (format!("{spin} esamina"), CRIMSON),
        Lamp::Answering => (format!("{spin} risponde"), CRIMSON),
        Lamp::Passed => ("異議なし".to_string(), TEAL),
        Lamp::Vetoed => ("拒否 VETO".to_string(), CRIMSON),
    };
    let awake = sup.seele.enabled && sup.lamp != Lamp::Asleep;
    let mono = Style::new().fg(if awake { CRIMSON } else { RULE });
    let name = Style::new().fg(if awake { CRIMSON } else { DIM }).add_modifier(Modifier::BOLD);
    let title = "SEELE 01 · SOUND ONLY";
    let pad = (area.width as usize).saturating_sub(4 + title.width() + state.width());
    let lines = vec![
        Line::from(vec![
            Span::styled("▐█▌ ", mono),
            Span::styled(title, name),
            Span::raw(" ".repeat(pad)),
            Span::styled(state, Style::new().fg(color).add_modifier(Modifier::BOLD)),
        ]),
        Line::from(vec![
            Span::styled("▐█▌ ", mono),
            Span::styled(
                format!("{} · {} · veti {}", sup.seele.label(), sup.seele.place_label(), sup.vetoes),
                Style::new().fg(DIM),
            ),
        ]),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

fn node_hex(f: &mut Frame, v: &View, id: NodeId, area: Rect) {
    let node = v.app.node(id);
    let busy = busy(v.app.node_status(id));
    let color = node_color(id);
    let content = vec![
        Line::styled(id.title(), Style::new().fg(color).add_modifier(Modifier::BOLD)),
        Line::styled(node.backend.label(), Style::new().fg(SOFT)),
        Line::styled(format!("{} · {}", id.role(), node.backend.place_label()), Style::new().fg(DIM)),
        status_line(v, id),
    ];
    let edge = if busy && (v.tick / 4).is_multiple_of(2) { AMBER } else { color };
    f.render_widget(Paragraph::new(hexagon(area.width as usize, edge, content)), area);
}

fn load(f: &mut Frame, v: &View, area: Rect) {
    let (app, u) = (v.app, &v.app.usage);
    let spent = if app.cfg.budget_usd > 0.0 { (u.spent_usd / app.cfg.budget_usd).min(1.0) } else { 0.0 };
    let local = u.local_share().unwrap_or(100) as f64 / 100.0;
    let busy = NodeId::ALL.iter().filter(|id| busy(app.node_status(**id))).count();
    let lines = vec![
        Line::styled("CARICO", Style::new().fg(DIM)),
        bar("stima", spent, AMBER, format!("${:.3}", u.spent_usd), area.width),
        bar("locale", local, TEAL, format!("{} chiamate", u.calls_local + u.calls_cloud), area.width),
        bar(
            "attivi",
            busy as f64 / 3.0,
            VIOLET,
            if app.running.is_some() { "cmd in corso".into() } else { "—".into() },
            area.width,
        ),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

fn router_log(f: &mut Frame, v: &View, area: Rect) {
    let log = &v.app.screen.log;
    let mut items = vec![Line::styled("REGISTRO ROUTER", Style::new().fg(DIM))];
    let room = area.height.saturating_sub(1) as usize;
    for entry in log.iter().skip(log.len().saturating_sub(room)) {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M:%S").to_string();
        let mut spans = vec![Span::styled(format!("{time} "), Style::new().fg(DIM))];
        spans.extend(line(&entry.row).spans);
        items.push(Line::from(spans));
    }
    f.render_widget(Paragraph::new(items), area);
}
