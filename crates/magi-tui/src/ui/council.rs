//! The council panel: the box of SEELE with its monolith, the three nodes as
//! hexagons that light up while they work, the load, the mission in progress and
//! the router's log.

use super::View;
use super::text::{ends, fit, spans, truncate};
use super::widgets::{Hue, boxed, busy, hexagon, plate, pulse, spaced, spinner, verdict_color};
use crate::theme::*;
use magi_app::{Lamp, Mission, NodeState, Stage};
use magi_council::NodeId;
use magi_mission::Verdict;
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
    // The mission page already says it all: the box is for when it is hidden.
    let card = v.app.mission.as_ref().is_some_and(|m| !m.open);
    let bars = 2 + v.meters.vram.is_some() as u16;
    let mut room = inner.height.saturating_sub(17 + 4);
    let mut take = |wanted: bool, rows: u16| {
        let rows = if wanted && room >= rows { rows } else { 0 };
        room -= rows;
        rows
    };
    let task_rows = take(card, 5);
    let load_rows = take(true, bars + 2);
    let gap = take(true, 1);
    let between = take(true, 1);
    let [title, watcher, top, _, bottom, _, load_area, task, log] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(4),
        Constraint::Length(6),
        Constraint::Length(between),
        Constraint::Length(6),
        Constraint::Length(gap),
        Constraint::Length(load_rows),
        Constraint::Length(task_rows),
        Constraint::Min(2),
    ])
    .areas(inner);

    let head = ends(
        vec![Span::styled(spaced("COUNCIL"), bold(AMBER))],
        vec![Span::styled("提訴 · 決議", bold(DIM))],
        title.width as usize,
    );
    f.render_widget(Paragraph::new(head), title);
    seele(f, v, watcher);
    let half = bottom.width / 2;
    node(f, v, NodeId::Balthasar, Rect { x: top.x + (top.width - half) / 2, width: half, ..top });
    node(f, v, NodeId::Casper, Rect { width: half, ..bottom });
    node(f, v, NodeId::Melchior, Rect { x: bottom.right() - half, width: half, ..bottom });
    if load_rows > 0 {
        load(f, v, load_area);
    }
    if task_rows > 0 {
        mission(f, v, task);
    }
    router_log(f, v, log);
}

