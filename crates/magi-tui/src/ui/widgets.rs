//! The pieces the views share: hexagons, key caps, badges, section titles,
//! states and verdicts.

use super::View;
use super::text::{fit, truncate};
use crate::theme::*;
use magi_app::NodeState;
use magi_council::{NodeId, Verdict};
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};

const SPIN: [&str; 4] = ["◐", "◓", "◑", "◒"];

pub(super) fn spinner(v: &View) -> &'static str {
    SPIN[(v.tick / 3) as usize % SPIN.len()]
}

/// A slow breath between 0 and 1, for whatever is at work.
pub(super) fn pulse(v: &View) -> f32 {
    ((v.tick as f32 * 0.14).sin() + 1.0) / 2.0
}

/// A key and what it does.
pub(super) fn key(k: &str, label: &str, color: Color) -> Vec<Span<'static>> {
    vec![
        Span::styled(format!(" {k} "), Style::new().bg(color).fg(INK).add_modifier(Modifier::BOLD)),
        Span::styled(format!(" {label}   "), fg(color)),
    ]
}

pub(super) fn badge(text: &str, color: Color) -> Span<'static> {
    Span::styled(format!(" {text} "), Style::new().bg(color).fg(INK).add_modifier(Modifier::BOLD))
}

/// `TITLE note ─────────`
pub(super) fn section(title: &str, note: &str, width: u16) -> Line<'static> {
    let mut spans = vec![Span::styled(title.to_string(), bold(AMBER))];
    if !note.is_empty() {
        spans.push(Span::styled(format!(" {note}"), fg(DIM)));
    }
    let used: usize = spans.iter().map(|s| s.width()).sum();
    let rest = (width as usize).saturating_sub(used + 1);
    spans.push(Span::styled(format!(" {}", "─".repeat(rest)), fg(RULE)));
    fit(Line::from(spans), width as usize)
}

pub(super) fn rule(width: u16) -> Line<'static> {
    Line::styled("─".repeat(width as usize), fg(RULE))
}

pub(super) fn busy(state: NodeState) -> bool {
    matches!(
        state,
        NodeState::Thinking | NodeState::Voting | NodeState::Planning | NodeState::Writing | NodeState::Reviewing
    )
}

pub(super) fn status_line(v: &View, id: NodeId) -> Line<'static> {
    let spin = spinner(v);
    let at_work = |what: &str| Line::styled(format!("{spin} {what}"), bold(AMBER));
    match v.app.node_status(id) {
        NodeState::Idle => Line::styled("○ idle", fg(DIM)),
        NodeState::Thinking => at_work("thinking"),
        NodeState::Voting => at_work("voting"),
        NodeState::Planning => at_work("planning"),
        NodeState::Writing => at_work("writing"),
        NodeState::Reviewing => at_work("reviewing"),
        NodeState::Voted(verdict) => {
            Line::styled(format!("{} {}", verdict.kanji(), verdict.label()), bold(verdict_color(verdict)))
        }
        NodeState::Error => Line::styled("✕ error", fg(RED)),
    }
}

pub(super) fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Deny => RED,
        Verdict::Conditional => AMBER,
    }
}

