//! Missions without the TUI: `--mission`, `--test`, `--audit`, and `--dispatch` for
//! Metatron's analysis alone. Progress goes to stderr, the result to stdout in Markdown
//! (`magi --audit > report.md`). What an archangel asks is answered from the terminal, if
//! there is one. If there is something to apply, a line from stdin decides: `a` applies (if
//! nothing stands in the way: see [`Report::objection`]), `f` has what is left fixed, `!`
//! applies anyway, `x` discards, otherwise the copy stays.

use super::request;
use anyhow::{Result, anyhow, bail};
use magi_angels::{AgentEvent, Casting, Want, enter};
use magi_app::Mission;
use magi_mission::archive::Archive;
use magi_mission::guide::{self, Brief, Guide};
use magi_mission::{Course, Event, Left, Question, Register, Report, Team, Worktree, base, errand};
use magi_router as router;
use magi_text as text;
use std::io::{BufRead, IsTerminal};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The analysis fits the narrowest terminals.
const WIDTH: usize = 80;

/// What the mission is asked: with the project's guide, with what the missions it names
/// have found, and with what magi remembers of the project.
fn brief_for(request: &str, cwd: &Path, archive: Option<&Archive>, team: &Team) -> Result<Brief> {
    let brief = guided(request, cwd)?;
    let root = magi_git::toplevel(cwd).unwrap_or_else(|| cwd.to_path_buf());
    let brief = match archive {
        Some(a) => brief.recalling(a).knowing(&Register::of(a, &root)),
        None => brief,
    };
    Ok(brief.remembering(cwd, &team.cfg.memory))
}

/// Commit, push, create a remote: no mission can. Prints the commands that do it.
fn git_errand(request: &str, project: &Path) -> Result<bool> {
    let Some(e) = errand::errand(request, project, &std::env::current_dir()?) else { return Ok(false) };
    if !e.steps.is_empty() {
        eprintln!("{}:", errand::WHY);
    }
    propose(&e);
    Ok(true)
}

fn propose(e: &errand::Errand) {
    e.steps.iter().for_each(|s| println!("{}  # {}", s.cmd, s.what));
    e.notes.iter().for_each(|n| eprintln!("note: {n}"));
}

/// With the project's guide, if the user has approved it.
fn guided(request: &str, cwd: &Path) -> Result<Brief> {
    let g = match Guide::find(cwd) {
        None => return Ok(Brief::plain(request)),
        Some(Err(e)) => {
            eprintln!("warning: {}: {e}; the mission runs without it", guide::FILE);
            return Ok(Brief::plain(request));
        }
        Some(Ok(g)) => g,
    };
    let command = request.split_whitespace().next().and_then(|w| g.command(w));
    if g.approved() {
        match command {
            Some(c) => eprintln!("{}: the guide's command \"{}\"", guide::FILE, text::one_line(&c.title, 60)),
            None => eprintln!("{}: the mission follows the project's guide", guide::FILE),
        }
        return Ok(g.brief(request));
    }
    if command.is_some() {
        bail!("that is a command of {}, which you have not approved: magi --guide to read it", guide::FILE);
    }
    eprintln!("warning: {} is not approved: the mission runs without it (magi --guide)", guide::FILE);
    Ok(Brief::plain(request))
}

/// `magi --dispatch "request"`: who would do what, and why. Nothing starts.
pub fn dispatch(request: &str, team: &Team, cancel: &AtomicBool) -> Result<()> {
    if request.is_empty() {
        bail!("usage: magi --dispatch \"request\"");
    }
    let cwd = std::env::current_dir()?;
    if git_errand(request, &cwd)? {
        return Ok(());
    }
    let archive = team.cfg.mission.archive_dir().map(Archive::new);
    let brief = brief_for(request, &cwd, archive.as_ref(), team)?;
    let entry = enter(request, request, true, &team.choir.metatron, cancel);
    if entry.want != Want::Work && brief.course.is_none() {
        println!("METATRON {} ({}): it needs no mission", entry.label(), entry.by);
        return Ok(());
    }
    let c = magi_mission::dispatch(&brief, &cwd, team, cancel).map_err(|e| anyhow!(e))?;
    let why = if c.reading.reason.is_empty() { String::new() } else { format!(" · {}", c.reading.reason) };
    println!("METATRON {}{why} ({})", c.reading.label(), c.reading.by);
    table(&c).iter().for_each(|l| println!("{l}"));
    Ok(())
}

fn table(c: &Casting) -> Vec<String> {
    c.analysis.lines(WIDTH)
}

fn clock(d: Duration) -> String {
    format!("[{:02}:{:02}]", d.as_secs() / 60, d.as_secs() % 60)
}

/// What a terminal without pages needs to know beyond the activity: who is at work, the
/// analysis, the plan.
fn aside(m: &Mission, e: &Event) -> Vec<String> {
    match e {
        Event::Agent(AgentEvent::Started { angel, node, model, task, .. }) => {
            vec![format!("{} of {} ({model}) is {}: {task}", angel.name(), node.name(), m.verb(*angel))]
        }
        Event::Cast(c) => table(c),
        Event::Planned { plan, .. } => plan.as_text().lines().map(String::from).collect(),
        Event::Files(files) if files.len() != m.files.len() => {
            let last = files.last().map(|f| text::one_line(f, 120)).unwrap_or_default();
            vec![format!("files changed: {} (… {last})", files.len())]
        }
        _ => Vec::new(),
    }
}

