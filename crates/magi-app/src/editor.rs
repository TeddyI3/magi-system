//! La riga di comando: testo, cursore (in caratteri, non byte) e storia.

#[derive(Default)]
pub struct LineEditor {
    text: String,
    cursor: usize,
    history: Vec<String>,
    hist_pos: Option<usize>,
}

impl LineEditor {
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Posizione del cursore, in caratteri.
    pub fn cursor(&self) -> usize {
        self.cursor
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn len(&self) -> usize {
        self.text.chars().count()
    }

    fn byte_at(&self, char_idx: usize) -> usize {
        self.text.char_indices().nth(char_idx).map(|(i, _)| i).unwrap_or(self.text.len())
    }

    pub fn insert(&mut self, c: char) {
        let at = self.byte_at(self.cursor);
        self.text.insert(at, c);
        self.cursor += 1;
    }

    pub fn backspace(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            let at = self.byte_at(self.cursor);
            self.text.remove(at);
        }
    }

    pub fn delete(&mut self) {
        if self.cursor < self.len() {
            let at = self.byte_at(self.cursor);
            self.text.remove(at);
        }
    }

    pub fn left(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    pub fn right(&mut self) {
        self.cursor = (self.cursor + 1).min(self.len());
    }

    pub fn home(&mut self) {
        self.cursor = 0;
    }

    pub fn end(&mut self) {
        self.cursor = self.len();
    }

    pub fn clear(&mut self) {
        self.text.clear();
        self.cursor = 0;
    }

    /// Sostituisce il testo e mette il cursore in fondo.
    pub fn set(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.len();
    }

    /// Aggiunge un prefisso (es. `?? `) se non c'è già.
    pub fn prefix(&mut self, p: &str) {
        if !self.text.starts_with(p.trim_end()) {
            self.text.insert_str(0, p);
            self.cursor += p.chars().count();
        }
    }

    /// Prende la riga per eseguirla e la registra nella storia.
    pub fn submit(&mut self) -> String {
        let line = std::mem::take(&mut self.text);
        self.cursor = 0;
        self.hist_pos = None;
        if !line.trim().is_empty() && self.history.last() != Some(&line) {
            self.history.push(line.clone());
        }
        line
    }

    pub fn history_prev(&mut self) {
        self.history_step(-1);
    }

    pub fn history_next(&mut self) {
        self.history_step(1);
    }

    fn history_step(&mut self, dir: i32) {
        if self.history.is_empty() {
            return;
        }
        let last = self.history.len() - 1;
        let next = match (self.hist_pos, dir) {
            (None, -1) => Some(last),
            (None, _) => None,
            (Some(0), -1) => Some(0),
            (Some(p), -1) => Some(p - 1),
            (Some(p), _) if p >= last => None,
            (Some(p), _) => Some(p + 1),
        };
        self.hist_pos = next;
        let text = next.map(|i| self.history[i].clone()).unwrap_or_default();
        self.set(text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> LineEditor {
        let mut e = LineEditor::default();
        s.chars().for_each(|c| e.insert(c));
        e
    }

    #[test]
    fn editing_works_on_characters_not_bytes() {
        let mut e = typed("città");
        e.left();
        e.backspace();
        assert_eq!(e.text(), "cità");
        e.home();
        e.delete();
        assert_eq!(e.text(), "ità");
        e.end();
        e.insert('!');
        assert_eq!((e.text(), e.cursor()), ("ità!", 4));
    }

    #[test]
    fn prefix_and_history() {
        let mut e = typed("ls");
        e.prefix("?? ");
        e.prefix("?? ");
        assert_eq!(e.text(), "?? ls");
        assert_eq!(e.submit(), "?? ls");
        e.set("pwd");
        e.submit();
        e.history_prev();
        assert_eq!(e.text(), "pwd");
        e.history_prev();
        assert_eq!(e.text(), "?? ls");
        e.history_next();
        e.history_next();
        assert!(e.is_empty());
    }
}