/// A hexagon of 6 rows with up to 4 centred lines; `fill` lights a screen inside it.
pub(super) fn hexagon(
    width: usize,
    edge: Color,
    fill: Option<Color>,
    content: Vec<Line<'static>>,
) -> Vec<Line<'static>> {
    let side = fg(edge);
    let inside = fill.map_or(Style::default(), |c| Style::new().bg(c));
    let mut rows = Vec::with_capacity(6);
    for r in 0..6usize {
        let (indent, left, right) = if r < 3 { (2 - r, "╱", "╲") } else { (r - 3, "╲", "╱") };
        let inner = width.saturating_sub(2 * indent + 2);
        let mut spans = vec![Span::raw(" ".repeat(indent)), Span::styled(left, side)];
        match r {
            0 => spans.push(Span::styled("▔".repeat(inner), side)),
            5 => spans.push(Span::styled("▁".repeat(inner), side)),
            _ => {
                let line = content.get(r - 1).cloned().unwrap_or_default();
                let base = line.style;
                // The lit screen is a rectangle as wide as the narrowest row: the
                // slanted sides would turn a full fill into stairs.
                let margin = if fill.is_some() { (inner + 4).saturating_sub(width) / 2 } else { 0 };
                let inner = inner - 2 * margin.min(inner / 2);
                let line = fit(line, inner);
                let pad = inner - line.width();
                spans.push(Span::raw(" ".repeat(margin)));
                spans.push(Span::styled(" ".repeat(pad / 2), inside));
                for s in line.spans {
                    spans.push(Span::styled(s.content, inside.patch(base).patch(s.style)));
                }
                spans.push(Span::styled(" ".repeat(pad - pad / 2), inside));
                spans.push(Span::raw(" ".repeat(margin)));
            }
        }
        spans.push(Span::styled(right, side));
        rows.push(Line::from(spans));
    }
    rows
}

/// `▰▰▰▱▱`
pub(super) fn gauge(value: f32, color: Color) -> Vec<Span<'static>> {
    let full = (value.clamp(0.0, 1.0) * 5.0).round() as usize;
    vec![Span::styled("▰".repeat(full), fg(color)), Span::styled("▱".repeat(5 - full), fg(RULE))]
}

/// A path that keeps its end (the file name) when there is no room.
pub(super) fn short_path(path: &str, max: usize) -> String {
    let n = path.chars().count();
    if n <= max || max < 4 {
        return truncate(path, max);
    }
    format!("…{}", path.chars().skip(n + 1 - max).collect::<String>())
}

/// Shows `lines` from `scroll` on, with a scrollbar if they do not fit.
/// Returns the largest useful scroll.
pub(super) fn scrolled(f: &mut Frame, area: Rect, lines: Vec<Line<'static>>, scroll: usize) -> usize {
    let height = area.height as usize;
    let max = lines.len().saturating_sub(height);
    let at = scroll.min(max);
    let total = lines.len();
    f.render_widget(Paragraph::new(lines.into_iter().skip(at).take(height).collect::<Vec<_>>()), area);
    if max > 0 {
        scrollbar(f, area, total, at);
    }
    max
}

/// On the right edge of `area`, one column outside the text.
pub(super) fn scrollbar(f: &mut Frame, area: Rect, total: usize, at: usize) {
    let mut state = ScrollbarState::new(total.saturating_sub(area.height as usize)).position(at);
    let bar = Scrollbar::new(ScrollbarOrientation::VerticalRight)
        .begin_symbol(None)
        .end_symbol(None)
        .track_symbol(Some("│"))
        .thumb_symbol("┃")
        .track_style(fg(RULE))
        .thumb_style(fg(AMBER));
    let side = Rect { width: area.width + 2, ..area }.intersection(f.area());
    f.render_stateful_widget(bar, side.inner(Margin { horizontal: 0, vertical: 0 }), &mut state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hexagons_have_a_fixed_shape() {
        let rows = hexagon(20, TEAL, None, vec![Line::raw("CASPER · 3"), Line::raw("a text too long to fit inside")]);
        let widths: Vec<usize> = rows.iter().map(|r| r.width()).collect();
        assert_eq!(widths, [18, 19, 20, 20, 19, 18], "the slanted sides step in, the content never spills");
        let lit = hexagon(20, TEAL, Some(RAISED), vec![Line::raw("CASPER · 3")]);
        assert_eq!(lit.iter().map(|r| r.width()).collect::<Vec<_>>(), widths, "lighting it does not change its shape");
        for w in 0..12 {
            assert_eq!(hexagon(w, TEAL, Some(BG), vec![Line::raw("text")]).len(), 6);
        }
    }

    #[test]
    fn paths_keep_their_end() {
        assert_eq!(short_path("src/ui/mission.rs", 12), "…/mission.rs");
        assert_eq!(short_path("a.rs", 12), "a.rs");
    }

    #[test]
    fn sections_fill_the_width() {
        assert_eq!(section("LOG", "router", 30).width(), 30);
    }
}
