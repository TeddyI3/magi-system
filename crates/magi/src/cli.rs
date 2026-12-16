//! I comandi senza TUI: `--nodes`, `--ask`, `--vote`. Usano le stesse decisioni
//! della TUI ([`magi_council::engine`]) e ripuliscono tutto ciò che arriva dai modelli
//! prima di stamparlo: niente sequenze di escape verso il terminale.

use anyhow::Result;
use magi_backends::Probe;
use magi_config::Config;
use magi_council::engine::{self, Budget, Responder};
use magi_council::seele::{self, Review, Seele, Subject};
use magi_council::{self as council, Case, Node, NodeId, Vote};
use magi_router as router;
use magi_shell as shell;
use magi_text as text;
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
            let git = shell::git_status(&cwd);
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
    let git = shell::git_status(&cwd);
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
