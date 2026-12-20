//! The commands without a TUI: `--nodes`, `--ask`, `--vote`, `--mission`, `--missions`. They use
//! the same decisions as the TUI ([`magi_council::engine`], [`magi_mission`]) and
//! clean everything that comes from the models before printing it: no escape
//! sequences reach the terminal.

use anyhow::{Result, anyhow, bail};
use magi_angels::{AgentEvent, Choir};
use magi_backends::Probe;
use magi_config::Config;
use magi_council::engine::{self, Responder};
use magi_council::seele::{self, Review, Seele, Subject};
use magi_council::{self as council, Case, Node, NodeId, Vote};
use magi_mission::archive::{Archive, Record};
use magi_mission::guide::{self, Brief, Guide};
use magi_mission::{Casting, Event, Finding, Kind, Phase, Plan, Report, Team, Trial, Worktree};
use magi_router as router;
use magi_text as text;
use std::io::BufRead;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Instant, SystemTime};

pub fn nodes(nodes: &[Node; 3], seele: &Seele, choir: &Choir, cfg: &Config, probe: &Probe) {
    let metatron = &choir.metatron;
    for n in nodes {
        println!("{:<12} {:<10} {:<24} {}", n.id.name(), n.id.role(), n.backend.label(), n.backend.place_label());
    }
    println!("{:<12} {:<10} {:<24} {}", "SEELE", "watcher", seele.label(), seele.place_label());
    println!("{:<12} {:<10} {:<24} {}", "METATRON", "casting", metatron.label(), metatron.backend.place_label());
    match choir.roster(nodes, cfg) {
        Ok(roster) => {
            for (a, fixed) in roster {
                let how = if fixed { "fixed in [angels]" } else { "by skill" };
                let (name, trade) = (a.angel.name(), a.angel.trade());
                println!("{name:<12} {trade:<10} {:<24} {} · {how}", a.node.backend.label(), a.id().name());
            }
        }
        Err(e) => println!("no mission is possible: {e}"),
    }
    let found = if probe.programs.is_empty() { "none".to_string() } else { probe.programs.join(", ") };
    println!("CLIs found: {found}");
    if let Some(models) = &probe.ollama_models {
        println!("ollama models: {}", models.join(", "));
    }
}

pub fn ask(question: &str, nodes: &[Node; 3], seele: &Seele, cfg: &Config) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let context = format!("directory: {}", cwd.display());
    let plan = engine::plan_question(question, &context, nodes, seele, cfg.complexity_threshold);
    match plan.responder {
        Responder::Node(id) => {
            let n = &nodes[id.index()];
            eprintln!("◆ complexity {:.2} → {} ({})", plan.complexity, id.name(), n.backend.label());
        }
        Responder::Seele => {
            eprintln!("◆ {} → SEELE ({}, local)", plan.local_reason.as_deref().unwrap_or(""), seele.label());
        }
    }
    if plan.redacted > 0 {
        eprintln!("◆ {} secrets redacted before the cloud", plan.redacted);
    }
    let reply = engine::answer(&plan, nodes, seele, &cwd)?;
    let body = text::clean(&reply.text);
    println!("{body}");

    if let Responder::Node(id) = plan.responder {
        let suggestion = engine::suggestion(&body);
        let alarms = seele::answer_alarms(seele, &plan.context, &body, suggestion.as_deref());
        if !alarms.is_empty() {
            eprintln!("SEELE wakes: {}", seele::describe(&alarms));
            let git = magi_git::status(&cwd);
            let cwd_s = cwd.display().to_string();
            let r = Review {
                subject: Subject::Answer { by: id.name(), question, answer: &body, suggestion: suggestion.as_deref() },
                alarms: &alarms,
                cwd: &cwd_s,
                git_status: &git,
            };
            let ruling = seele::settle(seele, seele::review(seele, &r).map(|x| x.0).map_err(|e| format!("{e:#}")));
            eprintln!("SEELE {} {} · {} ({})", ruling.kanji(), ruling.label(), ruling.reason(), seele.label());
        }
    }
    Ok(())
}

