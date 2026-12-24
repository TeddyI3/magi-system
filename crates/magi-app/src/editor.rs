//! The command line: text, cursor (in characters, not bytes) and history.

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

    /// Cursor position, in characters.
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

    /// Deletes the word before the cursor.
    pub fn kill_word(&mut self) {
        let before: Vec<char> = self.text.chars().take(self.cursor).collect();
        let mut n = before.len();
        while n > 0 && before[n - 1].is_whitespace() {
            n -= 1;
        }
        while n > 0 && !before[n - 1].is_whitespace() {
            n -= 1;
        }
        let (from, to) = (self.byte_at(n), self.byte_at(self.cursor));
        self.text.replace_range(from..to, "");
        self.cursor = n;
    }

    /// Deletes from the cursor to the end of the line.
    pub fn kill_to_end(&mut self) {
        let at = self.byte_at(self.cursor);
        self.text.truncate(at);
    }

    /// The rest of the latest line in the history that starts like this one.
    pub fn ghost(&self) -> Option<&str> {
        if self.text.is_empty() || self.cursor != self.len() {
            return None;
        }
        self.history.iter().rev().find_map(|h| h.strip_prefix(self.text.as_str()).filter(|rest| !rest.is_empty()))
    }

    /// Moves right; at the end of the line it takes the suggestion from the history.
    pub fn right_or_accept(&mut self) {
        match self.ghost().map(str::to_string) {
            Some(rest) => self.set(format!("{}{rest}", self.text)),
            None => self.right(),
        }
    }

    /// Replaces the text and puts the cursor at the end.
    pub fn set(&mut self, text: impl Into<String>) {
        self.text = text.into();
        self.cursor = self.len();
    }

    /// Replaces the text; the cursor goes between the first empty quotes, where there is
    /// something to write, or at the end.
    pub fn set_to_fill(&mut self, text: impl Into<String>) {
        self.set(text);
        if let Some(at) = self.text.find("\"\"") {
            self.cursor = self.text[..=at].chars().count();
        }
    }

    /// Adds a prefix (e.g. `?? `) unless it is already there.
    pub fn prefix(&mut self, p: &str) {
        if !self.text.starts_with(p.trim_end()) {
            self.text.insert_str(0, p);
            self.cursor += p.chars().count();
        }
    }

    /// Takes the line to run it and records it in the history.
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
    fn history_completes_the_line() {
        let mut e = LineEditor::default();
        for l in ["cargo build", "cargo test --workspace"] {
            e.set(l);
            e.submit();
        }
        e.set("cargo");
        assert_eq!(e.ghost(), Some(" test --workspace"), "the latest one wins");
        e.right_or_accept();
        assert_eq!(e.text(), "cargo test --workspace");
        assert!(e.ghost().is_none());
        e.kill_word();
        assert_eq!(e.text(), "cargo test ");
        e.home();
        e.kill_to_end();
        assert!(e.is_empty());
    }

    #[test]
    fn the_cursor_goes_where_there_is_something_to_write() {
        let mut e = LineEditor::default();
        e.set_to_fill("città --name \"\" --out \"\"");
        e.insert('x');
        assert_eq!(e.text(), "città --name \"x\" --out \"\"");
        e.set_to_fill("ls -la");
        assert_eq!(e.cursor(), 6);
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
