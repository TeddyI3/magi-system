//! Text in columns: the app's rows become styled lines, wrapped at words with a
//! hanging indent, or cut with an ellipsis.

use crate::theme::*;
use magi_app::view::{Row, Seg};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub(super) fn spans(segs: &[Seg]) -> Vec<Span<'static>> {
    segs.iter().map(|s| Span::styled(s.text.clone(), style(s.ink, s.bold))).collect()
}

/// A transcript row as the lines it takes at this width.
pub(super) fn row_lines(row: &Row, width: usize) -> Vec<Line<'static>> {
    let gutter = row.gutter.map(|i| Span::styled("▎ ", fg(ink(i))));
    let right = row.right.as_ref().map(|s| Span::styled(s.text.clone(), style(s.ink, s.bold)));
    let taken = if gutter.is_some() { 2 } else { 0 } + right.as_ref().map_or(0, |r| r.width() + 2);
    let mut lines = wrap(spans(&row.segs), width.saturating_sub(taken), row.hang as usize);
    if let (Some(r), Some(first)) = (right, lines.first_mut()) {
        let pad = width.saturating_sub(first.width() + r.width() + if gutter.is_some() { 2 } else { 0 });
        first.spans.push(Span::raw(" ".repeat(pad)));
        first.spans.push(r);
    }
    if let Some(g) = gutter {
        lines.iter_mut().for_each(|l| l.spans.insert(0, g.clone()));
    }
    lines
}

/// Wraps at spaces; a word longer than a line is split. Lines after the first
/// are indented by `hang` columns.
pub(super) fn wrap(spans: Vec<Span<'static>>, width: usize, hang: usize) -> Vec<Line<'static>> {
    let total: usize = spans.iter().map(|s| s.width()).sum();
    if width == 0 || total <= width {
        return vec![Line::from(spans)];
    }
    // At least a quarter of the width is for the text.
    let hang = if hang * 4 > width * 3 { 0 } else { hang };
    let cells: Vec<(char, Style)> =
        spans.iter().flat_map(|s| s.content.chars().map(|c| (c, s.style)).collect::<Vec<_>>()).collect();
    let mut out = Vec::new();
    let mut start = 0;
    while start < cells.len() {
        let room = width - if out.is_empty() { 0 } else { hang };
        let (mut used, mut end, mut last_space) = (0, start, None);
        while end < cells.len() {
            let w = cells[end].0.width().unwrap_or(0);
            if used + w > room {
                break;
            }
            // Leading spaces are indentation, not a place to break.
            if cells[end].0 == ' ' && cells[start..end].iter().any(|(c, _)| *c != ' ') {
                last_space = Some(end);
            }
            used += w;
            end += 1;
        }
        let cut = match last_space {
            _ if end >= cells.len() => end,
            _ if cells[end].0 == ' ' && !splits(&cells[start..], end - start, width - hang) => end,
            Some(at) if !splits(&cells[start..], at - start, width - hang) => at,
            Some(_) => start + dot(&cells[start..end]).unwrap_or(0) + 1,
            None => end.max(start + 1),
        };
        let indent = if out.is_empty() { 0 } else { hang };
        out.push(join(&cells[start..cut], indent));
        start = cut;
        while start < cells.len() && cells[start].0 == ' ' {
            start += 1;
        }
    }
    out
}

/// The last ` · ` of a line.
fn dot(cells: &[(char, Style)]) -> Option<usize> {
    (1..cells.len().saturating_sub(1)).rev().find(|i| {
        let around = |at: usize| cells[at].0 == ' ';
        cells[*i].0 == '·' && around(i - 1) && around(i + 1)
    })
}

/// Would a break at `cut` split what is between two dots, although it has room for itself
/// on the next line? `+2 over CASPER · +1 good at dev` breaks after the dot.
fn splits(cells: &[(char, Style)], cut: usize, room: usize) -> bool {
    let Some(at) = dot(&cells[..cut]) else { return false };
    let piece = &cells[at + 2..];
    let end = (1..piece.len()).find(|i| piece[*i].0 == '·' && piece[i - 1].0 == ' ').map_or(piece.len(), |i| i - 1);
    let wide: usize = piece[..end].iter().map(|(c, _)| c.width().unwrap_or(0)).sum();
    at + 2 + end > cut && wide <= room
}

fn join(cells: &[(char, Style)], indent: usize) -> Line<'static> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    if indent > 0 {
        spans.push(Span::raw(" ".repeat(indent)));
    }
    let mut buf = String::new();
    let mut current = Style::default();
    for (c, s) in cells {
        if *s != current && !buf.is_empty() {
            spans.push(Span::styled(std::mem::take(&mut buf), current));
        }
        current = *s;
        buf.push(*c);
    }
    if !buf.is_empty() {
        spans.push(Span::styled(buf, current));
    }
    Line::from(spans)
}

