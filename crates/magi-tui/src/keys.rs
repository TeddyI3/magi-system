//! Da un tasto di Crossterm a un [`Key`] dell'app.

use magi_app::Key;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub fn translate(e: KeyEvent) -> Option<Key> {
    let ctrl = e.modifiers.contains(KeyModifiers::CONTROL);
    Some(match e.code {
        // Ctrl+Spazio arriva come spazio o come carattere nullo, a seconda del terminale.
        KeyCode::Char(c) if ctrl => Key::Ctrl(if c == '\0' { ' ' } else { c.to_ascii_lowercase() }),
        KeyCode::Char(c) => Key::Char(c),
        KeyCode::Enter => Key::Enter,
        KeyCode::Backspace => Key::Backspace,
        KeyCode::Delete => Key::Delete,
        KeyCode::Left => Key::Left,
        KeyCode::Right => Key::Right,
        KeyCode::Home => Key::Home,
        KeyCode::End => Key::End,
        KeyCode::Up => Key::Up,
        KeyCode::Down => Key::Down,
        KeyCode::PageUp => Key::PageUp,
        KeyCode::PageDown => Key::PageDown,
        KeyCode::Tab => Key::Tab,
        KeyCode::Esc => Key::Esc,
        KeyCode::F(n) => Key::F(n),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_keys() {
        let k = |code, m| translate(KeyEvent::new(code, m));
        assert_eq!(k(KeyCode::Char('c'), KeyModifiers::CONTROL), Some(Key::Ctrl('c')));
        assert_eq!(k(KeyCode::Char('\0'), KeyModifiers::CONTROL), Some(Key::Ctrl(' ')));
        assert_eq!(k(KeyCode::Char('A'), KeyModifiers::SHIFT), Some(Key::Char('A')));
        assert_eq!(k(KeyCode::F(2), KeyModifiers::NONE), Some(Key::F(2)));
        assert_eq!(k(KeyCode::Insert, KeyModifiers::NONE), None);
    }
}
