//! MAGI — a shell with a council of three models under the hood.
//! Only the arguments and the assembly are here; the rest is in the workspace's crates.

mod cli;

use anyhow::{Result, bail};
use magi_angels::{Choir, Course};
use magi_app::App;
use magi_backends::Probe;
use magi_council::engine;
use magi_mission::Team;
use signal_hook::consts::{SIGHUP, SIGINT, SIGTERM};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

const HELP: &str = "magi — a shell with a council of models (through local CLIs)

  magi                  start the shell

  magi --mission WORK   something to make: the archangels explore, plan, write, test and review it in a
                        copy of the project; then a line decides: a applies, x discards, Enter keeps the copy
                        (a question is answered instead; for a program that is there, the command is told)
  magi --test [WHAT]    something to try: a report, in Markdown (without words, the whole project)
  magi --audit [WHAT]   something to examine for vulnerabilities: a report, each finding checked by another model
  magi --base [WORK]    magi works on its own source, from any folder; without words, on what went wrong so far
  magi --dispatch WORK  who would do it best, and why; nothing starts
  magi --missions [ID]  the archived missions, the newest first; with an id (dev_261218) its report
  magi --project        what magi knows of this one: its missions, what you decided, the problems still open

  magi --ask QUESTION   an answer, from somebody who can read the project, or the web, and change nothing
  magi --vote COMMAND   have the council vote on a command and exit (it is never run)
  magi --nodes          the CLIs found, the nodes and who supplies each archangel
  magi --guide          the project's guide (MAGI.md): its commands, whether it is approved
  magi --guide approve  approve it as it is: every model of a mission follows it

configuration: $MAGI_CONFIG or ~/.config/magi/magi.toml (never the current folder)";

fn main() -> Result<()> {
    let mut args = std::env::args().skip(1);
    // The first argument says what to do, the rest is its text, quoted or not.
    let flag = args.next().unwrap_or_default();
    let words = args.collect::<Vec<_>>().join(" ").trim().to_string();
    match flag.as_str() {
        "--version" | "-V" => {
            println!("magi {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        "--help" | "-h" => {
            println!("{HELP}");
            return Ok(());
        }
        "" | "--mission" | "--missione" | "--test" | "--audit" | "--base" | "--dispatch" | "--missions" | "--ask"
        | "--project" | "--vote" | "--nodes" | "--guide" => {}
        other => bail!("unknown option {other}: magi --help lists them"),
    }

    let mut loaded = magi_config::load();
    if let Some(e) = &loaded.error {
        eprintln!("invalid magi.toml, using the defaults: {e}");
    }
    match flag.as_str() {
        "--missions" => return cli::missions(&loaded.config, Some(words.as_str()).filter(|w| !w.is_empty())),
        "--project" => return cli::project(&loaded.config),
        "--guide" => return cli::guide(words == "approve"),
        "--ask" if words.is_empty() => bail!("usage: magi --ask \"question\""),
        "--vote" if words.is_empty() => bail!("usage: magi --vote \"command\""),
        _ => {}
    }
    let probe = Probe::detect(&loaded.config.commands);
    loaded.warnings.extend(probe.warnings());
    loaded.warnings.extend(magi_angels::kind::warnings(&loaded.config));
    let (nodes, seele) = engine::assemble(&loaded.config, &probe);
    let choir = Choir::assemble(&loaded.config, &probe, &nodes);

    match flag.as_str() {
        "--nodes" => {
            loaded.warnings.iter().for_each(|w| eprintln!("warning: {w}"));
            cli::nodes(&nodes, &seele, &choir, &loaded.config, &probe);
            return Ok(());
        }
        "--vote" => return cli::vote(&words, &nodes, &seele),
        _ => {}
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
    if !flag.is_empty() {
        on(&[SIGINT, SIGTERM, SIGHUP])?;
        let team = Team { nodes, choir, seele, cfg: loaded.config };
        let course = match flag.as_str() {
            "--ask" => return cli::ask(&words, &team, &stop),
            "--dispatch" => return cli::dispatch(&words, &team, &stop),
            "--base" => return cli::base(&words, &team, &stop),
            "--test" => Some(Course::Test),
            "--audit" => Some(Course::Audit),
            _ => None,
        };
        return cli::mission(&words, course, &team, &stop);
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
