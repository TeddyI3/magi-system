//! The text by itself (F4, `:copy`). magi leaves its own screen and prints it on the
//! terminal's: a long line stays one line however it wraps, the mouse selects the text and
//! nothing else, and the terminal's scrollbar and search reach all of it.
//!
//! `y` puts the last answer (or the whole page) in the clipboard with an OSC 52 sequence:
//! the terminal does it, so no helper program is left running. Terminals that do not
//! know the sequence ignore it.

use crate::input::Keyboard;
use crate::keys;
use crate::ui::text::truncate;
use anyhow::Result;
use magi_app::{Key, Plain};
use ratatui::crossterm::cursor::{Hide, MoveToColumn, Show};
use ratatui::crossterm::event::{Event, KeyEventKind};
use ratatui::crossterm::style::{Attribute, Print, SetAttribute};
use ratatui::crossterm::terminal::{self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::crossterm::{execute, queue};
use std::io::Write;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// More than this does not go through the clipboard sequence of most terminals.
const CLIPBOARD_BYTES: usize = 500_000;

/// Shows `plain` until the user goes back (or `stop`). The keys stay with magi: the
/// terminal keeps its own shortcuts and the mouse.
pub fn show(plain: &Plain, keyboard: &Keyboard, stop: &AtomicBool) -> Result<()> {
    let mut out = std::io::stdout();
    execute!(out, LeaveAlternateScreen, Hide)?;
    let shown = print(&mut out, plain, keyboard, stop);
    // Even after an error the interface gets its screen back.
    execute!(out, MoveToColumn(0), Clear(ClearType::CurrentLine), Show, EnterAlternateScreen)?;
    shown
}

fn print(out: &mut impl Write, plain: &Plain, keyboard: &Keyboard, stop: &AtomicBool) -> Result<()> {
    // The terminal is in raw mode: a new line does not go back to the first column.
    write!(out, "\r\n{}\r\n\r\n", plain.text.replace('\n', "\r\n"))?;
    keys_line(out, &format!("select with the mouse · y copies {} · Esc goes back to MAGI", plain.what))?;
    while !stop.load(Ordering::Relaxed) {
        let Some(Event::Key(k)) = keyboard.next(Duration::from_millis(100))? else { continue };
        if k.kind != KeyEventKind::Press {
            continue;
        }
        match keys::translate(k) {
            Some(Key::Char('y')) if plain.pick.len() > CLIPBOARD_BYTES => {
                keys_line(out, "too long for the clipboard: select it with the mouse · Esc goes back to MAGI")?;
            }
            Some(Key::Char('y')) => {
                write!(out, "\x1b]52;c;{}\x07", base64(plain.pick.as_bytes()))?;
                let n = plain.pick.lines().count();
                let lines = if n == 1 { "1 line".to_string() } else { format!("{n} lines") };
                keys_line(out, &format!("{} is in the clipboard ({lines}) · Esc goes back to MAGI", plain.what))?;
            }
            Some(Key::Esc | Key::Enter | Key::Char('q') | Key::F(4)) => break,
            // Any other key could be a slip while selecting.
            _ => {}
        }
    }
    Ok(())
}

/// The last line: what the keys do, on one row whatever the width.
fn keys_line(out: &mut impl Write, text: &str) -> Result<()> {
    let width = terminal::size().map_or(80, |(w, _)| w as usize);
    queue!(
        out,
        MoveToColumn(0),
        Clear(ClearType::CurrentLine),
        SetAttribute(Attribute::Reverse),
        Print(truncate(&format!(" {text} "), width.saturating_sub(1))),
        SetAttribute(Attribute::Reset)
    )?;
    Ok(out.flush()?)
}

/// Standard base64, with padding.
fn base64(bytes: &[u8]) -> String {
    const SYMBOLS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let group = chunk.iter().fold(0u32, |g, b| (g << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            let symbol = SYMBOLS[(group >> (18 - 6 * i)) as usize & 63];
            out.push(if i <= chunk.len() { symbol as char } else { '=' });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_everybody_writes_it() {
        for (text, code) in [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("è ok", "w6ggb2s=")] {
            assert_eq!(base64(text.as_bytes()), code, "{text:?}");
        }
    }
}
