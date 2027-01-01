//! What comes back to a request that needs no mission: an answer, or the command that starts
//! a program. Both are cleaned and shown with who said them; when an alarm fires, what they
//! suggest is held until SEELE has ruled. Nothing runs by itself: a command goes on the
//! command line, and Enter is the user's.

use super::entrance::{Asking, Lead, Next};
use super::view::{self, Ink, Row, Seg};
use super::{App, Lamp, NodeState, Suggestion};
use magi_backends::Place;
use magi_council::engine::{self, Responder};
use magi_council::seele;
use magi_mission::inquiry::Sees;
use magi_mission::{Proposal, Sent, Told};

impl App {
    /// Says who has the request, what they can look at and why it is them.
    pub(super) fn announce(&mut self, s: &Sent) {
        if !s.notes.is_empty() {
            let names = magi_text::one_line(&s.notes.join(", "), 120);
            self.screen.log(vec![Seg::new("notes ", Ink::Soft), Seg::new(names, Ink::Muted)]);
        }
        match s.by {
            Responder::Node(id) => self.node_state[id.index()] = NodeState::Thinking,
            Responder::Seele => self.supervisor.lamp = Lamp::Answering,
        }
        let place = match s.place {
            Place::Cloud => "cloud",
            Place::Local => "nothing leaves this machine",
            Place::Demo => "demo",
        };
        let mut segs = vec![
            Seg::new(s.who(), Ink::Who(s.by)).bold(),
            Seg::new(format!(" · {} · {place} · ", s.model), Ink::Muted),
            // Whoever sees less than the project may know less than it takes.
            Seg::new(s.sees.label(), if s.sees == Sees::Project { Ink::Muted } else { Ink::Soft }),
        ];
        if !s.why.is_empty() {
            segs.push(Seg::new(format!(" · {}", s.why), Ink::Muted));
        }
        if s.redacted > 0 {
            let secrets = if s.redacted == 1 { "1 secret".to_string() } else { format!("{} secrets", s.redacted) };
            segs.push(Seg::new(format!(" · {secrets} redacted"), Ink::Privacy));
        }
        self.screen.push(Row::new(segs).gutter(Ink::Who(s.by)).note());
        self.screen.log(vec![Seg::new("→ ", Ink::Soft), Seg::new(s.who(), Ink::Who(s.by))]);
    }

    pub(super) fn on_answer(&mut self, asked: Asking, result: Result<Told<String>, String>) {
        let told = match result {
            Ok(told) => told,
            Err(e) => return self.nobody_answered(&asked, &e),
        };
        let by = told.from.by;
        self.usage.count(told.from.place);
        let body = magi_text::clean(&told.what);
        self.render_answer(by, &body, magi_text::plain(&told.what));
        let found = engine::suggestion(&body);
        let held = self.held(by, &asked, &body, found.clone());
        if let Some(cmd) = found {
            let request = asked.request.clone();
            self.entrance.lead = Some(Lead { request, cmd: cmd.clone(), typing: false });
            self.suggestion = Some(Suggestion { by, cmd, held });
        }
        self.leads_to(&told, Next::Do { request: asked.request, answer: body });
    }

    /// The command goes on the command line, with the cursor where there is something to
    /// write; if the user is typing, or SEELE looks at it first, Tab takes it.
    pub(super) fn on_found(&mut self, asked: Asking, result: Result<Told<Proposal>, String>) {
        let told = match result {
            Ok(told) => told,
            Err(e) => return self.nobody_answered(&asked, &e),
        };
        let (by, p) = (told.from.by, &told.what);
        self.usage.count(told.from.place);
        if p.command.is_empty() {
            let why = if p.why.is_empty() { "nothing here does it" } else { &p.why };
            self.screen.push(Row::one(why, Ink::Soft).gutter(Ink::Who(by)));
            let answer = format!("Nothing here does it yet: {why}");
            return self.leads_to(&told, Next::Do { request: asked.request, answer });
        }
        self.screen.push(Row::one(p.why.clone(), Ink::Soft).gutter(Ink::Who(by)));
        self.screen.push(Row::new(vec![Seg::new(format!(" {} ", p.command), Ink::Code)]).gutter(Ink::Who(by)));
        if !p.missing.is_empty() {
            let text = format!("to write between the quotes: {}", p.missing.join(", "));
            self.screen.push(Row::one(text, Ink::Accent).gutter(Ink::Who(by)).note());
        }
        let (cmd, typing) = (p.command.clone(), p.typing);
        let held = self.held(by, &asked, &p.why, Some(cmd.clone()));
        self.entrance.lead = Some(Lead { request: asked.request.clone(), cmd: cmd.clone(), typing });
        if held.is_some() || !self.offer(cmd.clone()) {
            self.suggestion = Some(Suggestion { by, cmd: cmd.clone(), held });
        } else {
            self.screen.push(Row::one("Enter runs it · Ctrl+U clears the line", Ink::Muted).note());
        }
        let answer = format!("magi found this command, which does not do what is wanted: {cmd}\n{}", told.what.why);
        self.leads_to(&told, Next::Do { request: asked.request, answer });
    }

    /// SEELE's rules on what a node of the council said; its own words do not go through them.
    fn held(&mut self, by: Responder, asked: &Asking, said: &str, cmd: Option<String>) -> Option<u32> {
        let Responder::Node(_) = by else { return None };
        let alarms = seele::answer_alarms(&self.supervisor.seele, &asked.context, said, cmd.as_deref());
        (!alarms.is_empty()).then(|| self.wake_for_answer(by, asked.request.clone(), said.to_string(), cmd, alarms))
    }

    /// What it cost, and what F5 does with it.
    fn leads_to<T>(&mut self, told: &Told<T>, next: Next) {
        let cost = if told.tokens.output > 0 { format!("{} · ", told.tokens.label()) } else { String::new() };
        let text = format!("{cost}F5: {}", next.label());
        self.screen.push(Row::one(text, Ink::Muted).gutter(Ink::Who(told.from.by)).note());
        self.entrance.next = Some(next);
    }

    pub(super) fn nobody_answered(&mut self, asked: &Asking, e: &str) {
        if let Some(Responder::Node(id)) = asked.by {
            self.node_state[id.index()] = NodeState::Error;
        }
        self.screen.push(Row::one(magi_text::one_line(e, 300), Ink::Alert).gutter(Ink::Alert));
        if magi_backends::refused(e) {
            self.screen.say(
                "  often a false positive (cybersecurity, biology): ↑ recalls the request so you can rephrase it, or \
                 give the archangel to another node in [angels]",
                Ink::Accent,
            );
        }
    }

    /// The answer line by line, with the speaker's colour on the left edge. The first row
    /// keeps the text as it was written, to copy it.
    fn render_answer(&mut self, by: Responder, body: &str, source: String) {
        let mut in_code = false;
        let mut source = Some(source.trim().to_string());
        for raw in body.trim().lines() {
            if raw.trim_start().starts_with("```") {
                in_code = !in_code;
                continue;
            }
            let row =
                if in_code { Row::new(vec![Seg::new(format!(" {raw} "), Ink::Code)]) } else { view::markdown(raw) };
            let row = row.gutter(Ink::Who(by));
            self.screen.push(match source.take() {
                Some(text) => row.source(text),
                None => row,
            });
        }
    }
}
