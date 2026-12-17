//! I comandi interni: valgono solo come comando singolo. In una riga composta
//! (`cd x && make`) la riga intera va alla shell, come farebbe `sh -c`.
//! (`:missione` non passa di qui: il router la riconosce prima, a testo intero.)

use super::App;
use super::view::{Ink, Row, Seg};
use magi_council::NodeId;
use magi_council::engine::Responder;
use magi_router::lexer;
use std::path::PathBuf;

impl App {
    /// Esegue un comando interno; `false` se la riga non lo è.
    pub(super) fn builtin(&mut self, line: &str) -> bool {
        let parsed = lexer::parse(line);
        let Some(cmd) = parsed.simple() else {
            if parsed.commands.first().and_then(|c| c.words.first()).is_some_and(|w| w == "cd") {
                self.screen.log(vec![Seg::new("cd inside a compound line only affects that line", Ink::Soft)]);
            }
            return false;
        };
        let words: Vec<&str> = cmd.words.iter().map(String::as_str).collect();
        match words.as_slice() {
            ["exit" | "quit" | "logout", ..] => self.request_quit(),
            ["clear"] => self.screen.clear(),
            ["cd"] => self.cd("~"),
            ["cd", target] => self.cd(target),
            ["export", assignments @ ..] => {
                for kv in assignments {
                    if let Some((k, v)) = kv.split_once('=') {
                        self.session.set_var(k, v.to_string());
                    }
                }
            }
            ["unset", names @ ..] => self.session.env.retain(|(k, _)| !names.contains(&k.as_str())),
            [":nodes" | ":nodi"] => self.show_nodes(),
            [":help" | ":aiuto" | "help"] => self.help = true,
            _ => return false,
        }
        true
    }

    fn cd(&mut self, target: &str) {
        let home = PathBuf::from(&self.session.home);
        let path = match target {
            "~" | "" => home,
            "-" => self.session.var("OLDPWD").map(PathBuf::from).unwrap_or_else(|| self.session.cwd.clone()),
            t if t.starts_with("~/") => home.join(&t[2..]),
            t => self.session.cwd.join(t),
        };
        match path.canonicalize() {
            Ok(p) if p.is_dir() => {
                let old = self.session.cwd.display().to_string();
                self.session.set_var("OLDPWD", old);
                self.session.branch = magi_git::branch(&p);
                self.session.cwd = p;
                self.session.last_exit = 0;
            }
            _ => {
                self.screen.say(format!("cd: {target}: no such directory"), Ink::Alert);
                self.session.last_exit = 1;
            }
        }
    }

    pub fn show_nodes(&mut self) {
        for id in NodeId::ALL {
            let n = self.node(id).clone();
            self.screen.push(Row::new(vec![
                Seg::new(format!("{:<12}", id.name()), Ink::Who(Responder::Node(id))).bold(),
                Seg::new(format!("{:<12}", id.role()), Ink::Muted),
                Seg::new(format!("{:<22}", n.backend.label()), Ink::Text),
                Seg::new(format!("{} · effort {}", n.backend.place_label(), n.effort), Ink::Muted),
            ]));
        }
        let s = &self.supervisor.seele;
        let place = if s.enabled { s.place_label() } else { "—" };
        let row = Row::new(vec![
            Seg::new(format!("{:<12}", "SEELE"), Ink::Seele).bold(),
            Seg::new(format!("{:<12}", "watcher"), Ink::Muted),
            Seg::new(format!("{:<22}", s.label()), Ink::Text),
            Seg::new(format!("{place} · wakes on alarms"), Ink::Muted),
        ]);
        self.screen.push(row);
        let d = &self.dispatcher;
        self.screen.push(Row::new(vec![
            Seg::new(format!("{:<12}", "DISPATCHER"), Ink::Text).bold(),
            Seg::new(format!("{:<12}", "casting"), Ink::Muted),
            Seg::new(format!("{:<22}", d.label()), Ink::Text),
            Seg::new("gives the roles of a mission to the most competent", Ink::Muted),
        ]));
    }
}
