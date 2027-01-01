//! The keys of the mission view: an answer to whoever asked something, and the user's
//! decision at the end (apply, have what is left fixed, keep the copy, discard).

use super::{DIFF_BYTES, Mission, Stage, Tab};
use crate::view::{Ink, Row, Seg};
use crate::{App, Key};
use magi_mission::{Report, diff, errand, memory};

impl App {
    /// The keys while the mission view is open.
    pub(crate) fn on_mission_key(&mut self, key: Key) {
        if let Some(i) = self.reading {
            match (key, self.shelf.get_mut(i)) {
                (Key::Esc | Key::F(3), _) | (_, None) => self.reading = None,
                (Key::Char('N'), _) => self.not_asked(),
                (key, Some(m)) => browse(m, key),
            }
            return;
        }
        let Some(m) = self.mission.as_mut() else { return };
        let confirmed = std::mem::take(&mut m.confirm);
        m.refused = false;
        match key {
            Key::Esc | Key::F(3) => m.open = false,
            // A digit only picks: it may have been meant for the pages, a moment before.
            Key::Char(c @ '1'..='9') if m.question.is_some() => m.pick(c as usize - '1' as usize),
            Key::Enter if m.question.is_some() => {
                let picked = (m.picked + 1).to_string();
                self.answer_mission(&picked);
            }
            Key::Char('t') if m.question.is_some() => {
                m.open = false;
                if self.editor.is_empty() {
                    self.editor.set(":answer ");
                }
            }
            Key::Char('n') if m.has_notes() => m.leave_notes_out(),
            Key::Char('N') if m.question.is_none() => self.not_asked(),
            Key::Char('x') if !confirmed => m.confirm = true,
            Key::Char('x') if m.running() => {
                m.stop();
                let what = if m.again { "the work stays as it was" } else { "the copy goes away" };
                m.note(vec![Seg::new(format!("stopping the CLIs: {what}"), Ink::Alert)]);
            }
            Key::Char('x') => self.discard_mission(),
            Key::Char('a') if m.stage == Stage::Ready => {
                if m.report.as_ref().is_some_and(Report::clean_approval) {
                    self.apply_mission(false);
                } else {
                    m.refused = true;
                }
            }
            Key::Char('!') if m.stage == Stage::Ready => self.apply_mission(true),
            Key::Char('k') if m.stage == Stage::Ready => self.keep_mission(),
            Key::Char('f') if m.stage == Stage::Ready => self.resume_mission(),
            key => browse(m, key),
        }
    }

    fn apply_mission(&mut self, forced: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        let (Some(report), Some(worktree)) = (m.report.as_ref(), m.worktree.as_ref()) else { return };
        let forced = forced && !report.clean_approval();
        if let Err(e) = worktree.apply(&report.snapshot) {
            m.note(vec![Seg::new(format!("it does not apply to the project as it is now: {e}"), Ink::Alert)]);
            m.note(vec![Seg::new(
                "nothing was changed: k keeps the copy to merge it by hand, x discards it",
                Ink::Soft,
            )]);
            m.choose(Tab::Activity);
            m.scroll = usize::MAX;
            return;
        }
        let how = match report.objection() {
            Some(why) if forced => format!(" although {why}"),
            _ => String::new(),
        };
        let (label, stat, ink) = (m.label(), report.stat(), if forced { Ink::Accent } else { Ink::Good });
        self.screen.push(
            Row::new(vec![
                Seg::new(format!("mission {label} applied{how}"), ink).bold(),
                Seg::new(format!(" · {stat}"), Ink::Soft),
            ])
            .gutter(ink)
            .note(),
        );
        let commit = errand::commit(&m.project, &self.session.cwd);
        self.screen.push(Row::one("No commit was made. Check with git diff; then:", Ink::Muted).gutter(ink).note());
        self.propose(&commit);
        let forced = if forced { " (forced)" } else { "" };
        self.screen.log(vec![Seg::new(format!("任務 {label} applied{forced}"), ink)]);
        self.session.branch = magi_git::branch(&self.session.cwd);
        self.end_mission(format!("applied{how}"));
    }

    fn keep_mission(&mut self) {
        let Some(mut m) = self.mission.take() else { return };
        let Some(worktree) = m.worktree.take() else { return };
        let path = worktree.keep().display().to_string();
        for line in [
            format!("mission {}: the copy stays in {path}", m.label()),
            format!("to apply it:  git -C {path} diff HEAD | git apply"),
            format!("to remove it: git worktree remove --force {path}"),
        ] {
            self.screen.push(Row::one(line, Ink::Soft).gutter(Ink::Muted));
        }
        self.shelve(m, format!("kept: the copy stays in {path}"));
    }

    fn discard_mission(&mut self) {
        let Some(m) = &self.mission else { return };
        let text = format!("mission {} discarded: copy removed, project untouched", m.label());
        self.screen.push(Row::one(text, Ink::Muted).gutter(Ink::Muted).note());
        self.end_mission("discarded".into());
    }

    /// The copy is no longer needed: it goes, and the mission is archived.
    fn end_mission(&mut self, outcome: String) {
        let Some(mut m) = self.mission.take() else { return };
        if let Some(worktree) = m.worktree.take() {
            std::thread::spawn(move || worktree.remove());
        }
        self.shelve(m, outcome);
    }
}

impl Mission {
    /// Are there notes that the user can still take or leave?
    pub fn has_notes(&self) -> bool {
        self.stage == Stage::Ready && self.closed.is_none() && self.report.as_ref().is_some_and(|r| !r.notes.is_empty())
    }

    /// The work goes in without the notes.
    fn leave_notes_out(&mut self) {
        let (Some(report), Some(worktree)) = (self.report.as_mut(), self.worktree.as_ref()) else { return };
        let left = memory::leave_out(report, worktree);
        if left.is_ok() {
            self.diff = diff::lines(&report.snapshot.text(), DIFF_BYTES);
        }
        let (text, ink) = match left {
            Ok(()) => ("the notes are left out: the rest is as it was".to_string(), Ink::Soft),
            Err(e) => (format!("the notes could not be left out: {e}"), Ink::Alert),
        };
        self.note(vec![Seg::new(text, ink)]);
    }
}

/// The keys that only move around the pages, for a mission at work or over.
fn browse(m: &mut Mission, key: Key) {
    match key {
        Key::Tab | Key::Right => m.choose(m.tab.step(1)),
        Key::Left => m.choose(m.tab.step(-1)),
        Key::Char(c @ '1'..='6') => m.choose(Tab::ALL[c as usize - '1' as usize]),
        Key::Char('d') => m.choose(Tab::Diff),
        Key::Down => m.scroll = m.scroll.saturating_add(1),
        Key::Up => m.scroll = m.scroll.saturating_sub(1),
        Key::PageDown | Key::Char(' ') => m.scroll = m.scroll.saturating_add(15),
        Key::PageUp => m.scroll = m.scroll.saturating_sub(15),
        Key::Home => m.scroll = 0,
        Key::End => m.scroll = usize::MAX,
        _ => {}
    }
}
