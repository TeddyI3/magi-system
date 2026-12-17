//! MAGI — una shell con un consiglio di tre modelli sotto la scocca.
//! Qui solo gli argomenti e l'assemblaggio; il resto è nei crate del workspace.

mod cli;

use anyhow::Result;
use magi_app::App;
use magi_backends::Probe;
use magi_council::engine;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const HELP: &str = "magi — shell con un consiglio di modelli (via CLI locali)

  magi                 avvia la shell
  magi --nodes         mostra le CLI trovate e il backend di ogni nodo
  magi --ask \"...\"     chiede al consiglio ed esce (senza TUI)
  magi --vote \"cmd\"    fa votare il consiglio su un comando ed esce (non lo esegue)
  magi --missione \"…\"  un nodo scrive in una copia del progetto, un altro rivede;
                       alla fine chiede se applicare (a), tenere la copia (t) o scartarla (r)

configurazione: $MAGI_CONFIG oppure ~/.config/magi/magi.toml (mai la cartella corrente)";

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

    let loaded = magi_config::load();
    if let Some(e) = &loaded.error {
        eprintln!("magi.toml non valido, uso i valori predefiniti: {e}");
    }
    let probe = Probe::detect(&loaded.config.commands);
    let (nodes, seele) = engine::assemble(&loaded.config, &probe);

    if has("--nodes") {
        loaded.warnings.iter().for_each(|w| eprintln!("attenzione: {w}"));
        cli::nodes(&nodes, &seele, &probe);
        return Ok(());
    }
    if let Some(q) = value("--ask") {
        return cli::ask(&q, &nodes, &seele, &loaded.config);
    }
    if let Some(cmd) = value("--vote") {
        return cli::vote(&cmd, &nodes, &seele);
    }
    // Da qui le CLI possono lavorare a lungo: un segnale di chiusura le ferma in
    // ordine (sono in un loro gruppo di processi, il segnale non le raggiunge).
    // Il primo segnale ferma in ordine; se `stop` è già vero (secondo segnale, o la domanda
    // finale di una missione) si esce subito.
    let stop = Arc::new(AtomicBool::new(false));
    let on = |signals: &[i32]| -> Result<()> {
        for &signal in signals {
            signal_hook::flag::register_conditional_shutdown(signal, 130, stop.clone())?;
            signal_hook::flag::register(signal, stop.clone())?;
        }
        Ok(())
    };
    if has("--missione") || has("--mission") {
        let brief = value("--missione").or_else(|| value("--mission")).unwrap_or_default();
        on(&[SIGINT, SIGTERM, SIGHUP])?;
        return cli::mission(&brief, &loaded.config, &nodes, &seele, &stop);
    }
    on(&[SIGTERM, SIGHUP])?;

    let mut app = App::new(loaded.config.clone(), nodes, seele);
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
