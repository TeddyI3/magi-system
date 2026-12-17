//! Il terminale: scrollback con a capo automatico e scorrimento, la riga del
//! suggerimento e la riga di comando con il cursore.

use super::widgets::line;
use crate::theme::*;
use magi_app::App;
use magi_app::view::Row;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Position, Rect};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(super) fn draw(f: &mut Frame, app: &App, area: Rect) {
    let hint = app.suggestion.is_some() as u16;
    let [out, sugg, prompt] =
        Layout::vertical([Constraint::Min(1), Constraint::Length(hint), Constraint::Length(3)]).areas(area);
    scrollback(f, app, Rect { x: out.x + 1, width: out.width.saturating_sub(2), ..out });
    suggestion(f, app, sugg);
    command_line(f, app, prompt);
}

fn scrollback(f: &mut Frame, app: &App, out: Rect) {
    let rows = visible_rows(&app.screen.rows, out.width as usize, out.height as usize, app.screen.scroll);
    f.render_widget(Paragraph::new(rows), out);
    if app.screen.scroll > 0 {
        let tag = format!(" ↑ {} ", app.screen.scroll);
        let w = tag.width() as u16;
        let r = Rect { x: out.right().saturating_sub(w), y: out.y, width: w, height: 1 };
        f.render_widget(Paragraph::new(tag).style(Style::new().bg(AMBER).fg(INK)), r);
    }
}

fn suggestion(f: &mut Frame, app: &App, area: Rect) {
    let Some(s) = &app.suggestion else { return };
    let cmd = s.cmd.lines().next().unwrap_or("").to_string();
    let more = if s.cmd.lines().count() > 1 { " ↵ …" } else { "" };
    let content = if s.held.is_some() {
        Line::from(vec![
            Span::styled(" trattenuto da SEELE, in esame: ", Style::new().fg(CRIMSON)),
            Span::styled(cmd, Style::new().fg(DIM)),
        ])
    } else {
        Line::from(vec![
            Span::styled(format!(" suggerito da {} · Tab per inserire: ", s.by.name()), Style::new().fg(DIM)),
            Span::styled(format!("{cmd}{more}"), Style::new().fg(TEAL)),
        ])
    };
    f.render_widget(Paragraph::new(content), area);
}

fn command_line(f: &mut Frame, app: &App, area: Rect) {
    let border = if app.running.is_some() { TEAL } else { AMBER };
    let block = Block::new().borders(Borders::ALL).border_type(BorderType::Plain).border_style(Style::new().fg(border));
    let inner = block.inner(area);
    f.render_widget(block, area);

    let mut spans = line(&Row::new(app.prompt())).spans;
    let prefix_w: usize = spans.iter().map(|s| s.content.width()).sum();
    // Gli a capo (un suggerimento su più righe) si vedono come ↵.
    let shown: String = app.editor.text().chars().map(|c| if c == '\n' { '↵' } else { c }).collect();
    let typed_w = shown.chars().take(app.editor.cursor()).collect::<String>().width();
    // Scorre l'input orizzontalmente se è più lungo del riquadro.
    let avail = (inner.width as usize).saturating_sub(prefix_w + 1);
    let skip = typed_w.saturating_sub(avail);
    spans.push(Span::styled(skip_width(&shown, skip), Style::new().fg(TEXT)));
    f.render_widget(Paragraph::new(Line::from(spans)), inner);
    let covered = app.deliberation.is_some() || app.mission.as_ref().is_some_and(|m| m.open);
    if !covered {
        let x = inner.x + (prefix_w + typed_w - skip) as u16;
        f.set_cursor_position(Position { x: x.min(inner.right().saturating_sub(1)), y: inner.y });
    }
}

fn skip_width(s: &str, cols: usize) -> String {
    let mut acc = 0;
    s.chars()
        .skip_while(|c| {
            let w = c.width().unwrap_or(0);
            if acc < cols {
                acc += w;
                true
            } else {
                false
            }
        })
        .collect()
}

/// Ultime `height` righe (già spezzate a `width`), saltando `scroll` righe dal fondo.
/// Converte solo le righe che servono, partendo dal fondo.
fn visible_rows(rows: &[Row], width: usize, height: usize, scroll: usize) -> Vec<Line<'static>> {
    let mut rev: Vec<Line<'static>> = Vec::new();
    for row in rows.iter().rev() {
        rev.extend(wrap(&line(row), width).into_iter().rev());
        if rev.len() >= height + scroll {
            break;
        }
    }
    let start = scroll.min(rev.len().saturating_sub(height.min(rev.len())));
    let end = (start + height).min(rev.len());
    rev[start..end].iter().rev().cloned().collect()
}

fn wrap(line: &Line<'static>, width: usize) -> Vec<Line<'static>> {
    if width == 0 || line.width() <= width {
        return vec![line.clone()];
    }
    let mut out = Vec::new();
    let mut cur: Vec<Span<'static>> = Vec::new();
    let mut cur_w = 0;
    for span in &line.spans {
        let mut buf = String::new();
        for c in span.content.chars() {
            let w = c.width().unwrap_or(0);
            if cur_w + w > width {
                cur.push(Span::styled(std::mem::take(&mut buf), span.style));
                out.push(Line::from(std::mem::take(&mut cur)));
                cur_w = 0;
            }
            buf.push(c);
            cur_w += w;
        }
        if !buf.is_empty() {
            cur.push(Span::styled(buf, span.style));
        }
    }
    if !cur.is_empty() {
        out.push(Line::from(cur));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_app::view::Ink;

    #[test]
    fn long_lines_wrap_and_scroll() {
        let rows = vec![Row::one("abcdefghij", Ink::Soft), Row::one("k", Ink::Soft)];
        assert_eq!(wrap(&line(&rows[0]), 4).len(), 3);
        let text = |v: Vec<Line>| v.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(text(visible_rows(&rows, 4, 2, 0)), ["ij", "k"]);
        assert_eq!(text(visible_rows(&rows, 4, 2, 1)), ["efgh", "ij"]);
    }

    #[test]
    fn wide_characters_count_double() {
        assert_eq!(wrap(&Line::raw("三賢者三賢者"), 4).len(), 3);
        assert_eq!(skip_width("三賢者", 2), "賢者");
    }
}
