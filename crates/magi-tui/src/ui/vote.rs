//! The council deciding on a command: what was caught and why, one card per
//! vote, the outcome, SEELE's ruling and the user's choices.

use super::text::{ends, wrap};
use super::widgets::{badge, gauge, key, rule, spinner, verdict_color};
use super::{View, page_title};
use crate::theme::*;
use magi_app::{Deliberation, Watch};
use magi_council::{NodeId, Outcome, seele};
use magi_router::RiskClass;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Color;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph};

pub(super) fn draw(f: &mut Frame, v: &View, area: Rect) {
    let Some(d) = &v.app.deliberation else { return };
    // The outcome and the choices never scroll away: the cards give up room first.
    let mut fixed = Vec::new();
    outcome(v, d, area.width as usize, &mut fixed);
    fixed.truncate(6);
    fixed.extend(choices(d, area.width as usize));
    let [title, _, body, line, bottom] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(3),
        Constraint::Length(1),
        Constraint::Length(fixed.len() as u16),
    ])
    .areas(area);
    let class = if d.risk.class == RiskClass::Irreversible { RED } else { AMBER };
    let right =
        vec![Span::styled(format!("needs {}  ", d.risk.class.quorum()), fg(DIM)), badge(d.risk.class.label(), class)];
    f.render_widget(
        Paragraph::new(page_title("審議", format!("COUNCIL VOTE #{:04}", d.id), right, title.width)),
        title,
    );

    let width = body.width as usize;
    let cmd =
        wrap(vec![Span::styled("❯ ", bold(AMBER)), Span::styled(d.cmd.replace('\n', " ↵ "), bold(TEXT))], width - 2, 2);
    let boxed = (cmd.len() as u16 + 2).min(body.height);
    let [command, rest] = Layout::vertical([Constraint::Length(boxed), Constraint::Min(0)]).areas(body);
    f.render_widget(Block::new().style(fg(TEXT).bg(RAISED)), command);
    let inside =
        Rect { x: command.x + 1, y: command.y + 1, width: command.width - 2, height: command.height.saturating_sub(2) };
    f.render_widget(Paragraph::new(cmd), inside);

    let mut lines = vec![Line::raw("")];
    lines.extend(wrap(
        vec![Span::styled("caught because: ", fg(DIM)), Span::styled(d.risk.reasons.join(" · "), fg(RED))],
        width,
        2,
    ));
    lines.push(Line::raw(""));
    for id in NodeId::ALL {
        card(v, d, id, width, &mut lines);
        lines.push(Line::raw(""));
    }
    f.render_widget(Paragraph::new(lines), rest);
    f.render_widget(Paragraph::new(rule(line.width)), line);
    f.render_widget(Paragraph::new(fixed), bottom);
}

/// One node's vote, with its colour on the left edge.
fn card(v: &View, d: &Deliberation, id: NodeId, width: usize, out: &mut Vec<Line<'static>>) {
    let vote = d.votes[id.index()].as_ref();
    let edge = vote.map_or(RULE, |x| verdict_color(x.verdict));
    let who = vec![
        Span::styled(id.name(), bold(node_color(id))),
        Span::styled(format!("  {}", v.app.node(id).backend.label()), fg(DIM)),
    ];
    let mut lines = Vec::new();
    match vote {
        None => lines.push(ends(who, vec![Span::styled(format!("{} voting", spinner(v)), bold(AMBER))], width - 2)),
        Some(x) => {
            let color = verdict_color(x.verdict);
            let mut right = vec![Span::styled(format!("{} {}  ", x.verdict.kanji(), x.verdict.label()), bold(color))];
            right.extend(gauge(x.confidence, color));
            lines.push(ends(who, right, width - 2));
            lines.extend(wrap(vec![Span::styled(x.reason.clone(), fg(SOFT))], width - 2, 0));
            if let Some(s) = &x.safer {
                let cmd = Span::styled(s.replace('\n', " ↵ "), fg(TEAL));
                lines.extend(wrap(vec![Span::styled("proposes ", fg(DIM)), cmd], width - 2, 9));
            }
        }
    }
    for mut l in lines {
        l.spans.insert(0, Span::styled("▌ ", fg(edge)));
        out.push(l);
    }
}

fn outcome(v: &View, d: &Deliberation, width: usize, out: &mut Vec<Line<'static>>) {
    let voted = d.votes.iter().flatten().count();
    let (kanji, text, color): (&str, &str, Color) = match (d.outcome, &d.seele) {
        (None, _) => {
            out.push(Line::styled(format!("{} waiting for the votes · {voted}/3", spinner(v)), fg(DIM)));
            return;
        }
        (Some(Outcome::Approved), Watch::Ruled(_, r)) if r.is_veto() => {
            ("拒否", "STOPPED BY SEELE · your vote decides", CRIMSON)
        }
        (Some(Outcome::Approved), Watch::Reviewing(_)) => ("承認", "APPROVED · waiting for SEELE", AMBER),
        (Some(Outcome::Approved), _) => ("承認", "APPROVED", TEAL),
        (Some(Outcome::Blocked), _) => ("否決", "BLOCKED · your vote decides", RED),
        (Some(Outcome::Conditional), _) => ("条件", "CONDITIONAL · your vote decides", AMBER),
    };
    let label = format!(" {kanji} {text}");
    let fill = width.saturating_sub(Line::raw(label.clone()).width());
    out.push(Line::styled(format!("{label}{}", " ".repeat(fill)), bold(INK).bg(color)));
    match &d.seele {
        Watch::Quiet => {}
        Watch::Reviewing(alarms) => {
            let text = format!("SEELE {} reviews: {}", spinner(v), seele::describe(alarms));
            out.extend(wrap(vec![Span::styled(text, fg(CRIMSON))], width, 6));
        }
        Watch::Ruled(_, r) => {
            let head = Span::styled(
                format!("SEELE {} {} ", r.kanji(), r.label().to_lowercase()),
                bold(if r.is_veto() { CRIMSON } else { TEAL }),
            );
            out.extend(wrap(vec![head, Span::styled(r.reason().to_string(), fg(SOFT))], width, 6));
        }
    }
}

fn choices(d: &Deliberation, width: usize) -> Vec<Line<'static>> {
    let mut lines = Vec::new();
    let mut opts = Vec::new();
    if d.outcome.is_some() {
        if let Some(s) = &d.safer {
            let mut l = key("s", "put on the command line:", TEAL);
            l.push(Span::styled(s.replace('\n', " ↵ "), bold(TEAL)));
            lines.push(super::text::fit(Line::from(l), width));
        }
        opts.extend(key("y", "run anyway", RED));
    }
    opts.extend(key("Esc", "cancel", DIM));
    lines.push(super::text::fit(Line::from(opts), width));
    lines
}