/// Tells an event as it arrives and makes it part of the mission.
fn follow(m: &mut Mission, e: Event, archive: Option<&Archive>) {
    let (told, more, cast) = (m.timeline.len(), aside(m, &e), matches!(e, Event::Cast(_)));
    m.take(e);
    if let Some(a) = archive.filter(|_| cast) {
        m.christen(a);
    }
    tell(m, told);
    more.iter().for_each(|l| eprintln!("        {l}"));
}

/// The lines of the activity from the `from`-th on.
fn tell(m: &Mission, from: usize) {
    m.timeline[from..].iter().for_each(|l| eprintln!("{} {}", clock(m.elapsed()), l.row.text()));
}

/// Runs a mission to its end. `asked` is the course the user named, if any.
pub fn mission(request: &str, asked: Option<Course>, team: &Team, cancel: &AtomicBool) -> Result<()> {
    let request = asked.map_or(request.to_string(), |c| router::whole(c, request.to_string()));
    if request.is_empty() {
        bail!("usage: magi --mission \"request\"");
    }
    let cwd = std::env::current_dir()?;
    if asked.is_none() && git_errand(&request, &cwd)? {
        return Ok(());
    }
    let archive = team.cfg.mission.archive_dir().map(Archive::new);
    let task = brief_for(&request, &cwd, archive.as_ref(), team)?.on(asked);
    // The user named the course, or a command of the project's guide: it is work.
    if task.course.is_none() && request::less(&request, &cwd, team, cancel)? {
        return Ok(());
    }
    carry_out(request, task, asked, cwd, team, cancel)
}

/// `magi --base [request]`: a mission on magi's own source; without a request, on what
/// went wrong in the missions so far.
pub fn base(request: &str, team: &Team, cancel: &AtomicBool) -> Result<()> {
    let request = if request.is_empty() { base::IMPROVE } else { request };
    let cwd = base::source(&std::env::current_dir()?).ok_or_else(|| anyhow!(base::NO_SOURCE))?;
    if git_errand(request, &cwd)? {
        return Ok(());
    }
    let archive = team.cfg.mission.archive_dir().map(Archive::new);
    let task = brief_for(request, &cwd, archive.as_ref(), team)?;
    let task = task.learning(archive.as_ref()).ok_or_else(|| anyhow!(base::NO_LESSONS))?;
    if request == base::IMPROVE {
        eprintln!("what went wrong so far, as the models will read it:");
        archive.iter().flat_map(base::lessons).for_each(|l| eprintln!("  {}", l.line()));
    }
    carry_out(request.to_string(), task, None, cwd, team, cancel)
}

fn carry_out(
    request: String,
    task: Brief,
    asked: Option<Course>,
    cwd: PathBuf,
    team: &Team,
    cancel: &AtomicBool,
) -> Result<()> {
    let parent = team.cfg.mission.dir().ok_or_else(|| anyhow!("nowhere to create the copy: HOME is not set"))?;
    let archive = team.cfg.mission.archive_dir().map(Archive::new);
    let prepared = magi_mission::prepare(&cwd, &parent).map_err(|e| anyhow!(e))?;
    let project = magi_git::toplevel(&cwd).unwrap_or(cwd);
    let mut m = Mission::new(0, request, project, asked);
    m.recalled(&task.recalled);
    m.remembered(&task.known);
    m.prepared(prepared.worktree.path().to_path_buf(), &prepared.carried, prepared.created);
    tell(&m, 0);
    eprintln!("working copy: {}", prepared.worktree.path().display());

    let m = Mutex::new(m);
    let at = || m.lock().unwrap_or_else(PoisonError::into_inner);
    let emit = |e: Event| follow(&mut at(), e, archive.as_ref());
    let ask = |q: &Question| ask(q, cancel);
    let close = |outcome: String| {
        let mut m = at();
        match m.close(outcome, archive.as_ref()) {
            Ok(()) if archive.is_none() => {}
            Ok(()) => eprintln!("archived as {0} · magi --missions {0}", m.label()),
            Err(e) => eprintln!("warning: the mission was not archived: {e}"),
        }
    };
    let mut done = match magi_mission::run(&task, prepared.worktree, team, cancel, &emit, &ask) {
        Ok(done) => done,
        Err(e) => {
            close(if e == magi_mission::CANCELLED { "cancelled".to_string() } else { format!("failed: {e}") });
            bail!(e);
        }
    };
    let outcome = loop {
        let (mut report, worktree) = done;
        let made = report.course == Course::Create;
        at().finish(report.clone());
        println!("{}\nresult: {}", at().results(), report.stat());
        if !report.has_work() {
            // Nothing to apply: the report is all there is.
            let outcome = if made { "ended without changing a file" } else { "report" };
            break worktree.remove().map(|()| outcome.to_string()).map_err(|e| anyhow!(e));
        }
        // From here Ctrl+C leaves at once, touching nothing: the copy stays where it is.
        cancel.store(true, Ordering::Relaxed);
        match decide(&mut report, worktree) {
            Ok(Choice::Over(outcome)) => break Ok(outcome),
            Err(e) => break Err(e),
            Ok(Choice::Again(left, worktree)) => {
                cancel.store(false, Ordering::Relaxed);
                at().resume(left);
                let (report, worktree, went) =
                    magi_mission::again(&task, (report, worktree), team, cancel, &emit, &ask);
                if let Err(e) = went {
                    at().restore(report.clone());
                    eprintln!("one more round: {e}. The work is as it was before it");
                }
                done = (report, worktree);
            }
        }
    };
    close(outcome.as_ref().map_or_else(|e| e.to_string(), String::clone));
    outcome.map(|_| ())
}

