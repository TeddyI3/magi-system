//! The transcript: commands, their output, answers. It wraps at words and
//! converts only the rows that are visible, starting from the bottom.

use super::text::row_lines;
use super::widgets::scrollbar;
use crate::theme::*;
use magi_app::App;
use magi_app::view::Row;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::Line;
use ratatui::widgets::Paragraph;

/// Returns the largest useful scroll, if the top was reached.
pub(super) fn draw(f: &mut Frame, app: &App, area: Rect) -> Option<usize> {
    let (lines, top) = visible(&app.screen.rows, area.width as usize, area.height as usize, app.screen.scroll);
    let count = lines.len() as u16;
    // A short transcript sits at the top, like a fresh terminal.
    f.render_widget(Paragraph::new(lines), Rect { height: count.min(area.height), ..area });
    let scroll = app.screen.scroll.min(top.unwrap_or(usize::MAX));
    if scroll > 0 {
        let total = app.screen.rows.len().max(area.height as usize + scroll);
        scrollbar(f, area, total, total - area.height as usize - scroll);
        let tag = format!(" ↓ {scroll} more · PgDn ");
        let w = tag.chars().count() as u16;
        let at = Rect { x: area.right().saturating_sub(w), y: area.bottom().saturating_sub(1), width: w, height: 1 };
        f.render_widget(Paragraph::new(tag).style(bold(INK).bg(AMBER)), at.intersection(area));
    }
    top
}

/// The last `height` lines, `scroll` lines up from the bottom.
fn visible(rows: &[Row], width: usize, height: usize, scroll: usize) -> (Vec<Line<'static>>, Option<usize>) {
    let mut rev: Vec<Line<'static>> = Vec::new();
    let mut reached_top = true;
    for (i, row) in rows.iter().enumerate().rev() {
        rev.extend(row_lines(row, width).into_iter().rev());
        if rev.len() > height + scroll && i > 0 {
            reached_top = false;
            break;
        }
    }
    let top = rev.len().saturating_sub(height);
    let start = scroll.min(top);
    let end = (start + height).min(rev.len());
    (rev[start..end].iter().rev().cloned().collect(), reached_top.then_some(top))
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_app::view::Ink;

    #[test]
    fn scrolling_stops_at_the_top() {
        let rows: Vec<Row> = (0..5).map(|i| Row::one(format!("row {i}"), Ink::Soft)).collect();
        let text = |s: usize| visible(&rows, 20, 2, s).0.iter().map(|l| l.to_string()).collect::<Vec<_>>();
        assert_eq!(text(0), ["row 3", "row 4"]);
        assert_eq!(text(1), ["row 2", "row 3"]);
        assert_eq!(text(99), ["row 0", "row 1"]);
        assert_eq!(visible(&rows, 20, 2, 99).1, Some(3));
        assert_eq!(visible(&rows, 20, 2, 0).1, None, "there is more above");
    }
}
