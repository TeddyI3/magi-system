//! Tasti e invio. I tasti arrivano già tradotti dall'interfaccia in [`Key`]:
//! l'app non sa quale libreria di terminale li ha letti. Durante una
//! deliberazione vanno alla finestra del consiglio, con la finestra della
//! missione aperta vanno a lei, altrimenti alla riga di comando.

use super::view::{Ink, Seg};
use super::{App, Lamp, NodeState};
use magi_router::{self as router, Intent};

/// Un tasto, indipendente dalla libreria di terminale.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Ctrl + carattere (Ctrl+Spazio arriva come `Ctrl(' ')`).
    Ctrl(char),
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Home,
    End,
    Up,
    Down,
    PageUp,
    PageDown,
    Tab,
    Esc,
    F(u8),
}

impl App {
    pub fn on_key(&mut self, key: Key) {
        if self.help {
            self.help = false;
            return;
        }
        if self.deliberation.is_some() {
            self.on_deliberation_key(key);
            return;
        }
        if self.mission.as_ref().is_some_and(|m| m.open) {
            self.on_mission_key(key);
            return;
        }
        match key {
            Key::Ctrl('c') => match &self.running {
                Some(r) => magi_shell::interrupt(r.pid),
                None => self.editor.clear(),
            },
            Key::Ctrl('d') if self.editor.is_empty() => self.request_quit(),
            Key::Ctrl('u') => self.editor.clear(),
            Key::Ctrl('a') => self.editor.home(),
            Key::Ctrl('e') => self.editor.end(),
            Key::Ctrl('w') => self.editor.kill_word(),
            Key::Ctrl('k') => self.editor.kill_to_end(),
            Key::Ctrl('l') => self.screen.clear(),
            Key::Ctrl(' ') => self.editor.prefix("?? "),
            Key::Char(c) => self.editor.insert(c),
            Key::Backspace => self.editor.backspace(),
            Key::Delete => self.editor.delete(),
            Key::Left => self.editor.left(),
            Key::Right => self.editor.right_or_accept(),
            Key::Home => self.editor.home(),
            Key::End => self.editor.end(),
            Key::Up => self.editor.history_prev(),
            Key::Down => self.editor.history_next(),
            Key::PageUp => self.screen.scroll += 10,
            Key::PageDown => self.screen.scroll = self.screen.scroll.saturating_sub(10),
            Key::Tab => self.take_suggestion(),
            Key::Esc => self.suggestion = None,
            Key::F(1) => self.help = true,
            Key::F(2) => self.screen.show_council = !self.screen.show_council,
            Key::F(3) => match self.mission.as_mut() {
                Some(m) => m.open = true,
                None => self.screen.log(vec![Seg::new("no mission · :mission <request>", Ink::Soft)]),
            },
            Key::Enter => self.submit(),
            _ => {}
        }
    }

    /// Pasted text goes on the command line, whole: newlines never run anything.
    pub fn on_paste(&mut self, text: &str) {
        if self.help || self.deliberation.is_some() || self.mission.as_ref().is_some_and(|m| m.open) {
            return;
        }
        magi_text::clean(text).trim_end_matches('\n').chars().for_each(|c| self.editor.insert(c));
    }

    /// The interface tells how far the contents scroll, since it wraps the lines.
    pub fn clamp_scroll(&mut self, transcript: Option<usize>, mission: Option<usize>) {
        if let Some(max) = transcript {
            self.screen.scroll = self.screen.scroll.min(max);
        }
        if let (Some(m), Some(max)) = (self.mission.as_mut(), mission) {
            m.scroll = m.scroll.min(max);
        }
    }

    /// Tab: il comando suggerito va nella riga di comando, mai eseguito direttamente.
    fn take_suggestion(&mut self) {
        match &self.suggestion {
            Some(s) if s.held.is_some() => {
                self.screen.log(vec![Seg::new("SEELE is reviewing the suggestion", Ink::Seele)]);
            }
            Some(_) => {
                if let Some(s) = self.suggestion.take() {
                    self.editor.set(s.cmd);
                }
            }
            None => {}
        }
    }

    fn submit(&mut self) {
        self.screen.scroll = 0;
        self.quit_armed = matches!(self.editor.text().trim(), "exit" | "quit" | "logout") && self.quit_armed;
        if self.running.is_some() {
            self.screen.log(vec![Seg::new("command running · Ctrl+C to interrupt it", Ink::Alert)]);
            return;
        }
        let line = self.editor.submit();
        // The lights of the last vote go out with the next command.
        for s in self.node_state.iter_mut().filter(|s| matches!(s, NodeState::Voted(_) | NodeState::Error)) {
            *s = NodeState::Idle;
        }
        self.suggestion = None;
        if matches!(self.supervisor.lamp, Lamp::Passed | Lamp::Vetoed) {
            self.supervisor.lamp = Lamp::Asleep;
        }
        match router::classify(&line) {
            Intent::Empty => self.echo(""),
            Intent::Ask(q) => {
                self.echo(&line);
                self.ask(q);
            }
            Intent::Mission(brief) => {
                self.echo(&line);
                self.start_mission(brief);
            }
            Intent::Bypass(cmd) => {
                self.echo(&line);
                self.screen
                    .log(vec![Seg::new("! ", Ink::Alert), Seg::new("direct execution, council bypassed", Ink::Soft)]);
                self.execute(cmd);
            }
            Intent::Shell { cmd, risk } => {
                self.echo(&line);
                if self.builtin(&cmd) {
                    return;
                }
                match risk {
                    Some(risk) => self.start_deliberation(cmd, risk),
                    None => self.execute(cmd),
                }
            }
        }
    }
}
