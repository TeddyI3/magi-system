//! `--doctor`: what magi needs on this machine, what is missing and how to get it.

use anyhow::{Result, bail};
use magi_backends::probe::{ACCOUNTS, on_path};
use magi_backends::{Backend, Probe, browser};
use magi_config::{Config, Mode};
use magi_council::Node;

/// How each requirement is installed. The browser is young: its version is fixed, and
/// changes here after it has been tried.
const INSTALL: [(&str, &str); 4] = [
    ("claude", "curl -fsSL https://claude.ai/install.sh | bash"),
    ("codex", "npm install -g @openai/codex"),
    ("agy", "see https://antigravity.google"),
    (browser::PROGRAM, "npm install -g @context-dot-dev/blood-browser@0.1.8"),
];

fn install(program: &str) -> &'static str {
    INSTALL.iter().find(|(name, _)| *name == program).map_or("", |(_, how)| how)
}

pub fn doctor(nodes: &[Node; 3], cfg: &Config, probe: &Probe) -> Result<()> {
    let line = |name: &str, state: &str, fix: &str| {
        let fix = if fix.is_empty() { String::new() } else { format!("→ {fix}") };
        println!("{name:<14} {state:<16} {fix}");
    };
    let git = on_path("git");
    line("git", if git { "ok" } else { "missing" }, "");
    for (name, login) in ACCOUNTS {
        if cfg.mode == Mode::Local || (cfg.mode == Mode::Claude && name != "claude") {
            line(name, "not needed", "");
        } else if probe.signed_out.iter().any(|p| p == name) {
            line(name, "not signed in", login);
        } else if !probe.has(name) {
            line(name, "missing", &format!("{}, then {login}", install(name)));
        } else if name == "agy" && !probe.cage && !probe.agy_without_cage {
            line(name, "not used", "needs bubblewrap, or agy_without_cage = true in [security]");
        } else {
            line(name, "ok", "");
        }
    }
    match &probe.browser {
        Some(_) => line(browser::PROGRAM, "ok", ""),
        None => line(browser::PROGRAM, "missing", install(browser::PROGRAM)),
    }
    println!();
    let claude = |n: &Node| matches!(n.backend, Backend::Claude { .. });
    let seats = nodes.each_ref().map(|n| n.backend.label()).join(", ");
    if nodes.iter().all(|n| n.backend.is_mock()) {
        println!("council: demo, no model can be used");
    } else if nodes.iter().all(claude) {
        println!("council: Claude alone ({seats}). Three models of one family: their votes are less independent");
    } else {
        println!("council: {seats}");
    }
    if !git || !nodes.iter().any(|n| n.backend.can_edit() || n.backend.writes_through_magi()) {
        bail!("magi cannot carry out missions: it needs git and claude or codex signed in, or a local model");
    }
    Ok(())
}