/// Cuts to `max` columns (not characters), with an ellipsis.
pub(crate) fn truncate(s: &str, max: usize) -> String {
    if s.width() <= max {
        return s.to_string();
    }
    let mut out = String::new();
    let mut w = 0;
    for c in s.chars() {
        let cw = c.width().unwrap_or(0);
        if w + cw + 1 > max {
            break;
        }
        w += cw;
        out.push(c);
    }
    if max > 0 {
        out.push('…');
    }
    out
}

/// A line cut to `max` columns, keeping its styles.
pub(super) fn fit(line: Line<'static>, max: usize) -> Line<'static> {
    if line.width() <= max {
        return line;
    }
    let style = line.style;
    let mut left = max;
    let mut out = Vec::new();
    for s in line.spans {
        let w = s.width();
        // The last span that fits still needs room for the ellipsis of the next one.
        if w < left {
            left -= w;
            out.push(s);
        } else {
            out.push(Span::styled(truncate(&format!("{} ", s.content), left), s.style));
            break;
        }
    }
    Line::from(out).style(style)
}

/// `left` and `right` at the two ends of a line; `left` gives way if there is no room.
pub(super) fn ends(left: Vec<Span<'static>>, right: Vec<Span<'static>>, width: usize) -> Line<'static> {
    let right_w: usize = right.iter().map(|s| s.width()).sum();
    let left = fit(Line::from(left), width.saturating_sub(right_w + 1));
    let pad = width.saturating_sub(left.width() + right_w);
    let mut spans = left.spans;
    spans.push(Span::raw(" ".repeat(pad)));
    spans.extend(right);
    Line::from(spans)
}

/// Drops the first `cols` columns.
pub(super) fn skip_width(s: &str, cols: usize) -> String {
    let mut acc = 0;
    s.chars()
        .skip_while(|c| {
            let skip = acc < cols;
            acc += c.width().unwrap_or(0);
            skip
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_app::view::Ink;

    fn text(lines: &[Line]) -> Vec<String> {
        lines.iter().map(|l| l.to_string()).collect()
    }

    #[test]
    fn words_stay_whole() {
        let row = Row::one("no commit was made, check with git", Ink::Soft);
        assert_eq!(text(&row_lines(&row, 16)), ["no commit was", "made, check with", "git"]);
        let row = Row::one("• a bullet that wraps", Ink::Soft).hang(2);
        assert_eq!(text(&row_lines(&row, 12)), ["• a bullet", "  that wraps"]);
        assert_eq!(text(&wrap(vec![Span::raw("abcdefghij kl")], 4, 0)), ["abcd", "efgh", "ij", "kl"]);
        assert_eq!(text(&wrap(vec![Span::raw("    indented code line")], 14, 0)), ["    indented", "code line"]);
    }

    #[test]
    fn what_is_between_two_dots_stays_whole_if_it_can() {
        let at = |s: &'static str, width, hang| text(&wrap(vec![Span::raw(s)], width, hang));
        assert_eq!(at("+2 over CASPER · +1 good at dev", 22, 0), ["+2 over CASPER ·", "+1 good at dev"]);
        assert_eq!(at("one · two three · four", 15, 2), ["one · two three", "  · four"]);
        assert_eq!(at("a · one two three four", 10, 0), ["a · one", "two three", "four"], "no room for it anyway");
    }

    #[test]
    fn gutters_and_right_notes_never_overflow() {
        let row = Row::one("word ".repeat(30), Ink::Soft)
            .gutter(Ink::Good)
            .hang(3)
            .right(Seg::new("complexity 0.50", Ink::Muted));
        for width in 20..90 {
            for l in row_lines(&row, width) {
                assert!(l.width() <= width, "{} > {width}: {l}", l.width());
                assert!(l.to_string().starts_with('▎'));
            }
        }
    }

    #[test]
    fn wide_characters_count_double() {
        assert_eq!(wrap(vec![Span::raw("三賢者三賢者")], 4, 0).len(), 3);
        assert_eq!(skip_width("三賢者", 2), "賢者");
        assert_eq!(truncate("三賢者", 5), "三賢…");
        assert_eq!(truncate("abc", 5), "abc");
    }

    #[test]
    fn lines_are_cut_with_an_ellipsis() {
        let l = || Line::from(vec![Span::raw("SEELE "), Span::raw("wakes up now")]);
        assert_eq!(fit(l(), 30).to_string(), "SEELE wakes up now");
        assert_eq!(fit(l(), 12).to_string(), "SEELE wakes…");
        assert_eq!(fit(Line::styled("a long dim note", fg(DIM)), 8).style, fg(DIM), "cutting keeps the colour");
        for w in 0..20 {
            assert!(fit(l(), w).width() <= w);
            assert!(ends(vec![Span::raw("left side")], vec![Span::raw("right")], w.max(6)).width() <= w.max(6));
        }
    }

    #[test]
    fn rows_become_styled_lines() {
        let row = Row::new(vec![Seg::new("SEELE", Ink::Seele).bold(), Seg::new(" ok", Ink::Good)]);
        let l = &row_lines(&row, 40)[0];
        assert_eq!(l.to_string(), "SEELE ok");
        assert_eq!(l.spans[0].style, bold(CRIMSON));
        assert_eq!(l.spans[1].style, fg(TEAL));
    }
}
