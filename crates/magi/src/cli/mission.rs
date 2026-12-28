//! Missions without the TUI: `--mission`, `--test`, `--audit`, and `--dispatch` for
//! Metatron's analysis alone. Progress goes to stderr, the result to stdout in Markdown
//! (`magi --audit > report.md`). If there is something to apply, a line from stdin
//! decides: `a` applies (if nothing stands in the way: see [`Report::objection`]), `!`
//! applies anyway, `n` leaves out the notes that the mission proposes, `x` discards, otherwise the
//! copy stays.

use anyhow::{Result, anyhow, bail};
use magi_angels::{AgentEvent, Casting};
use magi_app::Mission;
use magi_mission::archive::Archive;
use magi_mission::guide::{self, Brief, Guide};
use magi_mission::memory;
use magi_mission::{Course, Event, Report, Team, Worktree, base, errand};
use magi_router as router;
use magi_text as text;
use std::io::BufRead;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

/// The analysis fits the narrowest terminals.
const WIDTH: usize = 80;

/// What the mission is asked: with the project's guide, with what the missions it names have
/// found and with what is remembered.
fn brief_for(request: &str, cwd: &Path, archive: Option<&Archive>, team: &Team) -> Result<Brief> {
    let brief = guided(request, cwd)?;
    let brief = match archive {
        Some(a) => brief.recalling(a),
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
    e.steps.iter().for_each(|s| println!("{}  # {}", s.cmd, s.what));
    e.notes.iter().for_each(|n| eprintln!("note: {n}"));
    Ok(true)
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
    let emit = |e: Event| follow(&mut m.lock().unwrap_or_else(PoisonError::into_inner), e, archive.as_ref());
    let result = magi_mission::run(&task, prepared.worktree, team, cancel, &emit);
    let mut m = m.into_inner().unwrap_or_else(PoisonError::into_inner);
    let close = |m: &mut Mission, outcome: String| match m.close(outcome, archive.as_ref()) {
        Ok(()) if archive.is_none() => {}
        Ok(()) => eprintln!("archived as {0} · magi --missions {0}", m.label()),
        Err(e) => eprintln!("warning: the mission was not archived: {e}"),
    };
    let (report, worktree) = match result {
        Ok(done) => done,
        Err(e) => {
            let what = if e == magi_mission::CANCELLED { "cancelled".to_string() } else { format!("failed: {e}") };
            close(&mut m, what);
            bail!(e);
        }
    };
    let (stat, work, made) = (report.stat(), report.has_work(), report.course == Course::Create);
    m.finish(report);
    println!("{}\nresult: {stat}", m.results());
    // From here Ctrl+C leaves at once, touching nothing: the copy stays where it is.
    cancel.store(true, Ordering::Relaxed);
    let outcome = match m.report.as_mut().filter(|_| work) {
        Some(r) => decide(r, worktree),
        // Nothing to apply: the report is all there is.
        None => {
            let outcome = if made { "ended without changing a file" } else { "report" };
            worktree.remove().map(|()| outcome.to_string()).map_err(|e| anyhow!(e))
        }
    };
    close(&mut m, outcome.as_ref().map_or_else(|e| e.to_string(), String::clone));
    outcome.map(|_| ())
}

/// Asks what to do with the work; returns how it ended, for the archive.
fn decide(report: &mut Report, worktree: Worktree) -> Result<String> {
    let copy = worktree.path().display().to_string();
    let apply_key = match report.objection() {
        None => "a apply".to_string(),
        Some(why) => format!("! apply anyway ({why})"),
    };
    let answer = loop {
        let notes = if report.notes.is_empty() { "" } else { " · n leave the notes out" };
        eprint!("\n{apply_key}{notes} · x discard · Enter: keep the copy > ");
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer)?;
        if answer.trim() != "n" || report.notes.is_empty() {
            break answer;
        }
        memory::leave_out(report, &worktree).map_err(|e| anyhow!(e))?;
        println!("the notes are left out: {}", report.stat());
    };
    match answer.trim() {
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
    println!("applied{how}: {} · no commit: check with git diff, commit when you like", report.stat());
    worktree.remove().map_err(|e| anyhow!(e))?;
    Ok(format!("applied{how}"))
}