/// Asks the user, on a terminal: an empty line takes the first answer, what the archangel
/// would do. `None` when there is nobody to ask, or the user stops the mission instead.
fn ask(q: &Question, cancel: &AtomicBool) -> Option<String> {
    if !std::io::stdin().is_terminal() {
        return None;
    }
    q.options.iter().enumerate().for_each(|(i, o)| eprintln!("  {} {o}", i + 1));
    loop {
        eprint!("a number, your own words, or Enter for 1 > ");
        let said = line(cancel)?;
        match q.read(if said.trim().is_empty() { "1" } else { &said }) {
            Some(answer) => return Some(answer),
            None => eprintln!("from 1 to {}", q.options.len()),
        }
    }
}

/// A line from the terminal. Ctrl+C does not wake who reads it: another thread reads, and
/// this one looks at the flag.
fn line(cancel: &AtomicBool) -> Option<String> {
    let (tx, rx) = channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let read = std::io::stdin().lock().read_line(&mut line);
        let _ = tx.send(read.ok().filter(|n| *n > 0).map(|_| line));
    });
    loop {
        match rx.recv_timeout(Duration::from_millis(200)) {
            Ok(line) => return line,
            Err(RecvTimeoutError::Timeout) if !cancel.load(Ordering::Relaxed) => {}
            Err(_) => return None,
        }
    }
}

/// What the user does with the work.
enum Choice {
    /// How it ended, for the archive.
    Over(String),
    Again(Left, Worktree),
}

fn decide(report: &mut Report, worktree: Worktree) -> Result<Choice> {
    let copy = worktree.path().display().to_string();
    let left = report.left();
    let first = left.map(|l| format!("f {} · ", l.label())).unwrap_or_default();
    let apply_key = match report.objection() {
        None => "a apply".to_string(),
        Some(why) => format!("! apply anyway ({why})"),
    };
    let answer = loop {
        let notes = if report.notes.is_empty() { "" } else { "n leave the notes out · " };
        eprint!("\n{first}{apply_key} · {notes}x discard · Enter: keep the copy > ");
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != "n" || report.notes.is_empty() {
            break answer;
        }
        magi_mission::memory::leave_out(report, &worktree).map_err(|e| anyhow!(e))?;
        eprintln!("the notes are left out");
    };
    if let Some(left) = left.filter(|_| answer.trim() == "f") {
        return Ok(Choice::Again(left, worktree));
    }
    settle(answer.trim(), report, worktree, copy).map(Choice::Over)
}

fn settle(answer: &str, report: &Report, worktree: Worktree, copy: String) -> Result<String> {
    match answer {
        "a" if report.clean_approval() => apply(report, worktree, false),
        "!" => apply(report, worktree, true),
        "a" => {
            let why = report.objection().unwrap_or("not approved");
            println!("not applied: {why}, so it takes !. The copy stays in {copy}");
            worktree.keep();
            Ok(format!("kept ({why}): the copy stays in {copy}"))
        }
        "x" => {
            worktree.remove().map_err(|e| anyhow!(e))?;
            println!("discarded: copy removed, project untouched");
            Ok("discarded".into())
        }
        _ => {
            worktree.keep();
            println!("the copy stays in {copy}");
            println!("  to apply it:  git -C {copy} diff --cached --binary --find-renames=100% HEAD | git apply");
            println!("                (or git apply the diff.patch that magi --missions names)");
            println!("  to remove it: git worktree remove --force {copy}");
            Ok(format!("kept: the copy stays in {copy}"))
        }
    }
}

fn apply(report: &Report, worktree: Worktree, forced: bool) -> Result<String> {
    if let Err(e) = worktree.apply(&report.snapshot) {
        let path = worktree.keep();
        bail!("the diff does not apply to the project as it is now: {e}. The copy stays in {}", path.display());
    }
    let how = report.objection().filter(|_| forced).map(|why| format!(" although {why}")).unwrap_or_default();
    println!("applied{how}: {} · no commit was made: check with git diff, then:", report.stat());
    propose(&errand::commit(worktree.repo(), &std::env::current_dir()?));
    worktree.remove().map_err(|e| anyhow!(e))?;
    Ok(format!("applied{how}"))
}
