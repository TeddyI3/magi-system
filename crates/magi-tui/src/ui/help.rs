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
    ("any command", "runs as usual; the risky ones go to the council"),
    ("?? request", "an answer, a command to run, or work (also Ctrl+Space)"),
    ("?? go on", "takes up what the last mission here left"),
    (":mission work", "makes it in a copy of the project; you decide"),
    (":test [what]", "tries it and runs the tests: a report"),
    (":audit [what]", "looks for holes, checks each one: a report"),
    (":goal what", "gets there in several missions, one yes at a time"),
    (":project", "what magi knows of it: missions, open problems"),
    (":base [work]", "magi works on itself; alone, learns from its errors"),
    (":answer words", "to an archangel that asks you something"),
    (":dispatch work", "who would do it best, and why; starts nothing"),
    (":missions [id]", "every mission so far; with an id, opens one"),
    (":missed words", "it was not what you asked: magi learns from it"),
    (":guide [approve]", "the project's MAGI.md and its commands"),
    (":copy", "the text on screen alone, to select and copy"),
    ("!command", "runs without asking the council"),
    (":nodes  :angels", "who sits where, and who does which job"),
    ("cd export unset clear", "handled by the shell itself"),
];

/// The least obvious ones first: a small window cuts the end.
const KEYS: &[(&str, &str)] = &[
    ("F5", "have done what was answered; tell what came out"),
    ("F4", "copy the text on screen"),
    ("F3", "the mission, or the last one"),
    ("F2", "show or hide the council"),
    ("Tab", "take the suggested command"),
    ("→", "complete from the history"),
    ("↑ ↓", "history"),
    ("PgUp PgDn", "scroll"),
    ("Ctrl+C", "interrupt the command, or the request"),
    ("Ctrl+L", "clear the screen"),
    ("Ctrl+A Ctrl+E", "start and end of the line"),
    ("Ctrl+W Ctrl+U Ctrl+K", "cut a word, the line, its rest"),
    ("Ctrl+D", "quit"),
];

/// Room for the names of the keys and of the commands.
const NAMES: usize = 24;

/// From this width on the keys take two columns.
const WIDE: usize = 116;

fn item(name: &str, what: &str) -> Vec<Span<'static>> {
    let pad = NAMES.saturating_sub(name.chars().count()).max(2);
    vec![
        Span::styled(format!("  {name}"), bold(TEXT)),
        Span::raw(" ".repeat(pad)),
        Span::styled(what.to_string(), fg(SOFT)),
    ]
}

pub(super) fn draw(f: &mut Frame, area: Rect) {
    let [title, _, body] =
        Layout::vertical([Constraint::Length(1), Constraint::Length(1), Constraint::Min(1)]).areas(area);
    let version = Span::styled(format!("MAGI {}", env!("CARGO_PKG_VERSION")), fg(DIM));
    f.render_widget(Paragraph::new(page_title("助言", "HELP".into(), vec![version], title.width)), title);
    let width = body.width as usize;
    let mut lines = vec![section("WHAT YOU TYPE", "", body.width)];
    for (name, what) in TYPE {
        lines.extend(wrap(item(name, what), width, NAMES + 2));
    }
    lines.extend([Line::raw(""), section("KEYS", "", body.width)]);
    if width >= WIDE {
        let half = KEYS.len().div_ceil(2);
        for (i, (name, what)) in KEYS[..half].iter().enumerate() {
            let mut line = item(name, what);
            if let Some((name, what)) = KEYS.get(half + i) {
                let used: usize = line.iter().map(|s| s.width()).sum();
                line.push(Span::raw(" ".repeat((width / 2).saturating_sub(used))));
                line.extend(item(name, what));
            }
            lines.push(Line::from(line));
        }
    } else {
        KEYS.iter().for_each(|(name, what)| lines.extend(wrap(item(name, what), width, NAMES + 2)));
    }
    lines.push(Line::raw(""));
    lines.push(Line::styled("Configuration: ~/.config/magi/magi.toml (see magi.example.toml)", fg(DIM)));
    f.render_widget(Paragraph::new(lines), body);
}
