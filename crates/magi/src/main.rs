//! MAGI — a shell with a council of three models under the hood.
//! Only the arguments and the assembly are here; the rest is in the workspace's crates.

mod cli;

use anyhow::Result;
use magi_angels::Choir;
use magi_app::App;
use magi_backends::Probe;
use magi_council::engine;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const HELP: &str = "magi — a shell with a council of models (through local CLIs)

  magi                 start the shell
  magi --nodes         show the CLIs found, the nodes and who supplies each archangel
  magi --ask \"...\"     ask the council and exit (no TUI)
  magi --vote \"cmd\"    have the council vote on a command and exit (it is never run)
  magi --mission \"…\"   explore, plan, write in a copy of the project, test, review; then it asks whether
                       to apply (a), keep the copy (k) or discard it (x)
  magi --missions      list the archived missions, the newest first
  magi --missions ID   print one mission's report (e.g. dev_261218)
  magi --guide         the project's guide (MAGI.md): its commands, whether it is approved
  magi --guide approve approve it as it is: every model of a mission follows it

configuration: $MAGI_CONFIG or ~/.config/magi/magi.toml (never the current folder)";

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
    if has("--version") || has("-V") {
        println!("magi {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    if has("--help") || has("-h") {
        println!("{HELP}");
        return Ok(());
    }

    let mut loaded = magi_config::load();
    if let Some(e) = &loaded.error {
        eprintln!("invalid magi.toml, using the defaults: {e}");
    }
    if has("--missions") {
        return cli::missions(&loaded.config, value("--missions").as_deref());
    }
    if has("--guide") {
        return cli::guide(value("--guide").as_deref() == Some("approve"));
    }
    let probe = Probe::detect(&loaded.config.commands);
    loaded.warnings.extend(probe.warnings());
    let (nodes, seele) = engine::assemble(&loaded.config, &probe);
    let choir = Choir::assemble(&loaded.config, &probe, &nodes);

    if has("--nodes") {
        loaded.warnings.iter().for_each(|w| eprintln!("warning: {w}"));
        cli::nodes(&nodes, &seele, &choir, &loaded.config, &probe);
        return Ok(());
    }
    if let Some(q) = value("--ask") {
        return cli::ask(&q, &nodes, &seele, &loaded.config);
    }
    if let Some(cmd) = value("--vote") {
        return cli::vote(&cmd, &nodes, &seele);
    }
    // From here on the CLIs may work for a long time: a closing signal stops them in
    // order (they are in their own process group, the signal does not reach them).
    // The first signal stops in order; if `stop` is already true (second signal, or the
    // final question of a mission) magi leaves at once.
    let stop = Arc::new(AtomicBool::new(false));
    let on = |signals: &[i32]| -> Result<()> {
        for &signal in signals {
            signal_hook::flag::register_conditional_shutdown(signal, 130, stop.clone())?;
            signal_hook::flag::register(signal, stop.clone())?;
        }
        Ok(())
    };
    if has("--mission") || has("--missione") {
        let brief = value("--mission").or_else(|| value("--missione")).unwrap_or_default();
        on(&[SIGINT, SIGTERM, SIGHUP])?;
        return cli::mission(&brief, loaded.config, nodes, seele, choir, &stop);
    }
    on(&[SIGTERM, SIGHUP])?;

    let mut app = App::new(loaded.config.clone(), nodes, seele, choir);
    magi_tui::banner(
        &mut app,
        &magi_tui::Startup {
            config_path: loaded.path.as_deref(),
            config_error: loaded.error.as_deref(),
            warnings: &loaded.warnings,
            probe: &probe,
        },
    );
    magi_tui::run(app, stop)
}
