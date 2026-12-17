//! Pezzi di interfaccia riusati: righe dell'app → righe di Ratatui, esagoni
//! dei nodi, barre di carico, stati e verdetti.

use super::View;
use crate::theme::*;
use magi_app::NodeState;
use magi_app::view::Row;
use magi_council::{NodeId, Verdict};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

const SPIN: [&str; 4] = ["◐", "◓", "◑", "◒"];

pub(super) fn spinner(v: &View) -> &'static str {
    SPIN[(v.tick / 3) as usize % SPIN.len()]
}

/// Una riga descritta dall'app, con i colori del tema.
pub(super) fn line(row: &Row) -> Line<'static> {
    Line::from(row.0.iter().map(|s| Span::styled(s.text.clone(), style(s.ink, s.bold))).collect::<Vec<_>>())
}

pub(super) fn bar(label: &str, ratio: f64, color: Color, note: String, width: u16) -> Line<'static> {
    let w = (width as usize).saturating_sub(8 + 14).max(4);
    let filled = (ratio.clamp(0.0, 1.0) * w as f64).round() as usize;
    Line::from(vec![
        Span::styled(format!("{label:<8}"), Style::new().fg(SOFT)),
        Span::styled("█".repeat(filled), Style::new().fg(color)),
        Span::styled("░".repeat(w - filled), Style::new().fg(RULE)),
        Span::styled(format!(" {note}"), Style::new().fg(DIM)),
    ])
}

pub(super) fn status_line(v: &View, id: NodeId) -> Line<'static> {
    let spin = spinner(v);
    match v.app.node_status(id) {
        NodeState::Idle => Line::styled("○ riposo", Style::new().fg(DIM)),
        NodeState::Thinking => Line::styled(format!("{spin} ragiona"), Style::new().fg(AMBER)),
        NodeState::Voting => Line::styled(format!("{spin} vota"), Style::new().fg(AMBER)),
        NodeState::Voted(verdict) => verdict_line(verdict),
        NodeState::Error => Line::styled("✕ errore", Style::new().fg(RED)),
        NodeState::Writing => Line::styled(format!("{spin} ✎ scrive"), Style::new().fg(AMBER)),
        NodeState::Reviewing => Line::styled(format!("{spin} ◎ rivede"), Style::new().fg(AMBER)),
    }
}

pub(super) fn verdict_color(v: Verdict) -> Color {
    match v {
        Verdict::Approve => TEAL,
        Verdict::Deny => RED,
        Verdict::Conditional => AMBER,
    }
}

pub(super) fn verdict_line(v: Verdict) -> Line<'static> {
    Line::styled(format!("{} {}", v.kanji(), v.label()), Style::new().fg(verdict_color(v)).add_modifier(Modifier::BOLD))
}

/// Il nodo sta lavorando (anima il bordo del suo esagono).
pub(super) fn busy(state: NodeState) -> bool {
    matches!(state, NodeState::Thinking | NodeState::Voting | NodeState::Writing | NodeState::Reviewing)
}

/// Un esagono di 6 righe, largo `w`, con 4 righe di contenuto centrate.
pub(super) fn hexagon(w: usize, color: Color, content: Vec<Line<'static>>) -> Vec<Line<'static>> {
    let edge = Style::new().fg(color);
    let mut rows = Vec::with_capacity(6);
    for r in 0..6usize {
        let (indent, left, right) = if r < 3 { (2 - r, "╱", "╲") } else { (r - 3, "╲", "╱") };
        let inner = w.saturating_sub(2 * indent + 2);
        let mut spans = vec![Span::raw(" ".repeat(indent)), Span::styled(left, edge)];
        match r {
            0 => spans.push(Span::styled("▔".repeat(inner), edge)),
            5 => spans.push(Span::styled("▁".repeat(inner), edge)),
            _ => {
                let line = content.get(r - 1).cloned().unwrap_or_default();
                let cw = line.width().min(inner);
                let pad_l = (inner - cw) / 2;
                spans.push(Span::raw(" ".repeat(pad_l)));
                for s in line.spans {
                    spans.push(Span::styled(truncate(&s.content, inner), line.style.patch(s.style)));
                }
                spans.push(Span::raw(" ".repeat(inner - cw - pad_l)));
            }
        }
        spans.push(Span::styled(right, edge));
        rows.push(Line::from(spans));
    }
    rows
}

/// Taglia alla larghezza di colonne indicata (non ai caratteri), con un'ellissi.
pub(super) fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    for c in s.chars() {
        if out.width() + unicode_width::UnicodeWidthChar::width(c).unwrap_or(0) + 1 > max {
            break;
        }
        out.push(c);
    }
    out.push('…');
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_app::view::{Ink, Seg};

    #[test]
    fn hexagons_have_a_fixed_shape() {
        let rows = hexagon(20, TEAL, vec![Line::raw("CASPER · 3"), Line::raw("un testo troppo lungo per stare")]);
        let widths: Vec<usize> = rows.iter().map(|r| r.width()).collect();
        assert_eq!(widths, [18, 19, 20, 20, 19, 18], "i lati obliqui rientrano, il contenuto non sborda");
    }

    #[test]
    fn truncation_respects_columns() {
        assert_eq!(truncate("三賢者", 5), "三賢…");
        assert_eq!(truncate("abc", 5), "abc");
    }

    #[test]
    fn rows_become_styled_lines() {
        let l = line(&Row::new(vec![Seg::new("SEELE", Ink::Seele).bold(), Seg::new(" ok", Ink::Good)]));
        assert_eq!(l.to_string(), "SEELE ok");
        assert_eq!(l.spans[0].style.fg, Some(CRIMSON));
        assert!(l.spans[0].style.add_modifier.contains(Modifier::BOLD));
        assert_eq!(l.spans[1].style.fg, Some(TEAL));
    }
}
