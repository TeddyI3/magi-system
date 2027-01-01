//! What is remembered, in the shell: `:notes` shows the notes of the project where it is and the
//! user's own, `:note` and `:prefer` write one. Which of them go along with a request, and what a
//! mission proposes, is in [`magi_mission::memory`].

use crate::App;
use crate::view::{Ink, Row, Seg};
use magi_mission::memory::{self, Tone};

impl App {
    /// `:notes [words]`: all of them, the one with that name, or those about these words.
    pub(super) fn show_notes(&mut self, asked: &str) {
        for line in memory::show(&memory::project(&self.session.cwd), &self.cfg.memory, asked) {
            let segs = line.into_iter().map(|(tone, text)| match tone {
                Tone::Title => Seg::new(text, Ink::Text).bold(),
                Tone::Name => Seg::new(text, Ink::Accent),
                Tone::Plain => Seg::new(text, Ink::Text),
                Tone::Faint => Seg::new(text, Ink::Muted),
                Tone::Warning => Seg::new(text, Ink::Alert),
            });
            self.screen.push(Row::new(segs.collect()).hang(4));
        }
    }

    /// `:note fact` for this project, `:prefer wish` for all of them, in the user's own words.
    pub(super) fn write_note(&mut self, said: &str, own: bool) {
        if said.is_empty() {
            return self.show_notes("");
        }
        let (text, ink) = match memory::write(&self.session.cwd, said, own, &self.cfg.memory) {
            Ok(file) => {
                let who = if own { "every project" } else { "this project" };
                (format!("◆ noted, for whoever works on {who}: {}", file.display()), Ink::Good)
            }
            Err(e) => (format!("◆ not noted: {e}"), Ink::Alert),
        };
        self.screen.say(text, ink);
    }
}
