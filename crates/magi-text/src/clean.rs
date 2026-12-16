//! Il testo che arriva da fuori (output dei comandi, errori delle CLI, risposte
//! dei modelli) passa da qui prima di essere mostrato o stampato: niente
//! sequenze di escape né caratteri di controllo che possano comandare il
//! terminale (cambiare il titolo, scrivere negli appunti, nascondere testo).

use std::iter::Peekable;
use std::str::Chars;

const ESC: char = '\x1b';
const BEL: char = '\x07';
const C1_CSI: char = '\u{9b}';
const C1_ST: char = '\u{9c}';

/// Toglie sequenze di escape (CSI, OSC, DCS, …, anche nella forma C1) e
/// caratteri di controllo. Tiene gli a capo, trasforma i tab in quattro spazi e,
/// per le righe riscritte con `\r` (barre di avanzamento), tiene l'ultima versione.
pub fn clean(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            ESC => match chars.next() {
                Some('[') => skip_csi(&mut chars),
                Some(']' | 'P' | 'X' | '^' | '_') => skip_string(&mut chars),
                // Sequenze nF: byte intermedi fino a quello finale (es. ESC ( B).
                Some('\x20'..='\x2f') => {
                    while let Some(&n) = chars.peek() {
                        chars.next();
                        if !('\x20'..='\x2f').contains(&n) {
                            break;
                        }
                    }
                }
                // ESC seguito da un solo carattere, o ESC in fondo al testo.
                _ => {}
            },
            C1_CSI => skip_csi(&mut chars),
            '\u{90}' | '\u{98}' | '\u{9d}' | '\u{9e}' | '\u{9f}' => skip_string(&mut chars),
            '\t' => out.push_str("    "),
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

/// CSI: parametri e intermedi (0x20–0x3F) fino al byte finale (0x40–0x7E).
/// Un carattere fuori da questi intervalli chiude la sequenza senza essere perso.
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

/// Una sola riga ripulita, al massimo `max` caratteri: per motivazioni ed errori.
pub fn one_line(s: &str, max: usize) -> String {
    let flat = clean(s).split_whitespace().collect::<Vec<_>>().join(" ");
    truncate(&flat, max)
}

/// Taglia a `max` caratteri (non byte), con un'ellissi se serve.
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
        assert_eq!(clean("\x1b[1;31mrosso\x1b[0m"), "rosso");
        assert_eq!(clean("\x1b]0;titolo\x07ok"), "ok");
        assert_eq!(clean("\x1b]52;c;aGFjaw==\x1b\\dopo"), "dopo", "OSC 52 scrive negli appunti");
        assert_eq!(clean("a\x1bPq#0;2;0;0;0\x1b\\b"), "ab", "DCS (sixel)");
        assert_eq!(clean("\x1b(Btesto"), "testo", "sequenza nF");
    }

    #[test]
    fn c1_controls_are_removed() {
        assert_eq!(clean("x\u{9b}31my"), "xy", "CSI a un byte");
        assert_eq!(clean("x\u{9d}0;t\u{9c}y"), "xy", "OSC a un byte");
        assert_eq!(clean("a\u{7}b\u{8}c\u{0}d"), "abcd");
    }

    #[test]
    fn layout_survives() {
        assert_eq!(clean("a\tb"), "a    b");
        assert_eq!(clean("riga 1\r\nriga 2"), "riga 1\nriga 2");
        assert_eq!(clean("10%\r50%\r100%"), "100%", "barra di avanzamento");
        assert_eq!(clean("三賢者 · MAGI"), "三賢者 · MAGI");
        assert_eq!(clean("\x1b[31"), "", "sequenza troncata");
    }

    #[test]
    fn one_line_flattens_and_truncates() {
        assert_eq!(one_line("a\n  b\x1b[0m c", 80), "a b c");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }
}
