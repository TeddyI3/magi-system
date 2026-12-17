//! I comandi senza TUI: `--nodes`, `--ask`, `--vote`, `--missione`. Usano le
//! stesse decisioni della TUI ([`magi_council::engine`], [`magi_mission`]) e
//! ripuliscono tutto ciò che arriva dai modelli prima di stamparlo: niente
//! sequenze di escape verso il terminale.

use anyhow::{Result, anyhow, bail};
use magi_backends::Probe;
use magi_config::Config;
use magi_council::engine::{self, Budget, Responder};
use magi_council::seele::{self, Review, Seele, Subject};
use magi_council::{self as council, Case, Node, NodeId, Vote};
use magi_mission::{Crew, Event, Phase, Report};
use magi_router as router;
use magi_text as text;
use std::io::BufRead;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Instant;

pub fn nodes(nodes: &[Node; 3], seele: &Seele, probe: &Probe) {
    for n in nodes {
        println!("{:<12} {:<10} {:<24} {}", n.id.name(), n.id.role(), n.backend.label(), n.backend.place_label());
    }
    println!("{:<12} {:<10} {:<24} {}", "SEELE", "vigila", seele.label(), seele.place_label());
    let found = if probe.programs.is_empty() { "nessuna".to_string() } else { probe.programs.join(", ") };
    println!("CLI trovate: {found}");
    if let Some(models) = &probe.ollama_models {
        println!("modelli ollama: {}", models.join(", "));
    }
}

