//! Text from outside (output of commands, errors of the CLIs, replies of the
//! models) goes through here before it is shown or printed: no escape sequences and
//! no control characters that could command the terminal (change the title, write to
//! the clipboard, hide text).

use std::iter::Peekable;
use std::str::Chars;

const ESC: char = '\x1b';
const BEL: char = '\x07';
const C1_CSI: char = '\u{9b}';
const C1_ST: char = '\u{9c}';

/// Removes escape sequences (CSI, OSC, DCS, …, also in their C1 form) and control
/// characters. It keeps newlines, turns tabs into four spaces and, for lines
/// rewritten with `\r` (progress bars), keeps the last version.
pub fn clean(s: &str) -> String {
    strip(s, "    ")
}

/// The same text for whoever copies it rather than looks at it: tabs stay tabs (a
/// Makefile, a patch).
pub fn plain(s: &str) -> String {
    strip(s, "\t")
}

fn strip(s: &str, tab: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ESC => match chars.next() {
                Some('[') => skip_csi(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => skip_string(&mut chars),
                // nF sequences: intermediate bytes up to the final one (e.g. ESC ( B).
                Some('\x20'..='\x2f') => {
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if !('\x20'..='\x2f').contains(&n) {
                            break;
                        }
                    }
                }
                // ESC followed by a single character, or ESC at the end of the text.
                _ => {}
            },
            C1_CSI => skip_csi(&mut chars),
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars),
            '\t' => out.push_str(tab),
            '\n' | '\r' => out.push(c),
            c if c.is_control() => {}
            c => out.push(c),
        }
    }
    if out.contains('\r') {
        out = out
            .split('\n')
            .map(|l| l.trim_end_matches('\r').rsplit('\r').next().unwrap_or(""))
            .collect::<Vec<_>>()
            .join("\n");
    }
    out
}

/// CSI: parameters and intermediates (0x20–0x3F) up to the final byte (0x40–0x7E).
/// A character outside these ranges closes the sequence without being lost.
fn skip_csi(chars: &mut Peekable<Chars>) {
    while let Some(&c) = chars.peek() {
        match c {
            '\x20'..='\x3f' => {
                chars.next();
            }
            '\x40'..='\x7e' => {
                chars.next();
                return;
            }
            _ => return,
        }
    }
}

/// OSC, DCS, SOS, PM, APC: fino a BEL o allo String Terminator (ESC \ oppure C1).
fn skip_string(chars: &mut Peekable<Chars>) {
    while let Some(c) = chars.next() {
        match c {
            BEL | C1_ST => return,
            ESC if chars.peek() == Some(&'\\') => {
                chars.next();
                return;
            }
            _ => {}
        }
    }
}

/// A single cleaned line, at most `max` characters: for reasons and errors.
pub fn one_line(s: &str, max: usize) -> String {
    let flat = clean(s).split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&flat, max)
}

/// Cuts to `max` characters (not bytes), with an ellipsis if needed.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let mut t: String = s.chars().take(max.saturating_sub(1)).collect();
    t.push('…');
    t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_and_titles_are_removed() {
        assert_eq!(clean("\x1b[1;31mred\x1b[0m"), "red");
        assert_eq!(clean("\x1b]0;title\x07ok"), "ok");
        assert_eq!(clean("\x1b]52;c;aGFjaw==\x1b\\after"), "after", "OSC 52 writes to the clipboard");
        assert_eq!(clean("a\x1bPq#0;2;0;0;0\x1b\\b"), "ab", "DCS (sixel)");
        assert_eq!(clean("\x1b(Btext"), "text", "nF sequence");
    }

    #[test]
    fn c1_controls_are_removed() {
        assert_eq!(clean("x\u{9b}31my"), "xy", "one-byte CSI");
        assert_eq!(clean("x\u{9d}0;t\u{9c}y"), "xy", "one-byte OSC");
        assert_eq!(clean("a\u{7}b\u{8}c\u{0}d"), "abcd");
    }

    #[test]
    fn layout_survives() {
        assert_eq!(clean("a\tb"), "a    b");
        assert_eq!(plain("all:\n\tcargo b\x1b[1muild"), "all:\n\tcargo build", "a Makefile is copied as it is");
        assert_eq!(clean("line 1\r\nline 2"), "line 1\nline 2");
        assert_eq!(clean("10%\r50%\r100%"), "100%", "progress bar");
        assert_eq!(clean("三賢者 · MAGI"), "三賢者 · MAGI");
        assert_eq!(clean("\x1b[31"), "", "cut sequence");
    }

    #[test]
    fn one_line_flattens_and_truncates() {
        assert_eq!(one_line("a\n  b\x1b[0m c", 80), "a b c");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }
}
