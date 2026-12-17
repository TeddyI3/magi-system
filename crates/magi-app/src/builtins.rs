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
                self.screen.log(vec![Seg::new("cd in una riga composta vale solo per quella riga", Ink::Soft)]);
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
            [":nodi" | ":nodes"] => self.show_nodes(),
            [":aiuto" | ":help" | "help"] => self.show_help(),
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
                self.screen.say(format!("cd: {target}: directory inesistente"), Ink::Alert);
                self.session.last_exit = 1;
            }
        }
    }

    pub fn show_nodes(&mut self) {
        for id in NodeId::ALL {
            let n = self.node(id).clone();
            self.screen.push(Row::new(vec![
                Seg::new(format!("{:<12}", id.name()), Ink::Who(Responder::Node(id))).bold(),
                Seg::new(format!("{:<10}", id.role()), Ink::Muted),
                Seg::new(format!("{:<22}", n.backend.label()), Ink::Text),
                Seg::new(format!("{} · sforzo {}", n.backend.place_label(), n.effort), Ink::Muted),
            ]));
        }
        let s = &self.supervisor.seele;
        let place = if s.enabled { s.place_label() } else { "—" };
        let row = Row::new(vec![
            Seg::new(format!("{:<12}", "SEELE"), Ink::Seele).bold(),
            Seg::new(format!("{:<10}", "vigila"), Ink::Muted),
            Seg::new(format!("{:<22}", s.label()), Ink::Text),
            Seg::new(format!("{place} · si sveglia sugli allarmi"), Ink::Muted),
        ]);
        self.screen.push(row);
    }

    pub fn show_help(&mut self) {
        let help = [
            ("comando", "eseguito come in una shell normale (via /bin/sh -c)"),
            ("?? testo", "domanda al consiglio: il router sceglie il nodo (anche Ctrl+Spazio)"),
            (":missione testo", "un nodo scrive in una copia del progetto, un altro rivede, decidi tu"),
            ("F3", "apre la missione: seguirla, applicarla, guardare il diff, scartarla"),
            ("!comando", "esegue senza deliberazione"),
            ("Tab", "inserisce il comando suggerito dall'ultima risposta"),
            (":nodi", "mostra modelli e backend collegati"),
            ("F2", "mostra/nasconde il pannello del consiglio"),
            ("PagSu/PagGiù", "scorre l'output"),
            ("Ctrl+C / Ctrl+D", "interrompe il comando / esce"),
        ];
        for (k, v) in help {
            self.screen.push(Row::new(vec![Seg::new(format!("  {k:<16}"), Ink::Accent), Seg::new(v, Ink::Soft)]));
        }
    }
}
