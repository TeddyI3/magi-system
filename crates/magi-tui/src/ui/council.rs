//! The council panel: the monolith of SEELE, the three nodes as hexagons that
//! light up while they work, the mission in progress and the router's log.

use super::View;
use super::text::{ends, fit, spans, truncate};
use super::widgets::{busy, hexagon, pulse, section, spinner, status_line, verdict_color};
use crate::theme::*;
use magi_app::{Lamp, Mission, NodeState, Stage};
use magi_council::NodeId;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};

pub(super) fn draw(f: &mut Frame, v: &View, area: Rect, air: u16) {
    let block = Block::new().borders(Borders::LEFT).border_style(fg(RULE)).style(Style::new().bg(PANEL));
    let inner = block.inner(area);
    f.render_widget(block, area);
    let inner =
        Rect { x: inner.x + 1, y: inner.y + air, width: inner.width.saturating_sub(2), height: inner.height - air };
    // The mission page already says it all: the card is for when it is hidden.
    let card = v.app.mission.as_ref().is_some_and(|m| !m.open);
    let [title, watcher, _, top, bottom, _, task, log] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(2),
        Constraint::Length(1),
        Constraint::Length(6),
        Constraint::Length(6),
        Constraint::Length(1),
        Constraint::Length(if card { 5 } else { 0 }),
        Constraint::Min(2),
    ])
    .areas(inner);

    f.render_widget(Paragraph::new(section("COUNCIL", "提訴 · 決議", title.width)), title);
    seele(f, v, watcher);
    let wide = 26.min(top.width);
    node(f, v, NodeId::Balthasar, Rect { x: top.x + (top.width - wide) / 2, width: wide, ..top });
    let half = (bottom.width / 2).min(22);
    node(f, v, NodeId::Casper, Rect { width: half, ..bottom });
    node(f, v, NodeId::Melchior, Rect { x: bottom.right() - half, width: half, ..bottom });
    if card {
        mission(f, v, task);
    }
    router_log(f, v, log);
}

/// SEELE: a monolith above the council, dark until an alarm fires.
fn seele(f: &mut Frame, v: &View, area: Rect) {
    let sup = &v.app.supervisor;
    let spin = spinner(v);
    let (state, color) = match sup.lamp {
        _ if !sup.seele.enabled => ("○ disabled".to_string(), DIM),
        Lamp::Asleep => ("◌ asleep".to_string(), DIM),
        Lamp::Reviewing => (format!("{spin} reviewing"), CRIMSON),
        Lamp::Answering => (format!("{spin} answering"), CRIMSON),
        Lamp::Passed => ("異議なし no objection".to_string(), TEAL),
        Lamp::Vetoed => ("拒否 VETO".to_string(), CRIMSON),
    };
    let awake = sup.seele.enabled && sup.lamp != Lamp::Asleep;
    let mono = || Span::styled("▐█▌ ", fg(if awake { CRIMSON } else { RULE }));
    let name = Span::styled("SEELE 01", bold(if awake { CRIMSON } else { SOFT }));
    let width = area.width as usize;
    let vetoes = match sup.vetoes {
        0 => String::new(),
        1 => "1 veto".into(),
        n => format!("{n} vetoes"),
    };
    let model = format!("{} · {}", sup.seele.label(), sup.seele.place_label());
    let lines = vec![
        ends(vec![mono(), name], vec![Span::styled(state, bold(color))], width),
        ends(vec![mono(), Span::styled(model, fg(DIM))], vec![Span::styled(vetoes, fg(DIM))], width),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

fn node(f: &mut Frame, v: &View, id: NodeId, area: Rect) {
    let node = v.app.node(id);
    let state = v.app.node_status(id);
    let role = v.app.mission.as_ref().and_then(|m| m.roles(id));
    let own = node_color(id);
    let (edge, fill) = match state {
        s if busy(s) => (mix(own, TEXT, pulse(v) * 0.4), Some(mix(PANEL, own, 0.10 + pulse(v) * 0.16))),
        NodeState::Voted(verdict) => (verdict_color(verdict), Some(mix(PANEL, verdict_color(verdict), 0.22))),
        NodeState::Error => (RED, Some(mix(PANEL, RED, 0.14))),
        _ => (mix(PANEL, own, 0.65), None),
    };
    let place = match role {
        Some(r) => Line::styled(r, bold(TEXT)),
        None => Line::styled(format!("{} · {}", id.role(), node.backend.place_label()), fg(DIM)),
    };
    let status = match v.app.mission.as_ref().filter(|_| state == NodeState::Idle).and_then(|m| done(m, id)) {
        Some((text, color)) => Line::styled(text, bold(color)),
        None => status_line(v, id),
    };
    let content =
        vec![Line::styled(id.title(), bold(own)), Line::styled(node.backend.label(), fg(SOFT)), place, status];
    f.render_widget(Paragraph::new(hexagon(area.width as usize, edge, fill, content)), area);
}

/// What a node has done for the mission, once its part is over.
fn done(m: &Mission, id: NodeId) -> Option<(String, Color)> {
    let crew = &m.casting.as_ref()?.crew;
    if crew.reviewer.id == id
        && let Some(v) = m.verdict()
    {
        return Some((format!("{} {}", v.kanji(), v.label().to_lowercase()), super::mission::verdict_color(v)));
    }
    if crew.writer.id == id && m.stage > Stage::Writing {
        return Some(("✓ written".into(), TEAL));
    }
    if crew.planner.as_ref().is_some_and(|n| n.id == id) && m.plan.is_some() {
        return Some(("✓ planned".into(), TEAL));
    }
    (crew.writer.id == id || crew.reviewer.id == id).then(|| ("○ waiting".into(), DIM))
}

/// The mission in progress, when its page is hidden.
fn mission(f: &mut Frame, v: &View, area: Rect) {
    let Some(m) = &v.app.mission else { return };
    let width = area.width as usize;
    let what = match m.stage {
        Stage::Ready => Span::styled("ready: your decision", bold(AMBER)),
        s => Span::styled(format!("{} {}", spinner(v), super::mission::doing(s)), bold(TEAL)),
    };
    let time = Span::styled(super::mission::clock(m.elapsed()), fg(DIM));
    let lines = vec![
        section("MISSION", &format!("#{:04}", m.id), area.width),
        ends(vec![what], vec![time], width),
        super::mission::steps(v, m, true),
        Line::styled(truncate(&m.brief, width), fg(DIM)),
    ];
    f.render_widget(Paragraph::new(lines), area);
}

fn router_log(f: &mut Frame, v: &View, area: Rect) {
    let log = &v.app.screen.log;
    let mut items = vec![section("LOG", "", area.width)];
    let room = area.height.saturating_sub(1) as usize;
    for entry in log.iter().skip(log.len().saturating_sub(room)) {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M ").to_string();
        let mut line = vec![Span::styled(time, fg(DIM))];
        line.extend(spans(&entry.row.segs));
        items.push(fit(Line::from(line), area.width as usize));
    }
    f.render_widget(Paragraph::new(items), area);
}