/// Has the council (and SEELE, if needed) vote on a command. It never runs it.
pub fn vote(cmd: &str, nodes: &[Node; 3], seele: &Seele) -> Result<()> {
    let Some(risk) = router::assess(cmd) else {
        println!("no risk detected: the command would run directly");
        return Ok(());
    };
    println!("{} · quorum {} · {}", risk.class.label(), risk.class.quorum(), risk.reasons.join("; "));
    let cwd = std::env::current_dir()?;
    let cwd_s = cwd.display().to_string();
    let git = magi_git::status(&cwd);
    let handles: Vec<_> = nodes
        .iter()
        .cloned()
        .map(|node| {
            let (cmd, risk, cwd_s, git) = (cmd.to_string(), risk.clone(), cwd_s.clone(), git.clone());
            std::thread::spawn(move || {
                let case = Case { cmd: &cmd, risk: &risk, cwd: &cwd_s, git_status: &git };
                (node.id, node.backend.label(), council::deliberate(&node, &case))
            })
        })
        .collect();
    let mut named: Vec<(NodeId, Vote)> = Vec::new();
    for h in handles {
        let (id, label, result) = h.join().expect("voting thread");
        let vote = match result {
            Ok((v, _)) => {
                println!("{:<12} {} {:<13} {} ({label})", id.name(), v.verdict.kanji(), v.verdict.label(), v.reason);
                if let Some(s) = &v.safer {
                    println!("{:<12} proposes: {s}", "");
                }
                v
            }
            Err(e) => {
                let v = Vote::unreachable(&format!("{e:#}"));
                println!("{:<12} {} {:<13} {} ({label})", id.name(), v.verdict.kanji(), v.verdict.label(), v.reason);
                v
            }
        };
        named.push((id, vote));
    }
    let votes: Vec<Vote> = named.iter().map(|(_, v)| v.clone()).collect();
    let c = engine::conclude(&votes, &risk, seele);
    println!("council outcome: {:?}", c.outcome);
    if let Some(s) = &c.safer {
        println!("safer version: {s}");
    }
    let ruling = if c.needs_review() {
        println!("SEELE        wakes: {}", seele::describe(&c.alarms));
        let r = Review {
            subject: Subject::Council { cmd, risk: &risk, votes: &named, outcome: c.outcome },
            alarms: &c.alarms,
            cwd: &cwd_s,
            git_status: &git,
        };
        let started = Instant::now();
        let ruling = seele::settle(seele, seele::review(seele, &r).map(|x| x.0).map_err(|e| format!("{e:#}")));
        println!(
            "SEELE        {} {} · {} ({}, {:.1}s)",
            ruling.kanji(),
            ruling.label(),
            ruling.reason(),
            seele.label(),
            started.elapsed().as_secs_f32()
        );
        Some(ruling)
    } else {
        println!("SEELE        asleep (no alarm to review)");
        None
    };
    let runs = engine::runs_automatically(c.outcome, ruling.as_ref());
    println!("final outcome: {}", if runs { "would run" } else { "asks you" });
    Ok(())
}

