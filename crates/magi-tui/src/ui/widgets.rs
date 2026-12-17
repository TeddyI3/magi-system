//! The pieces the views share: hexagons, key caps, badges, section titles,
//! states and verdicts.

use super::View;
use super::text::{fit, truncate};
use crate::theme::*;
use magi_app::NodeState;
use magi_council::Verdict;
use ratatui::Frame;
use ratatui::layout::{Margin, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Paragraph, Scrollbar, ScrollbarOrientation, ScrollbarState};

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

pub(super) fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Deny => RED,
        Verdict::Conditional => AMBER,
    }
}

/// A hexagon with its corners at the sides, filled, with the content centred in it.
/// `height` is even; the sides slant by one column per row.
pub(super) fn hexagon(
    width: usize,
    height: usize,
    edge: Color,
    fill: Option<Color>,
    content: Vec<Line<'static>>,
) -> Vec<Line<'static>> {
    let half = height / 2;
    let side = bold(edge);
    let inside = fill.map_or(Style::default(), |c| Style::new().bg(c));
    // With an odd number of free rows the content sits a little higher.
    let above = (height.saturating_sub(2 + content.len())) / 2;
    let mut content = content.into_iter();
    (0..height)
        .map(|r| {
            let (indent, left, right) = if r < half { (half - 1 - r, "╱", "╲") } else { (r - half, "╲", "╱") };
            let inner = width.saturating_sub(2 * indent + 2);
            let mut spans = vec![Span::raw(" ".repeat(indent)), Span::styled(left, side)];
            if r == 0 || r == height - 1 {
                spans.push(Span::styled(if r == 0 { "▔" } else { "▁" }.repeat(inner), inside.patch(side)));
            } else {
                let line = if r > above { content.next().unwrap_or_default() } else { Line::default() };
                let base = line.style;
                let line = fit(line, inner);
                let pad = inner - line.width();
                spans.push(Span::styled(" ".repeat(pad / 2), inside));
                for s in line.spans {
                    spans.push(Span::styled(s.content, inside.patch(base).patch(s.style)));
                }
                spans.push(Span::styled(" ".repeat(pad - pad / 2), inside));
            }
            spans.push(Span::styled(right, side));
            Line::from(spans)
        })
        .collect()
}

/// `COUNCIL` → `C O U N C I L`, the wide lettering of the titles.
pub(super) fn spaced(s: &str) -> String {
    let mut out = String::new();
    for (i, word) in s.split(' ').enumerate() {
        if i > 0 {
            out.push_str("   ");
        }
        out.push_str(&word.chars().map(String::from).collect::<Vec<_>>().join(" "));
    }
    out
}

/// A thin box with its title on the border. Returns the inside, one column in.
pub(super) fn boxed(f: &mut Frame, area: Rect, title: &str, edge: Color, fill: Color) -> Rect {
    let mut block = Block::bordered().border_style(fg(edge)).style(Style::new().bg(fill));
    if !title.is_empty() {
        block = block.title(Span::styled(format!(" {title} "), fg(DIM)));
    }
    let inner = block.inner(area);
    f.render_widget(block, area);
    Rect { x: inner.x + 1, width: inner.width.saturating_sub(2), ..inner }.intersection(area)
}

/// A button of three rows: `[s] Safer version`.
pub(super) fn button(f: &mut Frame, area: Rect, k: &str, label: &str, color: Color, solid: bool) {
    let text = format!("[{k}] {label}");
    if solid {
        let style = Style::new().bg(color).fg(INK).add_modifier(Modifier::BOLD);
        let lines = vec![Line::raw(""), Line::raw(text).centered(), Line::raw("")];
        f.render_widget(Paragraph::new(lines).style(style), area);
    } else {
        let block = Block::bordered().border_style(fg(color));
        f.render_widget(Paragraph::new(Line::styled(text, bold(color)).centered()).block(block), area);
    }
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
        let text = || vec![Line::raw("CASPER · 3"), Line::raw("a text too long to fit inside")];
        let widths = |h| hexagon(20, h, TEAL, Some(RAISED), text()).iter().map(|r| r.width()).collect::<Vec<_>>();
        assert_eq!(widths(6), [18, 19, 20, 20, 19, 18], "the slanted sides step in, the content never spills");
        assert_eq!(widths(8), [17, 18, 19, 20, 20, 19, 18, 17]);
        let rows = hexagon(20, 6, TEAL, None, text());
        assert!(rows[2].to_string().contains("CASPER"), "centred: {rows:?}");
        for w in 0..12 {
            assert_eq!(hexagon(w, 6, TEAL, Some(BG), text()).len(), 6);
        }
    }

    #[test]
    fn titles_are_widely_spaced() {
        assert_eq!(spaced("YES NO"), "Y E S   N O");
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
