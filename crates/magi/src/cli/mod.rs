//! The commands without a TUI. They use the same decisions as the TUI
//! ([`magi_council::engine`], [`magi_mission`]) and clean everything that comes from the
//! models before printing it: no escape sequences reach the terminal.
//!
//! - `doctor`: `--doctor`
//! - here: `--nodes`, `--ask`, `--vote`, `--missions`, `--guide`
//! - `mission`: `--mission`, `--test`, `--audit`, `--dispatch`

mod doctor;
mod mission;

pub use doctor::doctor;
pub use mission::{base, dispatch, mission};

use anyhow::{Result, anyhow, bail};
use magi_angels::Choir;
use magi_backends::Probe;
use magi_config::Config;
use magi_council::engine::{self, Question, Responder};
use magi_council::seele::{self, Review, Seele, Subject};
use magi_council::{self as council, Case, Node, NodeId, Vote};
use magi_mission::archive::Archive;
use magi_mission::guide::{self, Guide};
use magi_mission::memory;
use magi_router as router;
use magi_text as text;
use std::time::Instant;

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
    let (known, wishes) = memory::for_question(question, &cwd, &cfg.memory);
    let context = format!("directory: {}", cwd.display());
    let asked = Question { text: question, context: &context, facts: &known.facts, wishes: &wishes };
    let plan = engine::plan_question(&asked, nodes, seele, cfg.complexity_threshold);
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
            let git = magi_git::status(&cwd);
            let cwd_s = cwd.display().to_string();
            let r = Review {
                subject: Subject::Answer { by: id.name(), question, answer: &body, suggestion: suggestion.as_deref() },
                alarms: &alarms,
                cwd: &cwd_s,
                git_status: &git,
            };
            let ruling = seele::settle(seele, seele::review(seele, &r).map(|x| x.0).map_err(|e| format!("{e:#}")));
            // Silent, unless it objects.
            if ruling.is_veto() {
                let (kanji, label, why) = (ruling.kanji(), ruling.label(), seele::describe(&alarms));
                eprintln!("SEELE {kanji} {label} · {} · {why} ({})", ruling.reason(), seele.label());
            }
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
        None
    };
    let runs = engine::runs_automatically(c.outcome, ruling.as_ref());
    println!("final outcome: {}", if runs { "would run" } else { "asks you" });
    Ok(())
}

/// `magi --missions`: the archive, the newest first; `magi --missions <id>`: one mission's report.
pub fn missions(cfg: &Config, id: Option<&str>) -> Result<()> {
    let archive = cfg.mission.archive_dir().map(Archive::new).ok_or_else(|| anyhow!("no archive: HOME is not set"))?;
    if let Some(id) = id {
        let stored = archive.load(id).ok_or_else(|| anyhow!("no mission {id} in {}", archive.dir().display()))?;
        print!("{}", text::clean(&stored.report));
        if !stored.patch.is_empty() {
            println!("\ndiff: {}", archive.dir().join(id).join("diff.patch").display());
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

/// `magi --notes [words]`: what is remembered of this project, and the user's own notes.
pub fn notes(cfg: &Config, asked: &str) -> Result<()> {
    for line in memory::show(&memory::project(&std::env::current_dir()?), &cfg.memory, asked) {
        println!("{}", line.into_iter().map(|(_, text)| text).collect::<String>().trim_end());
    }
    Ok(())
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