/// A mission without the TUI. Progress goes to stderr, the result to stdout; at
/// the end a line from stdin decides: `a` applies (if nothing stands in the
/// way: see [`Report::objection`]), `!` applies anyway, `x` discards, otherwise the copy stays.
pub fn mission(
    brief: &str,
    cfg: Config,
    nodes: [Node; 3],
    seele: Seele,
    choir: Choir,
    cancel: &AtomicBool,
) -> Result<()> {
    if brief.trim().is_empty() {
        bail!("usage: magi --mission \"request\"");
    }
    let parent = cfg.mission.dir().ok_or_else(|| anyhow!("nowhere to create the copy: HOME is not set"))?;
    let task = match Guide::find(&std::env::current_dir()?) {
        None => Brief::plain(brief),
        Some(Err(e)) => {
            eprintln!("warning: {}: {e}; the mission runs without it", guide::FILE);
            Brief::plain(brief)
        }
        Some(Ok(g)) if g.approved() => {
            let what = brief.split_whitespace().next().and_then(|w| g.command(w)).map(|c| c.title.clone());
            match what {
                Some(t) => eprintln!("{}: the guide's command \"{}\"", guide::FILE, text::one_line(&t, 60)),
                None => eprintln!("{}: the mission follows the project's guide", guide::FILE),
            }
            g.brief(brief)
        }
        Some(Ok(g)) => {
            if brief.split_whitespace().next().and_then(|w| g.command(w)).is_some() {
                bail!("that is a command of {}, which you have not approved: magi --guide to read it", guide::FILE);
            }
            eprintln!("warning: {} is not approved: the mission runs without it (magi --guide)", guide::FILE);
            Brief::plain(brief)
        }
    };
    let prepared = magi_mission::prepare(&std::env::current_dir()?, &parent).map_err(|e| anyhow!(e))?;
    if prepared.created {
        eprintln!("no git here: magi made a local repository with a first commit (credential files left out)");
    }
    if !prepared.carried.paths.is_empty() {
        eprintln!("the copy has the project as it is: {} uncommitted changes came along", prepared.carried.paths.len());
    }
    if !prepared.carried.left.is_empty() {
        eprintln!("kept out of the copy (credentials or not a file): {}", prepared.carried.left.join(", "));
    }
    eprintln!("working copy: {}", prepared.worktree.path().display());
    let archive = cfg.mission.archive_dir().map(Archive::new);
    let project = magi_git::toplevel(&std::env::current_dir()?).unwrap_or_default();
    let team = Team { nodes, choir, seele, cfg };
    let (started, started_at) = (Instant::now(), SystemTime::now());
    let files_seen = AtomicUsize::new(0);
    let log = Mutex::new(Story::default());
    let emit = |e: Event| {
        let mut lines = Vec::new();
        progress(&e, started, &files_seen, &mut lines);
        lines.iter().for_each(|l| eprintln!("{l}"));
        if let Ok(mut story) = log.lock() {
            story.take(e, lines);
        }
    };
    let result = magi_mission::run(&task, prepared.worktree, &team, cancel, &emit);
    let story = log.into_inner().unwrap_or_default();
    let keep = |report: Option<&Report>, outcome: &str| {
        if let Some(a) = &archive {
            let kind = story.casting.as_ref().map_or_else(|| Kind::guess(brief), |c| c.kind);
            let r = Record {
                id: "",
                kind,
                brief,
                project: &project,
                started: started_at,
                took: started.elapsed(),
                outcome,
                casting: story.casting.as_ref(),
                agents: &story.agents,
                findings: &story.findings,
                plan: story.plan.as_ref(),
                report,
                reviews: &story.reviews,
                trial: story.trial.as_ref(),
                alarms: &story.alarms,
                ruling: story.ruling.as_ref(),
                timeline: &story.timeline,
            };
            match a.reserve(kind, started_at).and_then(|id| a.write(&Record { id: &id, ..r }).map(|_| id)) {
                Ok(id) => eprintln!("archived as {id} · magi --missions {id}"),
                Err(e) => eprintln!("warning: the mission was not archived: {e}"),
            }
        }
    };
    let (report, worktree) = match result {
        Ok(done) => done,
        Err(e) => {
            let what = if e == magi_mission::CANCELLED { "cancelled".to_string() } else { format!("failed: {e}") };
            keep(None, &what);
            bail!(e);
        }
    };
    print_report(&report);
    // From here Ctrl+C leaves at once, touching nothing: the copy stays where it is.
    cancel.store(true, Ordering::Relaxed);
    let outcome = decide(&report, worktree);
    keep(Some(&report), outcome.as_ref().map_or_else(|e| e.to_string(), String::clone).as_str());
    outcome.map(|_| ())
}

/// What a mission without the TUI went through, for the archive.
#[derive(Default)]
struct Story {
    casting: Option<Casting>,
    agents: Vec<String>,
    findings: Vec<Finding>,
    plan: Option<Plan>,
    reviews: Vec<(u8, NodeId, magi_mission::Review)>,
    trial: Option<Trial>,
    alarms: Vec<seele::Alarm>,
    ruling: Option<seele::Ruling>,
    timeline: Vec<(SystemTime, String)>,
}

impl Story {
    fn take(&mut self, e: Event, lines: Vec<String>) {
        let now = SystemTime::now();
        // Without the "[mm:ss]" of the terminal: the archive has its own times.
        self.timeline.extend(lines.into_iter().map(|l| (now, l.split_once("] ").map_or(l.clone(), |(_, t)| t.into()))));
        match e {
            Event::Cast(c) => self.casting = Some(*c),
            Event::Agent(AgentEvent::Started { angel, node, model, task, .. }) => {
                self.agents.push(format!("{} of {} ({model}) · {task}", angel.name(), node.name()));
            }
            Event::Explored(f) => self.findings.push(f),
            Event::Planned { plan, .. } => self.plan = Some(plan),
            Event::Reviewed { by, round, review } => self.reviews.push((round, by, review)),
            Event::Tested { trial, .. } => self.trial = Some(trial),
            Event::Alarms(a) => self.alarms = a,
            Event::Ruled { ruling, .. } => self.ruling = Some(ruling),
            _ => {}
        }
    }
}

