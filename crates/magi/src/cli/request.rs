//! The one entrance without the TUI: `--ask`, and what `--mission` turns out to need no
//! mission for. Who is asked goes to stderr, the answer or the command to stdout. Nothing
//! runs here: a command is printed, and the user runs it.

use anyhow::{Result, anyhow};
use magi_angels::{Entry, Want, enter};
use magi_council::engine::{self, Responder};
use magi_council::seele::{self, Review, Subject};
use magi_mission::archive::Archive;
use magi_mission::inquiry::{self, Inquiry};
use magi_mission::register::ASKED;
use magi_mission::{Register, Sent, Team};
use magi_text as text;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

/// The question as it was put, and what the shell would show of it.
struct Asked<'a> {
    request: &'a str,
    cwd: &'a Path,
    context: String,
    memory: String,
}

impl<'a> Asked<'a> {
    fn new(request: &'a str, cwd: &'a Path, team: &Team) -> Asked<'a> {
        let context = format!("directory: {}", cwd.display());
        let memory = remembered(cwd, team).map(|(_, known, _)| known.note(ASKED)).unwrap_or_default();
        Asked { request, cwd, context, memory }
    }

    fn inquiry(&'a self, entry: &'a Entry) -> Inquiry<'a> {
        let Asked { request, cwd, context, memory } = self;
        Inquiry { request, context, cwd, entry, quotas: [None; 3], memory }
    }
}

/// The archive, what it knows of the project of `cwd`, and where that is.
fn remembered(cwd: &Path, team: &Team) -> Option<(Archive, Register, PathBuf)> {
    let archive = team.cfg.mission.archive_dir().map(Archive::new)?;
    let root = magi_git::toplevel(cwd).unwrap_or_else(|| cwd.to_path_buf());
    let known = Register::of(&archive, &root);
    Some((archive, known, root))
}

fn tell(s: &Sent) {
    let why = if s.why.is_empty() { String::new() } else { format!(" · {}", s.why) };
    let secrets = match s.redacted {
        0 => String::new(),
        1 => " · 1 secret redacted".to_string(),
        n => format!(" · {n} secrets redacted"),
    };
    eprintln!("◆ {} ({}) {}{why}{secrets}", s.who(), s.model, s.sees.label());
}

/// `magi --ask "question"`: whatever it is, it is answered.
pub fn ask(question: &str, team: &Team, cancel: &AtomicBool) -> Result<()> {
    let entry = Entry { want: Want::Answer, ..enter(question, question, false, &team.choir.metatron, cancel) };
    let cwd = std::env::current_dir()?;
    if Want::sure(question) == Some(Want::Work) {
        eprintln!("note: to have it done rather than answered: magi --mission \"…\"");
    }
    answer(&Asked::new(question, &cwd, team), &entry, team, cancel)
}

fn answer(asked: &Asked, entry: &Entry, team: &Team, cancel: &AtomicBool) -> Result<()> {
    let told = inquiry::answer(&asked.inquiry(entry), team, cancel, &tell).map_err(|e| anyhow!(e))?;
    let body = text::clean(&told.what);
    println!("{}", body.trim());
    if !told.tokens.is_zero() {
        eprintln!("◆ {}", told.tokens.label());
    }
    objections(asked, told.from.by, &body, engine::suggestion(&body), team);
    Ok(())
}

/// The command for a program that is there: printed, never run.
fn command(asked: &Asked, entry: &Entry, team: &Team, cancel: &AtomicBool) -> Result<()> {
    let told = inquiry::command(&asked.inquiry(entry), team, cancel, &tell).map_err(|e| anyhow!(e))?;
    let p = &told.what;
    if p.command.is_empty() {
        println!("nothing here does it: {}", p.why);
        return Ok(());
    }
    eprintln!("◆ {}", p.why);
    println!("{}", p.command);
    if !p.missing.is_empty() {
        eprintln!("◆ to write between the quotes: {}", p.missing.join(", "));
    }
    eprintln!("◆ nothing was run: the command is yours to run");
    objections(asked, told.from.by, &p.why, Some(p.command.clone()), team);
    Ok(())
}

/// SEELE on what a node of the council said: silent, unless it objects.
fn objections(asked: &Asked, by: Responder, said: &str, suggestion: Option<String>, team: &Team) {
    let Responder::Node(id) = by else { return };
    let seele = &team.seele;
    let alarms = seele::answer_alarms(seele, &asked.context, said, suggestion.as_deref());
    if alarms.is_empty() {
        return;
    }
    let (cwd, git) = (asked.cwd.display().to_string(), magi_git::status(asked.cwd));
    let subject =
        Subject::Answer { by: id.name(), question: asked.request, answer: said, suggestion: suggestion.as_deref() };
    let case = Review { subject, alarms: &alarms, cwd: &cwd, git_status: &git };
    let ruled = seele::review(seele, &case);
    let helps = seele::helps(seele, &case, &ruled);
    let ruling = seele::settle(seele, ruled.map(|x| x.0).map_err(|e| format!("{e:#}")));
    if ruling.is_veto() {
        let (kanji, label, why) = (ruling.kanji(), ruling.label(), seele::describe(&alarms));
        eprintln!("SEELE {kanji} {label} · {} · {why} ({})", ruling.reason(), seele.label());
    }
    if helps {
        super::safer_way(seele, &case, ruling.reason()).iter().for_each(|l| eprintln!("{l}"));
    }
}

/// What `--mission` was asked needs no mission: it is answered, or the command is told, or
/// how to go on. `false`: it is work.
pub(super) fn less(request: &str, cwd: &Path, team: &Team, cancel: &AtomicBool) -> Result<bool> {
    let entry = enter(request, request, true, &team.choir.metatron, cancel);
    if entry.want == Want::Work {
        return Ok(false);
    }
    eprintln!("◆ {} ({}): it needs no mission", entry.label(), entry.by);
    let asked = Asked::new(request, cwd, team);
    match entry.want {
        Want::Run => command(&asked, &entry, team, cancel)?,
        Want::Resume => go_on(cwd, team),
        _ => answer(&asked, &entry, team, cancel)?,
    }
    Ok(true)
}

/// Where the last mission here stopped, and the line that goes on from there.
fn go_on(cwd: &Path, team: &Team) {
    let on = remembered(cwd, team).and_then(|(archive, known, root)| known.onward(&archive, &root));
    match on {
        None => println!("nothing to go on from: no mission has worked here yet"),
        Some(on) => {
            eprintln!("◆ {}", on.why);
            on.line.iter().for_each(|l| println!("{}", outside(l)));
        }
    }
}

/// A line of the shell, for whoever is not in it: `:audit the login` → `magi --audit 'the login'`.
fn outside(line: &str) -> String {
    let Some(rest) = line.strip_prefix(':') else { return line.to_string() };
    let (word, what) = rest.split_once(' ').unwrap_or((rest, ""));
    if what.is_empty() { format!("magi --{word}") } else { format!("magi --{word} '{}'", what.replace('\'', "'\\''")) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_the_shell_is_told_as_a_command() {
        assert_eq!(outside(":mission fix what aud_261224 found"), "magi --mission 'fix what aud_261224 found'");
        assert_eq!(outside(":audit"), "magi --audit");
        assert_eq!(outside(":test it's slow"), r"magi --test 'it'\''s slow'");
        assert_eq!(outside("git apply /x/diff.patch"), "git apply /x/diff.patch");
    }
}
