//! Keys and submission. Keys arrive already translated by the interface into
//! [`Key`]: the app does not know which terminal library read them. During a vote
//! they go to the council's page, with the mission page open they go there,
//! otherwise to the command line.

use super::entrance::Door;
use super::view::{Ink, Seg};
use super::{App, Lamp, NodeState};
use magi_router::{self as router, Intent};

/// A key, independent of the terminal library.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    /// Ctrl + a character (Ctrl+Space arrives as `Ctrl(' ')`).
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
        // Whatever is on screen can be copied.
        if key == Key::F(4) {
            return self.copy();
        }
        if self.deliberation.is_some() {
            self.on_deliberation_key(key);
            return;
        }
        if self.shown().is_some() {
            self.on_mission_key(key);
            return;
        }
        match key {
            Key::Ctrl('c') => match &self.running {
                Some(r) => magi_shell::interrupt(r.pid),
                None if self.editor.is_empty() => self.entrance.stop(),
                None => self.editor.clear(),
            },
            Key::Ctrl('d') if self.editor.is_empty() => self.request_quit(),
            Key::Ctrl('u') => self.editor.clear(),
            Key::Ctrl('a') => self.editor.home(),
            Key::Ctrl('e') => self.editor.end(),
            Key::Ctrl('w') => self.editor.kill_word(),
            Key::Ctrl('k') => self.editor.kill_to_end(),
            Key::Ctrl('l') => self.reset_context(true),
            Key::Ctrl(' ') => self.editor.prefix("? "),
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
                None => self.open_last_mission(),
            },
            Key::F(5) => self.further(),
            Key::Enter => self.submit(),
            _ => {}
        }
    }

    /// Pasted text goes on the command line, whole: newlines never run anything.
    pub fn on_paste(&mut self, text: &str) {
        if self.help || self.deliberation.is_some() || self.shown().is_some() {
            return;
        }
        // Terminals paste a newline as `\r`: here it is a new line, not a line rewritten
        // over the previous one (as `clean` reads it in a command's output).
        let text = magi_text::clean(&text.replace("\r\n", "\n").replace('\r', "\n"));
        let text = text.trim_end_matches('\n');
        text.chars().for_each(|c| self.editor.insert(c));
        self.entrance.pasted.push(text.to_string());
    }

    /// The interface tells how far the contents scroll, since it wraps the lines.
    pub fn clamp_scroll(&mut self, transcript: Option<usize>, mission: Option<usize>) {
        if let Some(max) = transcript {
            self.screen.scroll = self.screen.scroll.min(max);
        }
        if let (Some(m), Some(max)) = (self.shown_mut(), mission) {
            m.scroll = m.scroll.min(max);
        }
    }

    /// Tab: the suggested command goes on the command line, it is never run directly.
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
        self.quit_armed = matches!(self.editor.text().trim(), "exit" | "quit" | "logout" | ":q") && self.quit_armed;
        if self.running.is_some() {
            self.screen.log(vec![Seg::new("command running · Ctrl+C to interrupt it", Ink::Alert)]);
            return;
        }
        let (line, pasted) = (self.editor.submit(), std::mem::take(&mut self.entrance.pasted));
        let own = |request: &str| router::own_words(request, &pasted);
        // The lights of the last vote go out with the next command.
        for s in self.node_state.iter_mut().filter(|s| matches!(s, NodeState::Voted(_) | NodeState::Error)) {
            *s = NodeState::Idle;
        }
        self.suggestion = None;
        self.supervisor.helping = None;
        self.entrance.next = None;
        if matches!(self.supervisor.lamp, Lamp::Passed | Lamp::Vetoed) {
            self.supervisor.lamp = Lamp::Asleep;
        }
        match router::classify(&line) {
            Intent::Empty => self.echo(""),
            Intent::Ask(q) => {
                self.echo(&line);
                let own = own(&q);
                self.enter(q, own, Door::Any);
            }
            Intent::Mission { brief, course } => {
                self.echo(&line);
                match course {
                    None => {
                        let own = own(&brief);
                        self.enter(brief, own, Door::Work);
                    }
                    asked => self.start_mission(brief, asked),
                }
            }
            Intent::Base(request) => {
                self.echo(&line);
                self.start_base(request);
            }
            Intent::Dispatch(request) => {
                self.echo(&line);
                self.dispatch(request);
            }
            Intent::Answer(said) => {
                self.echo(&line);
                self.answer_mission(&said);
            }
            Intent::Goal(said) => {
                self.echo(&line);
                self.goal(said);
            }
            Intent::Missed(said) => {
                self.echo(&line);
                self.missed(&said);
            }
            Intent::Note { text, own } => {
                self.echo(&line);
                self.write_note(&text, own);
            }
            Intent::Notes(words) => {
                self.echo(&line);
                self.show_notes(&words);
            }
            Intent::Bypass(cmd) => {
                self.echo(&line);
                self.screen
                    .log(vec![Seg::new("! ", Ink::Alert), Seg::new("direct execution, council bypassed", Ink::Soft)]);
                self.execute(cmd);
            }
            Intent::Shell { cmd, risk } => {
                self.echo(&line);
                if self.builtin(&cmd) || self.guide_command(&cmd) {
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