/// `magi --missions`: the archive, the newest first; `magi --missions <id>`: one mission's report.
pub fn missions(cfg: &Config, id: Option<&str>) -> Result<()> {
    let archive = cfg.mission.archive_dir().map(Archive::new).ok_or_else(|| anyhow!("no archive: HOME is not set"))?;
    if let Some(id) = id {
        let stored = archive.load(id).ok_or_else(|| anyhow!("no mission {id} in {}", archive.dir().display()))?;
        print!("{}", text::clean(&stored.report));
        if !stored.patch.is_empty() {
            println!(
                "
diff: {}",
                archive.dir().join(id).join("diff.patch").display()
            );
        }
        return Ok(());
    }
    let all = archive.list();
    if all.is_empty() {
        println!("no mission yet");
    }
    for e in &all {
        let stat = if e.stat.is_empty() { String::new() } else { format!(" · {}", e.stat) };
        println!("{:<14} {}{stat}", e.id, text::one_line(&e.outcome, 80));
        println!("{:<14} {}", "", text::one_line(&e.brief, 100));
    }
    eprintln!("archive: {}", archive.dir().display());
    Ok(())
}

fn issues(n: usize) -> String {
    match n {
        0 => "no issues".to_string(),
        1 => "1 issue".to_string(),
        n => format!("{n} issues"),
    }
}

fn who(id: NodeId, model: &str) -> String {
    format!("{} · {model}", id.name())
}

/// The lines that tell an event, for the terminal and the archive.
fn progress(e: &Event, started: Instant, files_seen: &AtomicUsize, lines: &mut Vec<String>) {
    macro_rules! eprintln {
        ($($t:tt)*) => { lines.push(format!($($t)*)) };
    }
    let t = started.elapsed().as_secs();
    let at = format!("[{:02}:{:02}]", t / 60, t % 60);
    match e {
        // Planning, writing and the rest are told by the agents themselves.
        Event::Phase(Phase::Casting, _) => eprintln!("{at} sizing the request and giving out the archangels…"),
        Event::Phase(Phase::Supervising, _) => eprintln!("{at} SEELE is looking at the diff…"),
        Event::Phase(Phase::Fixing, r) => eprintln!("{at} round {r}"),
        Event::Phase(..) => {}
        Event::Cast(c) => {
            eprintln!("{at} a {} request, archangels by {}: {}", c.size.label(), c.by, c.reason);
            for a in c.crew.all() {
                eprintln!(
                    "{at}   {:<8} {:<9} {}",
                    a.angel.name(),
                    a.angel.trade(),
                    who(a.id(), &a.node.backend.label())
                );
            }
            if c.crew.same_family() {
                eprintln!("warning: writer and reviewer are of the same family, the cross-check is worth less");
            }
        }
        Event::Agent(AgentEvent::Started { angel, node, model, task, .. }) => {
            eprintln!("{at} {} ({}) {}: {task}…", angel.name(), who(*node, model), angel.doing());
        }
        // Success is told by what the agent brings back.
        Event::Agent(AgentEvent::Ended { .. }) => {}
        Event::Agent(AgentEvent::StoodIn { angel, node, model, why }) => {
            eprintln!(
                "{at} SEELE ({model}) stands in for {} of {}: {}",
                angel.name(),
                node.name(),
                text::one_line(why, 200)
            );
        }
        Event::Explored(f) => eprintln!("{at} URIEL of {}: {}", f.by.name(), f.summary),
        Event::Planned { plan, .. } => {
            for l in plan.as_text().lines() {
                eprintln!("{at}   {l}");
            }
        }
        Event::PlanFailed { error } => eprintln!("{at} no plan: {}", text::one_line(error, 300)),
        Event::Files(files) => {
            if files.len() != files_seen.swap(files.len(), Ordering::Relaxed)
                && let Some(last) = files.last()
            {
                eprintln!("{at}   files changed: {} (… {})", files.len(), text::one_line(last, 120));
            }
        }
        Event::Wrote { angel, summary, denied, .. } => {
            let denied =
                if *denied > 0 { format!(" · {denied} actions denied by the sandbox") } else { String::new() };
            eprintln!("{at} {}: {}{denied}", angel.name(), magi_mission::headline(summary));
        }
        Event::Tested { trial, .. } => eprintln!("{at} REMIEL: {} · {}", trial.label(), trial.summary),
        Event::TestFailed { error, .. } => eprintln!("{at} no report on the tests: {}", text::one_line(error, 300)),
        Event::Reviewed { by, review, .. } => {
            let (kanji, label) = (review.verdict.kanji(), review.verdict.label());
            eprintln!("{at} RAGUEL of {} {kanji} {label} · {}", by.name(), issues(review.issues.len()));
        }
        Event::ReviewFailed { by, error, .. } => {
            eprintln!("{at} RAGUEL of {} gave no ruling: {}", by.name(), text::one_line(error, 300));
        }
        Event::Alarms(alarms) => eprintln!("{at} SEELE wakes: {}", seele::describe(alarms)),
        Event::Ruled { ruling, .. } => {
            eprintln!("{at} SEELE {} {}: {}", ruling.kanji(), ruling.label(), ruling.reason());
        }
    }
}

