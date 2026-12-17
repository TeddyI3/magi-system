//! Large writing made of pixels: two per cell, one above the other, with half
//! blocks, which every terminal draws the same. The kanji of the verdicts come
//! from Noto Sans CJK (SIL Open Font License) at 16 pixels; SEELE's letters are
//! drawn here.

use crate::theme::*;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};

/// A picture: one string per row of pixels, `#` is lit.
type Pixels = Vec<Vec<bool>>;

const KANJI: [(char, [u16; 16]); 7] = [
    (
        '承',
        [
            0x0000, 0x1ff8, 0x0070, 0x00e0, 0x7990, 0x7d96, 0x1ffc, 0x1998, 0x1ff8, 0x1188, 0x318c, 0x6ff6, 0x6186,
            0x4182, 0x0700, 0x0000,
        ],
    ),
    (
        '認',
        [
            0x0000, 0x7dfe, 0x0066, 0x7de6, 0x00e6, 0x7cf6, 0x019c, 0x7d1c, 0x3870, 0x3818, 0x7dc4, 0x65c6, 0x654a,
            0x7f4b, 0x6078, 0x0000,
        ],
    ),
    (
        '否',
        [
            0x0000, 0x7ffe, 0x01c0, 0x0380, 0x07b0, 0x1d9c, 0x7986, 0x4180, 0x0100, 0x1ff8, 0x1008, 0x1008, 0x1008,
            0x1ff8, 0x1808, 0x0000,
        ],
    ),
    (
        '決',
        [
            0x0040, 0x3040, 0x1840, 0x03fc, 0x00ec, 0x6044, 0x7044, 0x00cc, 0x07fe, 0x10e0, 0x18f0, 0x3190, 0x3198,
            0x670e, 0x6606, 0x0000,
        ],
    ),
    (
        '条',
        [
            0x0000, 0x0600, 0x0ff0, 0x1c30, 0x3660, 0x23c0, 0x07e0, 0x3e7e, 0x7186, 0x7ffe, 0x7ffe, 0x07e0, 0x0db0,
            0x399c, 0x6186, 0x0000,
        ],
    ),
    (
        '件',
        [
            0x0000, 0x0920, 0x1920, 0x1360, 0x33fe, 0x3260, 0x7620, 0x7020, 0x37fe, 0x37fe, 0x3020, 0x3020, 0x3020,
            0x3020, 0x3020, 0x0020,
        ],
    ),
    (
        '拒',
        [
            0x1000, 0x11fe, 0x11fe, 0x1900, 0x7d00, 0x11fe, 0x1186, 0x1106, 0x3d06, 0x79fe, 0x11fc, 0x1100, 0x1100,
            0x11fe, 0x71fe, 0x2100,
        ],
    ),
];

const LETTERS: [(char, &[&str]); 5] = [
    ('S', &[".#####", "##....", "##....", ".####.", "....##", "....##", "#####."]),
    ('E', &["######", "##....", "##....", "#####.", "##....", "##....", "######"]),
    ('L', &["##....", "##....", "##....", "##....", "##....", "##....", "######"]),
    ('0', &[".#####.", "##...##", "##...##", "##...##", "##...##", "##...##", "##...##", "##...##", ".#####."]),
    ('1', &[".###", "####", "..##", "..##", "..##", "..##", "..##", "..##", "..##"]),
];

/// Columns taken by a verdict in large kanji, and its rows.
pub(super) const KANJI_SIZE: (u16, u16) = (34, 8);

fn glyph(c: char) -> Option<Pixels> {
    if let Some((_, rows)) = KANJI.iter().find(|(k, _)| *k == c) {
        return Some(rows.iter().map(|r| (0..16).map(|x| r & (1 << (15 - x)) != 0).collect()).collect());
    }
    let (_, rows) = LETTERS.iter().find(|(k, _)| *k == c)?;
    Some(rows.iter().map(|r| r.chars().map(|p| p == '#').collect()).collect())
}

/// `text` in large pixels, `gap` columns apart. Empty if a character has no picture.
pub(super) fn large(text: &str, color: Color, gap: usize) -> Vec<Line<'static>> {
    let Some(glyphs) = text.chars().map(glyph).collect::<Option<Vec<Pixels>>>() else { return Vec::new() };
    let height = glyphs.iter().map(Vec::len).max().unwrap_or(0);
    let lit = |g: &Pixels, x: usize, y: usize| g.get(y).is_some_and(|r| r[x]);
    (0..height)
        .step_by(2)
        .map(|y| {
            let mut s = String::new();
            for (i, g) in glyphs.iter().enumerate() {
                if i > 0 {
                    s.push_str(&" ".repeat(gap));
                }
                for x in 0..g[0].len() {
                    s.push(match (lit(g, x, y), lit(g, x, y + 1)) {
                        (true, true) => '█',
                        (true, false) => '▀',
                        (false, true) => '▄',
                        (false, false) => ' ',
                    });
                }
            }
            Line::styled(s, fg(color))
        })
        .collect()
}

/// The hazard tape: slanted bands, one row high.
pub(super) fn hazard(width: u16, color: Color) -> Line<'static> {
    let band = |x: usize| x % 6 < 3;
    let s: String = (0..width as usize)
        .map(|x| match (band(x + 5), band(x)) {
            (true, true) => '█',
            (true, false) => '▀',
            (false, true) => '▄',
            (false, false) => ' ',
        })
        .collect();
    Line::from(Span::styled(s, Style::new().fg(color).bg(INK)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_verdict_has_its_large_kanji() {
        for word in ["承認", "否決", "条件", "拒否"] {
            let art = large(word, TEAL, 2);
            assert_eq!(art.len() as u16, KANJI_SIZE.1, "{word}");
            assert!(art.iter().all(|l| l.width() as u16 == KANJI_SIZE.0), "{word}");
            assert!(art.iter().any(|l| l.to_string().contains('█')));
        }
        assert_eq!(large("SEELE", CRIMSON, 2)[0].width(), 38);
        assert!(large("01?", CRIMSON, 2).is_empty());
    }
}
