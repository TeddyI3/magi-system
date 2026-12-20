//! The help page: what you can type and which keys work.

use super::page_title;
use super::text::wrap;
use super::widgets::section;
use crate::theme::*;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

const TYPE: &[(&str, &str)] = &[
    ("any command", "runs as in a normal shell; risky ones go to the council first"),
    ("?? question", "asks the council: the router picks who answers (also Ctrl+Space)"),
    (":mission work", "the archangels explore, plan, write, test and review it in a copy; you decide"),
    (":missions [id]", "the archived missions; with an id, opens one again (dev_261218)"),
    (":guide [approve]", "the project's MAGI.md: its commands (type one to start a mission), approve it"),
    ("!command", "runs without asking the council"),
    (":nodes  :angels", "which model sits where, and who supplies each archangel"),
    ("cd, export, unset, clear, exit", "handled by the shell itself"),
];

const KEYS: &[(&str, &str)] = &[
    ("Tab", "inserts the suggested command"),
    ("→", "at the end of the line: completes from the history"),
    ("↑ ↓", "history"),
    ("PgUp PgDn", "scroll the transcript"),
    ("Ctrl+A Ctrl+E", "start and end of the line"),
    ("Ctrl+W Ctrl+U Ctrl+K", "delete a word, the line, the rest of the line"),
    ("Ctrl+L", "clear"),
    ("Ctrl+C", "interrupt the command"),
    ("F2", "show or hide the council"),
    ("F3", "open the mission, or the last one when none is at work"),
    ("Ctrl+D", "quit"),
];

pub(super) fn draw(f: &mut Frame, area: Rect) {
    let [title, _, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)]).areas(area);
    let version = Span::styled(format!("MAGI {}", env!("CARGO_PKG_VERSION")), fg(DIM));
    f.render_widget(Paragraph::new(page_title("助言", "HELP".into(), vec![version], title.width)), title);
    let mut lines = Vec::new();
    for (name, items) in [("WHAT YOU TYPE", TYPE), ("KEYS", KEYS)] {
        lines.push(section(name, "", body.width));
        for (k, what) in items {
            let pad = 24usize.saturating_sub(k.chars().count()).max(2);
            let spans = vec![
                Span::styled(format!("  {k}"), bold(TEXT)),
                Span::raw(" ".repeat(pad)),
                Span::styled(what.to_string(), fg(SOFT)),
            ];
            lines.extend(wrap(spans, body.width as usize, 26));
        }
        lines.push(Line::raw(""));
    }
    lines.push(Line::styled("Configuration: ~/.config/magi/magi.toml (see magi.example.toml)", fg(DIM)));
    f.render_widget(Paragraph::new(lines), body);
}
