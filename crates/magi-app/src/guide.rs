//! The project's guide (`MAGI.md`) in the shell: `:guide` shows it, `:guide approve`
//! approves it, and its commands start missions as if they were programs.

use crate::App;
use crate::view::{Ink, Row, Seg};
use magi_mission::Register;
use magi_mission::guide::{self, Brief, Guide};
use std::path::Path;

fn first_word(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or_default()
}

impl App {
    /// What the mission is asked: with the project's guide, with what the missions it names
    /// have found, and with what magi remembers of the project. `None` (and a message) when
    /// it cannot start.
    pub(super) fn brief_for(&mut self, request: &str, cwd: &Path) -> Option<Brief> {
        let brief = self.guided(request, cwd)?;
        let root = magi_git::toplevel(cwd).unwrap_or_else(|| cwd.to_path_buf());
        let brief = match self.archive() {
            Some(a) => brief.recalling(&a).knowing(&Register::of(&a, &root)),
            None => brief,
        };
        Some(brief.remembering(cwd, &self.cfg.memory))
    }

    /// With the project's guide once the user has approved it. `None` (and a message) when
    /// the request is a command of a guide not approved yet.
    fn guided(&mut self, request: &str, cwd: &Path) -> Option<Brief> {
        match Guide::find(cwd) {
            None => Some(Brief::plain(request)),
            Some(Err(e)) => {
                self.screen.say(format!("◆ {}: {e} — the mission runs without it", guide::FILE), Ink::Accent);
                Some(Brief::plain(request))
            }
            Some(Ok(g)) if g.approved() => {
                let what = match g.command(first_word(request)) {
                    Some(c) => format!("the guide's command \"{}\"", magi_text::one_line(&c.title, 60)),
                    None => "with the project's guide".to_string(),
                };
                self.screen.log(vec![Seg::new(format!("{} · {what}", guide::FILE), Ink::Soft)]);
                Some(g.brief(request))
            }
            Some(Ok(g)) => {
                let file = guide::FILE;
                if g.command(first_word(request)).is_some() {
                    let text = format!("◆ that is a command of {file}, which you have not approved: :guide to read it");
                    self.screen.say(text, Ink::Accent);
                    return None;
                }
                let text = format!("◆ {file} is not approved: the mission runs without it (:guide to read it)");
                self.screen.say(text, Ink::Muted);
                Some(Brief::plain(request))
            }
        }
    }

    /// A command of the project's guide typed as a line (`compile`, `audit core/`): a
    /// mission. A real program of the same name always wins.
    pub(super) fn guide_command(&mut self, line: &str) -> bool {
        let parsed = magi_router::lexer::parse(line);
        let Some(word) = parsed.simple().and_then(|c| c.words.first().cloned()) else { return false };
        let path = self.session.var("PATH").map(str::to_string).or_else(|| std::env::var("PATH").ok());
        if magi_shell::on_path(&word, path.as_deref()) {
            return false;
        }
        let Some(Ok(g)) = Guide::find(&self.session.cwd) else { return false };
        if g.command(&word).is_none() {
            return false;
        }
        self.start_mission(line.to_string(), None);
        true
    }

    /// `:guide`: the project's guide, its commands and whether it is approved.
    pub(super) fn show_guide(&mut self) {
        let g = match Guide::find(&self.session.cwd) {
            None => {
                let what = "write there the instructions every model of a mission should follow";
                return self.screen.say(format!("no {} in this project: {what}", guide::FILE), Ink::Muted);
            }
            Some(Err(e)) => return self.screen.say(format!("◆ {}: {e}", guide::FILE), Ink::Alert),
            Some(Ok(g)) => g,
        };
        let approved = g.approved();
        let (state, ink) = if approved { ("approved", Ink::Good) } else { ("not approved", Ink::Accent) };
        self.screen.push(Row::new(vec![
            Seg::new(format!("{} ", guide::FILE), Ink::Text).bold(),
            Seg::new(state, ink),
            Seg::new(format!("  {} · {} KiB", g.path.display(), g.text.len() / 1024), Ink::Muted),
        ]));
        for c in &g.commands {
            let other = if c.names.len() > 1 { format!(" ({})", c.names[1..].join(", ")) } else { String::new() };
            self.screen.push(Row::new(vec![
                Seg::new(format!("  {:<14}", magi_text::one_line(&c.names[0], 14)), Ink::Accent),
                Seg::new(format!("{}{other}", magi_text::one_line(&c.title, 70)), Ink::Text),
            ]));
        }
        if !g.imports.is_empty() {
            let shown: Vec<String> = g.imports.iter().map(|p| magi_text::one_line(p, 80)).collect();
            self.screen.push(Row::one(format!("  imports {}", shown.join(", ")), Ink::Muted).hang(2));
        }
        for m in &g.missing {
            self.screen.say(format!("  not imported: {}", magi_text::one_line(m, 100)), Ink::Accent);
        }
        if !approved {
            let text =
                "  read it, then :guide approve: every model of a mission will follow it as your own instructions";
            self.screen.say(text, Ink::Muted);
        }
    }

    /// `:guide approve`: the user approves the guide as it is now.
    pub(super) fn approve_guide(&mut self) {
        let (text, ink) = match Guide::find(&self.session.cwd) {
            Some(Ok(g)) => match g.approve() {
                Ok(()) => (format!("◆ {} approved; if it changes, magi asks again", guide::FILE), Ink::Good),
                Err(e) => (format!("◆ {e}"), Ink::Alert),
            },
            Some(Err(e)) => (format!("◆ {}: {e}", guide::FILE), Ink::Alert),
            None => (format!("no {} in this project", guide::FILE), Ink::Muted),
        };
        self.screen.say(text, ink);
    }
}