fn print_report(r: &Report) {
    let verdict = match r.verdict() {
        Some(v) => format!("{} {}", v.kanji(), v.label()),
        None => "nobody reviewed it".to_string(),
    };
    let tests = r.trial.as_ref().map(|t| format!(" · {}", t.label())).unwrap_or_default();
    println!("\nresult: {} · {verdict}{tests} · round {}", r.stat(), r.rounds);
    for s in &r.said {
        println!("\n{} says:", s.who());
        for l in text::clean(&s.text).lines() {
            println!("  {l}");
        }
    }
    if let Some(t) = &r.trial {
        println!("\nREMIEL says: {}", t.summary);
        for f in &t.failures {
            println!("  - {f}");
        }
    }
    for (by, review) in &r.reviews {
        println!("\nRAGUEL of {} {} {}: {}", by.name(), review.verdict.kanji(), review.verdict.label(), review.summary);
        for i in &review.issues {
            println!("  [{}] {} — {}", i.severity.label(), i.place(), i.problem);
        }
    }
    for p in &r.problems {
        println!("\nwarning: {p}");
    }
    println!("\nfiles:");
    for f in &r.snapshot.files {
        println!("  {}", magi_mission::diff::stat_line(f));
    }
    match &r.ruling {
        Some(ruling) => println!("\nSEELE {} {}: {}", ruling.kanji(), ruling.label(), ruling.reason()),
        None => println!("\nSEELE asleep: no alarm on the diff"),
    }
}

/// Asks what to do with the work; returns how it ended, for the archive.
fn decide(report: &Report, worktree: Worktree) -> Result<String> {
    let copy = worktree.path().display().to_string();
    let apply_key = match report.objection() {
        None => "a apply".to_string(),
        Some(why) => format!("! apply anyway ({why})"),
    };
    eprint!("\n{apply_key} · x discard · Enter: keep the copy > ");
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    match answer.trim() {
        "a" if report.clean_approval() => apply(report, worktree, false),
        "!" => apply(report, worktree, true),
        "a" => {
            let why = report.objection().unwrap_or("not approved");
            println!("not applied: {why}, so it takes !. The copy stays in {copy}");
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

/// `magi --guide`: the project's guide and its commands; `magi --guide approve`
/// approves it as it is now.
pub fn guide(approve: bool) -> Result<()> {
    let g = match Guide::find(&std::env::current_dir()?) {
        None => bail!("no {} in this project", guide::FILE),
        Some(Err(e)) => bail!("{}: {e}", guide::FILE),
        Some(Ok(g)) => g,
    };
    if approve {
        g.approve().map_err(|e| anyhow!(e))?;
        println!("{} approved; if it changes, magi asks again", guide::FILE);
        return Ok(());
    }
    let state = if g.approved() { "approved" } else { "not approved" };
    println!("{} · {state} · {}", g.path.display(), g.digest.get(..12).unwrap_or(""));
    for c in &g.commands {
        println!("  {:<14} {}", c.names.join(", "), text::one_line(&c.title, 80));
    }
    if !g.imports.is_empty() {
        println!("imports: {}", g.imports.join(", "));
    }
    for m in &g.missing {
        println!("not imported: {}", text::one_line(m, 120));
    }
    if !g.approved() {
        println!("read it, then: magi --guide approve");
    }
    Ok(())
}