/// SEELE: a black monolith in a crimson box, dark until an alarm fires.
fn seele(f: &mut Frame, v: &View, area: Rect) {
    let sup = &v.app.supervisor;
    let spin = spinner(v);
    let (state, color) = match sup.lamp {
        _ if !sup.seele.enabled => ("○ DISABLED".to_string(), DIM),
        Lamp::Asleep => ("◌ ASLEEP".to_string(), DIM),
        Lamp::Reviewing => (format!("{spin} REVIEWING"), CRIMSON),
        Lamp::Answering => (format!("{spin} ANSWERING"), CRIMSON),
        Lamp::Passed => ("異議なし PASS".to_string(), TEAL),
        Lamp::Vetoed => ("拒否 VETO".to_string(), CRIMSON),
    };
    let working = sup.seele.enabled && matches!(sup.lamp, Lamp::Reviewing | Lamp::Answering);
    let awake = sup.seele.enabled && sup.lamp != Lamp::Asleep;
    let fill = mix(PANEL, CRIMSON, if working { 0.10 + pulse(v) * 0.12 } else { 0.04 });
    let inner = plate(f, area, if awake { CRIMSON } else { mix(PANEL, CRIMSON, 0.45) }, fill);
    let width = inner.width as usize;
    // The monolith: 音声, "sound", under its number.
    let slab = |s: &'static str| {
        Span::styled(s, bold(Color::Rgb(0, 0, 0)).bg(if awake { CRIMSON } else { mix(PANEL, CRIMSON, 0.7) }))
    };
    let vetoes = match sup.vetoes {
        1 => "1 veto".to_string(),
        n => format!("{n} vetoes"),
    };
    let mut model = format!("  supervisor · {} · {} · {vetoes}", sup.seele.label(), sup.seele.place_label());
    if model.chars().count() + 4 > width {
        model = model.replacen("supervisor · ", "", 1);
    }
    let name = if width >= 36 { "  SEELE · SOUND ONLY" } else { "  SEELE" };
    let lines = vec![
        ends(vec![slab(" 01 "), Span::styled(name, bold(CRIMSON))], vec![Span::styled(state, bold(color))], width),
        fit(Line::from(vec![slab("音声"), Span::styled(model, fg(DIM))]), width),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

fn node(f: &mut Frame, v: &View, id: NodeId, area: Rect) {
    let node = v.app.node(id);
    let state = v.app.node_status(id);
    let angels = v.app.mission.as_ref().map(|m| m.angels_of(id)).unwrap_or_default();
    let own = node_color(id);
    let (edge, fill) = match state {
        s if busy(s) => (mix(own, TEXT, pulse(v) * 0.5), mix(PANEL, own, 0.08 + pulse(v) * 0.10)),
        NodeState::Voted(verdict) => (verdict_color(verdict), mix(PANEL, verdict_color(verdict), 0.11)),
        NodeState::Error => (RED, mix(PANEL, RED, 0.14)),
        // At rest the outline is a little darker, so that work lights it up.
        _ => (mix(PANEL, own, 0.7), mix(PANEL, own, 0.05)),
    };
    let spin = spinner(v);
    let at_work = |what: &str| Line::styled(format!("{spin} {what}"), bold(TEXT));
    let status = match state {
        NodeState::Idle => match v.app.mission.as_ref().and_then(|m| done(m, id)) {
            Some((text, color)) => Line::styled(text, bold(color)),
            None => Line::styled("○ STANDBY".to_string(), fg(DIM)),
        },
        NodeState::Thinking => at_work("THINKING"),
        NodeState::Voting => at_work("VOTING"),
        NodeState::Playing(angel) => {
            let verb = v.app.mission.as_ref().map_or(angel.doing(), |m| m.verb(angel));
            at_work(&verb.to_uppercase())
        }
        NodeState::Voted(x) => Line::styled(format!("{} {}", x.kanji(), x.label()), bold(verdict_color(x))),
        NodeState::Error => Line::styled("✕ ERROR", bold(RED)),
    };
    // In a mission a node is the archangel it is playing, or the ones it supplies.
    let names = angels.iter().map(|a| a.name()).collect::<Vec<_>>().join(" · ");
    let role = match (state, angels.len()) {
        (NodeState::Playing(angel), _) => Line::styled(angel.name(), bold(TEXT)),
        (_, 0) => Line::styled(id.role(), fg(SOFT)),
        (_, n) if names.chars().count() + 4 > area.width as usize => Line::styled(format!("{n} archangels"), fg(TEXT)),
        _ => Line::styled(names, fg(TEXT)),
    };
    let cli = Line::styled(node.backend.label(), fg(DIM));
    let content = vec![Line::styled(id.title(), bold(own)), role, status, cli];
    let hue = Hue { edge, fill, behind: PANEL };
    f.render_widget(Paragraph::new(hexagon(area.width as usize, 6, hue, content)), area);
}

/// What a node has done for the mission: its ruling, or the last thing it finished.
fn done(m: &Mission, id: NodeId) -> Option<(String, Color)> {
    if let Some(v) = m.verdict_of(id) {
        // "ASKS FOR CHANGES" does not fit in a hexagon.
        let label = if v == Verdict::Changes { "CHANGES" } else { v.label() };
        return Some((format!("{} {label}", v.kanji()), super::mission::verdict_color(v)));
    }
    if let Some(a) = m.agents.iter().rev().find(|a| a.node == id && !a.at_work()) {
        return Some(if a.error.is_some() {
            (format!("✕ {}", a.angel.name()), RED)
        } else {
            (format!("✓ {}", super::mission::did(m, a.angel).to_uppercase()), TEAL)
        });
    }
    (!m.angels_of(id).is_empty()).then(|| ("○ WAITING".into(), DIM))
}

/// The video memory (a local model lives there), the share of local calls, who is at work.
fn load(f: &mut Frame, v: &View, area: Rect) {
    let inner = boxed(f, area, "LOAD", RULE, PANEL);
    let width = inner.width as usize;
    let bar = |name: &str, ratio: f64, color: Color, note: String| {
        let track = width.saturating_sub(10 + 14);
        let full = ((ratio.clamp(0.0, 1.0) * track as f64).round() as usize).min(track);
        Line::from(vec![
            Span::styled(format!("{name:<10}"), fg(SOFT)),
            Span::styled("━".repeat(full), fg(color)),
            Span::styled("━".repeat(track - full), fg(mix(PANEL, TEXT, 0.12))),
            Span::styled(format!("{note:>14}"), fg(SOFT)),
        ])
    };
    let mut lines = Vec::new();
    if let Some(m) = v.meters.vram {
        let gb = |b: u64| b as f64 / (1u64 << 30) as f64;
        let note = format!("{:.1}/{:.0} GB", gb(m.used), gb(m.total));
        lines.push(bar("VRAM", m.used as f64 / m.total as f64, AMBER, note));
    }
    let u = &v.app.usage;
    let calls = u.calls_local + u.calls_cloud;
    let share = u.local_share().unwrap_or(0);
    let note = if calls == 0 { "no calls".into() } else { format!("{share}% of {calls}") };
    lines.push(bar("Local", share as f64 / 100.0, VIOLET, note));
    // In a mission the archangels count, otherwise the nodes that think or vote.
    let (at_work, of) = match v.app.mission.as_ref().filter(|m| m.running()) {
        Some(m) => (m.at_work().count(), v.app.cfg.angels.bounded().at_once as usize),
        None => (NodeId::ALL.iter().filter(|id| busy(v.app.node_status(**id))).count(), 3),
    };
    lines.push(bar("Agents", at_work as f64 / of as f64, TEAL, format!("{at_work}/{of} active")));
    f.render_widget(Paragraph::new(lines), inner);
}

/// The mission in progress, when its page is hidden.
fn mission(f: &mut Frame, v: &View, area: Rect) {
    let Some(m) = &v.app.mission else { return };
    let (ready, asks) = (m.stage == Stage::Ready, m.question.is_some());
    let color = if ready || asks { AMBER } else { RULE };
    let inner = boxed(f, area, &format!("MISSION #{:04} · F3", m.id), color, PANEL);
    let width = inner.width as usize;
    let what = if ready {
        Span::styled("ready: your decision", bold(AMBER))
    } else if asks {
        Span::styled(super::mission::doing(m), bold(AMBER))
    } else {
        Span::styled(format!("{} {}", spinner(v), super::mission::doing(m)), bold(TEAL))
    };
    let time = Span::styled(super::mission::clock(m.elapsed()), fg(DIM));
    let lines = vec![
        ends(vec![what], vec![time], width),
        fit(super::mission::steps(v, m, width), width),
        Line::styled(truncate(&m.brief, width), fg(DIM)),
    ];
    f.render_widget(Paragraph::new(lines), inner);
}

fn router_log(f: &mut Frame, v: &View, area: Rect) {
    let inner = boxed(f, area, "ROUTER LOG", RULE, PANEL);
    let log = &v.app.screen.log;
    let mut items = Vec::new();
    for entry in log.iter().skip(log.len().saturating_sub(inner.height as usize)) {
        let time = chrono::DateTime::<chrono::Local>::from(entry.at).format("%H:%M:%S ").to_string();
        let mut line = vec![Span::styled(time, fg(DIM))];
        line.extend(spans(&entry.row.segs));
        items.push(fit(Line::from(line), inner.width as usize));
    }
    f.render_widget(Paragraph::new(items), inner);
}
