//! Built-in commands: they only count as a single command. In a compound line
//! (`cd x && make`) the whole line goes to the shell, as `sh -c` would do.
//! (`:m`, `:t`, `:a`, `:b` and `:d` do not come through here: the router
//! recognises them first, with their text whole; so are `:n`, `:p` and `:notes`.
//! `:missions` does: it lists the archive, `:missions <id>` opens one.)

use super::App;
use super::view::{Ink, Row, Seg};
use magi_council::NodeId;
use magi_council::engine::Responder;
use magi_router::lexer;
use std::path::PathBuf;

impl App {
    /// Runs a built-in command; `false` if the line is not one.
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
            ["exit" | "quit" | "logout" | ":q", ..] => self.request_quit(),
            ["clear"] => self.reset_context(true),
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
            [":angels"] => self.show_angels(),
            [":missions"] => self.list_missions(),
            [":missions", id] => self.open_mission(id),
            [":project"] => self.show_project(None),
            [":project", "drop", n] => self.show_project(Some((true, n))),
            [":project", "keep", n] => self.show_project(Some((false, n))),
            [":guide"] => self.show_guide(),
            [":guide", "approve"] => self.approve_guide(),
            [":copy" | ":copia"] => self.copy(),
            [":h" | ":help" | ":aiuto" | "help"] => self.help = true,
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
                if p != self.session.cwd {
                    self.reset_context(false);
                }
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
        let d = &self.choir.metatron;
        self.screen.push(Row::new(vec![
            Seg::new(format!("{:<12}", "METATRON"), Ink::Text).bold(),
            Seg::new(format!("{:<12}", "casting"), Ink::Muted),
            Seg::new(format!("{:<22}", d.label()), Ink::Text),
            Seg::new("reads the request; the seats go by advantage", Ink::Muted),
        ]));
    }

    /// Who supplies each archangel on a large request, when the skills decide.
    fn show_angels(&mut self) {
        let roster = match self.choir.roster(&self.nodes, &self.cfg) {
            Ok(r) => r,
            Err(e) => return self.screen.say(format!("◆ no mission is possible: {e}"), Ink::Alert),
        };
        for (a, fixed) in roster {
            self.screen.push(Row::new(vec![
                Seg::new(format!("{:<9}", a.angel.name()), Ink::Who(Responder::Node(a.id()))).bold(),
                Seg::new(format!("{:<10}", a.angel.trade()), Ink::Muted),
                Seg::new(format!("{:<12}", a.id().name()), Ink::Text),
                Seg::new(format!("{:<16}", a.node.backend.label()), Ink::Text),
                Seg::new(if fixed { "fixed in [angels]" } else { "by skill" }, Ink::Muted),
            ]));
        }
        let text = "by skill alone: what the request is about and what is left of the plans may change it; \
                    :d <request> shows how";
        self.screen.push(Row::one(text, Ink::Muted).note());
    }
}