pub fn ask(question: &str, nodes: &[Node; 3], seele: &Seele, cfg: &Config) -> Result<()> {
    let cwd = std::env::current_dir()?;
    let context = format!("directory: {}", cwd.display());
    let budget = Budget { spent_usd: 0.0, limit_usd: cfg.budget_usd };
    let plan = engine::plan_question(question, &context, nodes, seele, cfg.complexity_threshold, budget);
    match plan.responder {
        Responder::Node(id) => {
            let n = &nodes[id.index()];
            eprintln!("⟐ complessità {:.2} → {} ({})", plan.complexity, id.name(), n.backend.label());
        }
        Responder::Seele => {
            eprintln!("⟐ {} → SEELE ({}, locale)", plan.local_reason.as_deref().unwrap_or(""), seele.label());
        }
    }
    if plan.redacted > 0 {
        eprintln!("⟐ oscurati {} segreti prima del cloud", plan.redacted);
    }
    let reply = engine::answer(&plan, nodes, seele, &cwd)?;
    let body = text::clean(&reply.text);
    println!("{body}");

    if let Responder::Node(id) = plan.responder {
        let suggestion = engine::suggestion(&body);
        let alarms = seele::answer_alarms(seele, &plan.context, &body, suggestion.as_deref());
        if !alarms.is_empty() {
            eprintln!("SEELE si sveglia: {}", seele::describe(&alarms));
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

/// Fa votare il consiglio (e, se serve, SEELE) su un comando. Non lo esegue mai.
pub fn vote(cmd: &str, nodes: &[Node; 3], seele: &Seele) -> Result<()> {
    let Some(risk) = router::assess(cmd) else {
        println!("nessun rischio rilevato: il comando verrebbe eseguito direttamente");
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
        let (id, label, result) = h.join().expect("thread di voto");
        let vote = match result {
            Ok((v, _)) => {
                println!("{:<12} {} {:<13} {} ({label})", id.name(), v.verdict.kanji(), v.verdict.label(), v.reason);
                if let Some(s) = &v.safer {
                    println!("{:<12} propone: {s}", "");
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
    println!("esito del consiglio: {:?}", c.outcome);
    if let Some(s) = &c.safer {
        println!("versione più sicura: {s}");
    }
    let ruling = if c.needs_review() {
        println!("SEELE        si sveglia: {}", seele::describe(&c.alarms));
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
        println!("SEELE        dorme (nessun allarme da esaminare)");
        None
    };
    let runs = engine::runs_automatically(c.outcome, ruling.as_ref());
    println!("esito finale: {}", if runs { "eseguirebbe" } else { "chiede a te" });
    Ok(())
}

/// Una missione senza TUI. L'avanzamento va su stderr, il risultato su stdout;
/// alla fine una riga da stdin decide: `a` applica (se il revisore approva e
/// SEELE non obietta), `!` applica comunque, `r` scarta, altrimenti la copia resta.
pub fn mission(brief: &str, cfg: &Config, nodes: &[Node; 3], seele: &Seele, cancel: &AtomicBool) -> Result<()> {
    if brief.trim().is_empty() {
        bail!("uso: magi --missione \"richiesta\"");
    }
    let crew = Crew::new(&cfg.mission, nodes).map_err(|e| anyhow!(e))?;
    let parent = cfg.mission.dir().ok_or_else(|| anyhow!("non so dove creare la copia: HOME non impostata"))?;
    let prepared = magi_mission::prepare(&std::env::current_dir()?, &parent).map_err(|e| anyhow!(e))?;
    let who = |n: &Node| format!("{} ({})", n.id.name(), n.backend.label());
    eprintln!(
        "⟐ missione · scrive {} · rivede {} · fino a {} giri",
        who(&crew.writer),
        who(&crew.reviewer),
        crew.rounds
    );
    if crew.same_family() {
        eprintln!("attenzione: stessa famiglia per scrittore e revisore, la revisione incrociata vale meno");
    }
    if prepared.dirty {
        eprintln!("attenzione: il progetto ha modifiche non registrate; la copia parte dall'ultimo commit");
    }
    eprintln!("copia di lavoro: {}", prepared.worktree.path().display());

    let started = Instant::now();
    let files_seen = AtomicUsize::new(0);
    let emit = |e: Event| progress(&crew, e, started, &files_seen);
    let report = magi_mission::run(brief, prepared.worktree, &crew, seele, cancel, &emit).map_err(|e| anyhow!(e))?;
    print_report(&crew, &report);
    // Da qui Ctrl+C esce subito, senza toccare niente: la copia resta dov'è.
    cancel.store(true, Ordering::Relaxed);
    decide(report)
}

fn progress(crew: &Crew, e: Event, started: Instant, files_seen: &AtomicUsize) {
    let t = started.elapsed().as_secs();
    let at = format!("[{:02}:{:02}]", t / 60, t % 60);
    match e {
        Event::Phase(Phase::Writing, 1) => eprintln!("{at} giro 1 · {} scrive…", crew.writer.id.name()),
        Event::Phase(Phase::Writing, r) => eprintln!("{at} giro {r} · {} corregge…", crew.writer.id.name()),
        Event::Phase(Phase::Reviewing, r) => eprintln!("{at} giro {r} · {} rivede…", crew.reviewer.id.name()),
        Event::Phase(Phase::Supervising, _) => eprintln!("{at} SEELE esamina il diff…"),
        Event::Files(files) => {
            if files.len() != files_seen.swap(files.len(), Ordering::Relaxed)
                && let Some(last) = files.last()
            {
                eprintln!("{at}   {} file cambiati (… {})", files.len(), text::one_line(last, 120));
            }
        }
        Event::Wrote { summary, reply, .. } => {
            let denied = if reply.denied > 0 {
                format!(" · {} azioni negate dalla sandbox", reply.denied)
            } else {
                String::new()
            };
            eprintln!("{at} {} ha finito: {}{denied}", crew.writer.id.name(), magi_mission::headline(&summary));
        }
        Event::Reviewed { review, .. } => {
            let issues = match review.issues.len() {
                0 => "nessun problema".to_string(),
                1 => "1 problema".to_string(),
                n => format!("{n} problemi"),
            };
            eprintln!(
                "{at} {} {} {} · {issues}",
                crew.reviewer.id.name(),
                review.verdict.kanji(),
                review.verdict.label()
            );
        }
        Event::ReviewFailed { error, .. } => eprintln!("{at} revisione non riuscita: {}", text::one_line(&error, 300)),
        Event::Alarms(alarms) => eprintln!("{at} SEELE si sveglia: {}", seele::describe(&alarms)),
        Event::Ruled { ruling, .. } => {
            eprintln!("{at} SEELE {} {}: {}", ruling.kanji(), ruling.label(), ruling.reason());
        }
    }
}

fn print_report(crew: &Crew, r: &Report) {
    let verdict = match &r.review {
        Some(review) => format!("{} {} {}", crew.reviewer.id.name(), review.verdict.kanji(), review.verdict.label()),
        None => "nessun giudizio del revisore".to_string(),
    };
    println!("\nesito: {} · {verdict} · {} giri", r.stat(), r.rounds);
    println!("\nriepilogo di {}:", crew.writer.id.name());
    for l in text::clean(&r.summary).lines() {
        println!("  {l}");
    }
    if let Some(review) = &r.review {
        println!("\ngiudizio di {}: {}", crew.reviewer.id.name(), review.summary);
        for i in &review.issues {
            println!("  [{}] {} — {}", i.severity.label(), i.place(), i.problem);
        }
    }
    if let Some(note) = &r.note {
        println!("\nattenzione: {note}");
    }
    println!("\nfile:");
    for f in &r.snapshot.files {
        println!("  {}", magi_mission::diff::stat_line(f));
    }
    match &r.ruling {
        Some(ruling) => println!("\nSEELE {} {}: {}", ruling.kanji(), ruling.label(), ruling.reason()),
        None => println!("\nSEELE dorme: nessun allarme sul diff"),
    }
}

fn decide(report: Report) -> Result<()> {
    let copy = report.worktree.path().display().to_string();
    let a = if report.clean_approval() {
        "a applica"
    } else {
        "! applica comunque (il revisore o SEELE non sono convinti)"
    };
    eprint!("\n{a} · r scarta · invio: tieni la copia > ");
    let mut answer = String::new();
    std::io::stdin().lock().read_line(&mut answer)?;
    match answer.trim() {
        "a" if report.clean_approval() => apply(report, false),
        "!" => apply(report, true),
        "a" => {
            println!(
                "non applico: serve ! (il revisore non ha approvato o SEELE ha posto il veto). La copia resta in {copy}"
            );
            Ok(())
        }
        "r" => {
            report.worktree.remove().map_err(|e| anyhow!(e))?;
            println!("scartata: copia tolta, progetto intatto");
            Ok(())
        }
        _ => {
            let path = report.worktree.keep();
            println!("la copia resta in {}", path.display());
            println!("  per applicarla: git -C {} diff HEAD | git apply", path.display());
            println!("  per toglierla:  git worktree remove --force {}", path.display());
            Ok(())
        }
    }
}

fn apply(report: Report, forced: bool) -> Result<()> {
    if let Err(e) = report.worktree.apply(&report.snapshot) {
        let path = report.worktree.keep();
        bail!("il diff non si applica al progetto così com'è ora: {e}. La copia resta in {}", path.display());
    }
    let how = if forced { " (contro il parere del revisore o di SEELE)" } else { "" };
    println!("applicata{how}: {} · nessun commit: rivedi con git diff e registra quando vuoi", report.stat());
    report.worktree.remove().map_err(|e| anyhow!(e))
}
