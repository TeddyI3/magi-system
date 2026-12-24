//! The missions that are over: the shelf, for this session, and the archive, for good.

use super::{Mission, MissionMsg};
use crate::view::{Ink, Row, Seg};
use crate::{App, Msg};
use magi_mission::archive::Archive;
use std::sync::mpsc::RecvTimeoutError;
use std::time::{Duration, Instant};

/// How long magi waits, on leaving, for the CLIs to stop and the copies to go.
const LEAVING: Duration = Duration::from_secs(8);
/// How many missions that are over stay in memory with their whole view.
const SHELF: usize = 40;

impl App {
    /// The archive, where the settings put it.
    pub(crate) fn archive(&self) -> Option<Archive> {
        self.cfg.mission.archive_dir().map(Archive::new)
    }

    /// A mission is over: it goes to the archive, and to the shelf for F3.
    pub(super) fn shelve(&mut self, mut m: Mission, outcome: String) {
        let archive = self.archive();
        let (brief, project) = (m.brief.clone(), m.project.clone());
        match m.close(outcome, archive.as_ref()) {
            Ok(()) if archive.is_none() => {}
            Ok(()) => self.screen.log(vec![Seg::new(format!("任務 {} archived · F3", m.label()), Ink::Soft)]),
            Err(e) => self.screen.say(format!("◆ mission not archived: {e}"), Ink::Alert),
        }
        self.put_away(m);
        self.step_over(&brief, &project);
    }

    fn put_away(&mut self, m: Mission) {
        self.shelf.push(m);
        if self.shelf.len() > SHELF {
            self.shelf.remove(0);
            self.reading = self.reading.and_then(|i| i.checked_sub(1));
        }
    }

    /// F3 without a mission at work: the last one that is over, also from an earlier session.
    pub(crate) fn open_last_mission(&mut self) {
        if !self.shelf.is_empty() {
            self.reading = Some(self.shelf.len() - 1);
            return;
        }
        match self.archive().and_then(|a| a.list().into_iter().next()) {
            Some(e) => self.open_mission(&e.id),
            None => self.screen.log(vec![Seg::new("no mission yet · :mission <request>", Ink::Soft)]),
        }
    }

    /// `:missions <id>`: from the shelf, or read back from the archive.
    pub(crate) fn open_mission(&mut self, id: &str) {
        let id = id.trim().to_ascii_lowercase();
        if let Some(i) = self.shelf.iter().rposition(|m| m.name.as_deref() == Some(id.as_str())) {
            self.reading = Some(i);
            return;
        }
        match self.archive().and_then(|a| a.load(&id)) {
            Some(stored) => {
                self.put_away(Mission::from_archive(stored));
                self.reading = Some(self.shelf.len() - 1);
            }
            None => self.screen.say(format!("no mission {id} in the archive · :missions lists them"), Ink::Muted),
        }
    }

    /// `:missions`: the latest ones, the newest first.
    pub(crate) fn list_missions(&mut self) {
        let Some(a) = self.archive() else {
            self.screen.say("◆ no archive: HOME is not set", Ink::Alert);
            return;
        };
        let all = a.list();
        if all.is_empty() {
            self.screen.say("no mission yet · :mission <request>", Ink::Muted);
            return;
        }
        for e in all.iter().take(20) {
            let stat = if e.stat.is_empty() { String::new() } else { format!(" · {}", e.stat) };
            self.screen.push(
                Row::new(vec![
                    Seg::new(format!("{:<14}", e.id), Ink::Accent).bold(),
                    Seg::new(magi_text::one_line(&e.outcome, 60), Ink::Soft),
                    Seg::new(stat, Ink::Muted),
                    Seg::new(format!("  {}", magi_text::one_line(&e.brief, 70)), Ink::Text),
                ])
                .hang(16),
            );
        }
        let more = if all.len() > 20 { format!("{} more · ", all.len() - 20) } else { String::new() };
        let text = format!("{more}:missions <id> opens one · F3 the last · everything is in {}", a.dir().display());
        self.screen.push(Row::one(text, Ink::Muted).note());
    }

    /// Before leaving: a running mission is cancelled (and its copy removed), a
    /// ready one leaves its copy. Either way it is archived. Returns what to tell the user.
    pub fn shutdown(&mut self) -> Vec<String> {
        self.entrance.stop();
        let told = self.leave_mission();
        // Whoever was answering stops, and takes its copy of the project away.
        let deadline = Instant::now() + LEAVING;
        while self.entrance.busy() && Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(msg) => self.entrance.gone(&msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        told
    }

    fn leave_mission(&mut self) -> Vec<String> {
        let Some(mut m) = self.mission.take() else { return Vec::new() };
        let label = m.label();
        if let Some(worktree) = m.worktree.take() {
            let path = worktree.keep();
            self.shelve(m, format!("left when magi closed: the copy stays in {}", path.display()));
            return vec![format!("magi: the copy of mission {label} stays in {}", path.display())];
        }
        m.stop();
        // Wait for the thread to stop the CLI and remove the copy (a few seconds at most).
        let deadline = Instant::now() + LEAVING;
        while Instant::now() < deadline {
            match self.rx.recv_timeout(Duration::from_millis(100)) {
                Ok(Msg::Mission { msg: MissionMsg::Done(result), .. }) => {
                    // Finished just as you were leaving: it was running, so the copy goes as promised.
                    if let Ok(done) = result {
                        let _ = done.1.remove();
                    }
                    self.shelve(m, "cancelled when magi closed".into());
                    return vec![format!("magi: mission {label} cancelled")];
                }
                // It was one more round on a work that was ready: that work stays.
                Ok(Msg::Mission { msg: MissionMsg::Again(done, _), .. }) => {
                    let (report, worktree) = *done;
                    m.restore(report);
                    let path = worktree.keep();
                    self.shelve(m, format!("left when magi closed: the copy stays in {}", path.display()));
                    return vec![format!("magi: the copy of mission {label} stays in {}", path.display())];
                }
                Ok(msg) => self.entrance.gone(&msg),
                Err(RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        let dir = self.cfg.mission.dir().map(|d| d.display().to_string()).unwrap_or_default();
        self.shelve(m, format!("interrupted when magi closed; if a copy is left, it is in {dir}"));
        vec![format!("magi: mission {label} interrupted; if a copy is left, it is in {dir}")]
    }
}
