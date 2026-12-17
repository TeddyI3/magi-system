//! Le missioni nell'app. `:missione richiesta` fa partire, in un thread, la
//! copia del progetto e [`magi_mission::run`]; gli eventi aggiornano il
//! pannello e la finestra della missione (F3). Alla fine decide l'utente:
//! applica, guarda il diff, tieni la copia, scarta. Niente entra nel progetto
//! da solo, e mai come commit.

use super::view::{Ink, LogEntry, Row, Seg};
use super::{App, Key, Lamp, Msg};
use magi_council::engine::Responder;
use magi_council::seele;
use magi_mission::{self as mission, Crew, Event, Phase, Report, Verdict};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Instant, SystemTime};

/// Righe del diff mostrate al massimo nella scrollback.
const DIFF_ROWS_BYTES: usize = 200_000;

/// A che punto è la missione.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stage {
    Preparing,
    Writing,
    Reviewing,
    Supervising,
    /// Il lavoro è pronto: decide l'utente.
    Ready,
}

/// Una conferma in sospeso (il secondo tasto la completa).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Cancel,
}

/// Ciò che arriva dal thread della missione.
pub enum MissionMsg {
    Prepared { copy: PathBuf, dirty: bool },
    Event(Event),
    Done(Result<Report, String>),
}

pub struct Mission {
    pub id: u32,
    pub brief: String,
    pub crew: Crew,
    pub stage: Stage,
    pub round: u8,
    pub started: Instant,
    /// La cartella della copia, quando c'è.
    pub copy: Option<PathBuf>,
    /// I file cambiati finora (mentre lo scrittore lavora).
    pub files: Vec<String>,
    /// L'ultimo verdetto del revisore, appena arriva (prima che la missione sia pronta).
    pub verdict: Option<Verdict>,
    /// Ciò che è successo, con l'ora.
    pub timeline: Vec<LogEntry>,
    pub report: Option<Report>,
    /// La finestra della missione è aperta.
    pub open: bool,
    pub confirm: Option<Confirm>,
    cancel: Arc<AtomicBool>,
}

impl Mission {
    pub fn running(&self) -> bool {
        self.stage != Stage::Ready
    }

    pub fn cancelling(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    fn note(&mut self, segs: Vec<Seg>) {
        self.timeline.push(LogEntry { at: SystemTime::now(), row: Row::new(segs) });
    }
}

fn who(r: Responder) -> Ink {
    Ink::Who(r)
}

impl App {
    pub(super) fn start_mission(&mut self, brief: String) {
        if let Some(m) = &mut self.mission {
            m.open = true;
            if !brief.is_empty() {
                self.screen.say("⟐ una missione è già in corso: F3 per seguirla", Ink::Accent);
            }
            return;
        }
        if brief.is_empty() {
            self.screen.say(
                "uso: :missione <richiesta> — un nodo scrive in una copia del progetto, un altro rivede, decidi tu",
                Ink::Muted,
            );
            return;
        }
        let crew = match Crew::new(&self.cfg.mission, &self.nodes) {
            Ok(c) => c,
            Err(e) => {
                self.screen.say(format!("⟐ missione: {e}"), Ink::Alert);
                return;
            }
        };
        let Some(parent) = self.cfg.mission.dir() else {
            self.screen.say("⟐ missione: non so dove creare la copia (HOME non impostata)", Ink::Alert);
            return;
        };
        let id = self.next_mission;
        self.next_mission += 1;
        let (w, r) = (&crew.writer, &crew.reviewer);
        self.screen.push(Row::new(vec![
            Seg::new(format!("⟐ 任務 MISSIONE #{id:04} · "), Ink::Accent).bold(),
            Seg::new(w.id.name(), who(Responder::Node(w.id))).bold(),
            Seg::new(format!(" ({}) scrive · ", w.backend.label()), Ink::Muted),
            Seg::new(r.id.name(), who(Responder::Node(r.id))).bold(),
            Seg::new(format!(" ({}) rivede · fino a {} giri · F3", r.backend.label(), crew.rounds), Ink::Muted),
        ]));
        if crew.same_family() {
            self.screen
                .say("  stessa famiglia per scrittore e revisore: la revisione incrociata vale meno", Ink::Accent);
        }
        self.screen.log(vec![Seg::new("任務 ", Ink::Accent), Seg::new(format!("#{id:04} avviata"), Ink::Soft)]);

        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, cwd, seele) = (self.tx.clone(), self.session.cwd.clone(), self.supervisor.seele.clone());
        let (thread_crew, flag, text) = (crew.clone(), cancel.clone(), brief.clone());
        std::thread::spawn(move || {
            let send = |msg: MissionMsg| {
                let _ = tx.send(Msg::Mission { id, msg });
            };
            let prepared = match mission::prepare(&cwd, &parent) {
                Ok(p) => p,
                Err(e) => return send(MissionMsg::Done(Err(e))),
            };
            send(MissionMsg::Prepared { copy: prepared.worktree.path().to_path_buf(), dirty: prepared.dirty });
            let tx_events = std::sync::Mutex::new(tx.clone());
            let emit = move |e: Event| {
                if let Ok(t) = tx_events.lock() {
                    let _ = t.send(Msg::Mission { id, msg: MissionMsg::Event(e) });
                }
            };
            let result = mission::run(&text, prepared.worktree, &thread_crew, &seele, &flag, &emit);
            send(MissionMsg::Done(result));
        });
        let mut m = Mission {
            id,
            brief,
            crew,
            stage: Stage::Preparing,
            round: 0,
            started: Instant::now(),
            copy: None,
            files: Vec::new(),
            verdict: None,
            timeline: Vec::new(),
            report: None,
            open: true,
            confirm: None,
            cancel,
        };
        m.note(vec![Seg::new("preparo la copia del progetto all'ultimo commit", Ink::Soft)]);
        self.mission = Some(m);
    }

    pub(super) fn on_mission(&mut self, id: u32, msg: MissionMsg) {
        if self.mission.as_ref().is_none_or(|m| m.id != id) {
            // Una missione già chiusa: solo il risultato conta, per non lasciare copie in giro.
            if let MissionMsg::Done(Ok(report)) = msg {
                let _ = report.worktree.remove();
            }
            return;
        }
        match msg {
            MissionMsg::Prepared { copy, dirty } => self.mission_prepared(copy, dirty),
            MissionMsg::Event(e) => self.mission_event(e),
            MissionMsg::Done(result) => self.mission_done(result),
        }
    }

    fn mission_prepared(&mut self, copy: PathBuf, dirty: bool) {
        let Some(m) = self.mission.as_mut() else { return };
        m.note(vec![Seg::new(format!("copia di lavoro: {}", copy.display()), Ink::Muted)]);
        if dirty {
            m.note(vec![Seg::new(
                "il progetto ha modifiche non registrate: la copia parte dall'ultimo commit e non le vede",
                Ink::Accent,
            )]);
        }
        m.copy = Some(copy);
    }

    fn mission_event(&mut self, e: Event) {
        let Some(m) = self.mission.as_mut() else { return };
        let (writer, reviewer) = (m.crew.writer.id, m.crew.reviewer.id);
        match e {
            Event::Phase(phase, round) => {
                m.round = round;
                m.stage = match phase {
                    Phase::Writing => Stage::Writing,
                    Phase::Reviewing => Stage::Reviewing,
                    Phase::Supervising => Stage::Supervising,
                };
                let (id, verb) = match phase {
                    Phase::Writing if round == 1 => (Responder::Node(writer), "✎ scrive"),
                    Phase::Writing => (Responder::Node(writer), "✎ corregge"),
                    Phase::Reviewing => (Responder::Node(reviewer), "◎ rivede"),
                    Phase::Supervising => (Responder::Seele, "審査 esamina"),
                };
                m.note(vec![
                    Seg::new(format!("giro {round} · "), Ink::Muted),
                    Seg::new(id.name(), who(id)).bold(),
                    Seg::new(format!(" {verb}"), Ink::Soft),
                ]);
            }
            // I nomi li sceglie lo scrittore: ripuliti prima di arrivare al terminale.
            Event::Files(files) => m.files = files.iter().map(|f| magi_text::one_line(f, 300)).collect(),
            Event::Wrote { round: _, summary, reply, place } => {
                let mut segs = vec![
                    Seg::new(writer.name(), who(Responder::Node(writer))).bold(),
                    Seg::new(format!(" ha finito: {}", mission::headline(&summary)), Ink::Soft),
                ];
                if reply.denied > 0 {
                    segs.push(Seg::new(format!(" · {} azioni negate dalla sandbox", reply.denied), Ink::Privacy));
                }
                m.note(segs);
                self.usage.account(&reply, place);
            }
            Event::Reviewed { round: _, review, reply, place } => {
                m.verdict = Some(review.verdict);
                let ink = match review.verdict {
                    Verdict::Approve => Ink::Good,
                    Verdict::Changes => Ink::Accent,
                    Verdict::Reject => Ink::Alert,
                };
                let high = review.count(mission::Severity::High);
                let issues = match (review.issues.len(), high) {
                    (0, _) => "nessun problema".to_string(),
                    (1, 0) => "1 problema".to_string(),
                    (1, _) => "1 problema, grave".to_string(),
                    (n, 0) => format!("{n} problemi"),
                    (n, 1) => format!("{n} problemi, 1 grave"),
                    (n, h) => format!("{n} problemi, {h} gravi"),
                };
                m.note(vec![
                    Seg::new(reviewer.name(), who(Responder::Node(reviewer))).bold(),
                    Seg::new(format!(" {} {}", review.verdict.kanji(), review.verdict.label()), ink).bold(),
                    Seg::new(format!(" · {issues}"), Ink::Soft),
                ]);
                self.usage.account(&reply, place);
            }
            Event::ReviewFailed { round: _, error } => {
                m.note(vec![Seg::new(
                    format!("revisione non riuscita: {}", magi_text::one_line(&error, 200)),
                    Ink::Alert,
                )]);
            }
            Event::Alarms(alarms) => {
                m.note(vec![
                    Seg::new("SEELE", Ink::Seele).bold(),
                    Seg::new(format!(" si sveglia: {}", seele::describe(&alarms)), Ink::Soft),
                ]);
                let names = alarms.iter().map(|a| a.trigger.label()).collect::<Vec<_>>().join(", ");
                self.screen.log(vec![
                    Seg::new("SEELE ", Ink::Seele).bold(),
                    Seg::new(format!("si sveglia · {names}"), Ink::Soft),
                ]);
                self.supervisor.lamp = Lamp::Reviewing;
            }
            Event::Ruled { ruling, reply, place } => {
                let ink = if ruling.is_veto() { Ink::Seele } else { Ink::Good };
                m.note(vec![
                    Seg::new("SEELE", Ink::Seele).bold(),
                    Seg::new(format!(" {} {}: {}", ruling.kanji(), ruling.label(), ruling.reason()), ink),
                ]);
                self.usage.account(&reply, place);
                self.supervisor.lamp = if ruling.is_veto() { Lamp::Vetoed } else { Lamp::Passed };
                if ruling.is_veto() {
                    self.supervisor.vetoes += 1;
                }
            }
        }
    }

    fn mission_done(&mut self, result: Result<Report, String>) {
        let Some(m) = self.mission.as_mut() else { return };
        let id = m.id;
        match result {
            Err(e) if m.cancelling() => {
                self.mission = None;
                let detail = if e == "missione annullata" {
                    String::new()
                } else {
                    format!(" ({})", magi_text::one_line(&e, 200))
                };
                self.screen.say(
                    format!("⟐ missione #{id:04} annullata: CLI fermata, copia tolta, progetto intatto{detail}"),
                    Ink::Muted,
                );
                self.screen.log(vec![Seg::new(format!("任務 #{id:04} annullata"), Ink::Soft)]);
            }
            Err(e) => {
                self.mission = None;
                self.screen
                    .say(format!("⟐ missione #{id:04} non riuscita: {}", magi_text::one_line(&e, 400)), Ink::Alert);
                self.screen.log(vec![Seg::new(format!("任務 #{id:04} fallita"), Ink::Alert)]);
            }
            Ok(report) => {
                m.stage = Stage::Ready;
                let verdict = match &report.review {
                    Some(r) => format!("{} {} {}", m.crew.reviewer.id.name(), r.verdict.kanji(), r.verdict.label()),
                    None => "senza giudizio del revisore".to_string(),
                };
                let ink = if report.clean_approval() { Ink::Good } else { Ink::Accent };
                let line = format!("⟐ missione #{id:04} pronta · {} · {verdict} · F3 per decidere", report.stat());
                m.note(vec![Seg::new(format!("pronta · {}", report.stat()), ink).bold()]);
                m.report = Some(report);
                self.screen.say(line, ink);
                self.screen.log(vec![Seg::new(format!("任務 #{id:04} pronta"), ink)]);
                // Si apre da sola solo se l'utente non sta facendo altro.
                let idle = self.editor.is_empty() && self.running.is_none() && self.deliberation.is_none();
                if idle && let Some(m) = self.mission.as_mut() {
                    m.open = true;
                }
            }
        }
    }

    /// I tasti quando la finestra della missione è aperta.
    pub(super) fn on_mission_key(&mut self, key: Key) {
        let Some(m) = self.mission.as_mut() else { return };
        let pending = m.confirm.take();
        match key {
            Key::Esc | Key::F(3) => m.open = false,
            Key::Char('x') if m.running() => {
                if pending == Some(Confirm::Cancel) {
                    m.cancel.store(true, Ordering::Relaxed);
                    m.note(vec![Seg::new("annullamento: fermo la CLI e tolgo la copia", Ink::Alert)]);
                } else {
                    m.confirm = Some(Confirm::Cancel);
                }
            }
            Key::Char('a') if m.stage == Stage::Ready => {
                if m.report.as_ref().is_some_and(Report::clean_approval) {
                    self.apply_mission(false);
                } else {
                    m.note(vec![Seg::new(
                        "il revisore non ha approvato, o SEELE ha posto il veto: ! per applicare comunque",
                        Ink::Accent,
                    )]);
                }
            }
            Key::Char('!') if m.stage == Stage::Ready => self.apply_mission(true),
            Key::Char('d') if m.stage == Stage::Ready => {
                m.open = false;
                self.show_mission_diff();
            }
            Key::Char('t') if m.stage == Stage::Ready => self.keep_mission(),
            Key::Char('r') if m.stage == Stage::Ready => self.discard_mission(),
            _ => {}
        }
    }

    fn apply_mission(&mut self, forced: bool) {
        let Some(report) = self.mission.as_ref().and_then(|m| m.report.as_ref()) else { return };
        match report.worktree.apply(&report.snapshot) {
            Ok(()) => {
                let Some(m) = self.mission.take() else { return };
                let Some(report) = m.report else { return };
                let how = if forced { " contro il parere del revisore o di SEELE" } else { "" };
                self.screen.say(
                    format!(
                        "⟐ missione #{:04} applicata{how}: {} · nessun commit: rivedi con git diff e registra quando vuoi",
                        m.id,
                        report.stat()
                    ),
                    if forced { Ink::Accent } else { Ink::Good },
                );
                self.screen.log(vec![Seg::new(format!("任務 #{:04} applicata", m.id), Ink::Good)]);
                if forced {
                    self.screen.log(vec![Seg::new("applicata dall'utente nonostante i pareri", Ink::Alert)]);
                }
                std::thread::spawn(move || {
                    let _ = report.worktree.remove();
                });
                self.session.branch = magi_git::branch(&self.session.cwd);
            }
            Err(e) => {
                let copy = report.worktree.path().display().to_string();
                if let Some(m) = self.mission.as_mut() {
                    m.note(vec![Seg::new(format!("non si applica al progetto così com'è ora: {e}"), Ink::Alert)]);
                    m.note(vec![Seg::new(
                        format!("la copia resta in {copy}: t per tenerla, r per scartarla"),
                        Ink::Muted,
                    )]);
                }
            }
        }
    }

    fn keep_mission(&mut self) {
        let Some(m) = self.mission.take() else { return };
        let Some(report) = m.report else { return };
        let path = report.worktree.keep();
        self.screen.say(format!("⟐ missione #{:04}: la copia resta in {}", m.id, path.display()), Ink::Muted);
        self.screen.say(
            "  per toglierla: git worktree remove <cartella> (dal progetto); per applicarla a mano: git -C <cartella> diff HEAD | git apply",
            Ink::Muted,
        );
    }

    fn discard_mission(&mut self) {
        let Some(m) = self.mission.take() else { return };
        self.screen.say(format!("⟐ missione #{:04} scartata: copia tolta, progetto intatto", m.id), Ink::Muted);
        if let Some(report) = m.report {
            std::thread::spawn(move || {
                let _ = report.worktree.remove();
            });
        }
    }

    /// Il diff nella scrollback, colorato e ripulito (è testo scritto da un modello).
    fn show_mission_diff(&mut self) {
        let Some(report) = self.mission.as_ref().and_then(|m| m.report.as_ref()) else { return };
        let (text, cut) = mission::diff::excerpt(&report.snapshot.text(), DIFF_ROWS_BYTES);
        let rows: Vec<Row> = text
            .lines()
            .map(|l| {
                let l = magi_text::clean(l);
                let ink = if l.starts_with("diff --git") {
                    Ink::Text
                } else if l.starts_with("+++") || l.starts_with("---") {
                    Ink::Muted
                } else if l.starts_with('+') {
                    Ink::Good
                } else if l.starts_with('-') {
                    Ink::Alert
                } else if l.starts_with("@@") {
                    Ink::Accent
                } else {
                    Ink::Soft
                };
                Row::one(l, ink)
            })
            .collect();
        for row in rows {
            self.screen.push(row);
        }
        if cut {
            self.screen.say("(diff accorciato: il resto è nella copia di lavoro)", Ink::Muted);
        }
        self.screen.say("⟐ F3 per tornare alla missione", Ink::Muted);
    }

    /// Prima di uscire: una missione in corso viene annullata (e la sua copia
    /// tolta), una pronta lascia la sua copia. Restituisce cosa dire all'utente.
    pub fn shutdown(&mut self) -> Vec<String> {
        let Some(m) = self.mission.take() else { return Vec::new() };
        if let Some(report) = m.report {
            let path = report.worktree.keep();
            return vec![format!("magi: la copia della missione #{:04} resta in {}", m.id, path.display())];
        }
        m.cancel.store(true, Ordering::Relaxed);
        // Aspetta che il thread fermi la CLI e tolga la copia (al massimo qualche secondo).
        let deadline = Instant::now() + std::time::Duration::from_secs(8);
        while Instant::now() < deadline {
            match self.rx.recv_timeout(std::time::Duration::from_millis(100)) {
                Ok(Msg::Mission { msg: MissionMsg::Done(result), .. }) => {
                    // Finita proprio mentre uscivi: era in corso, quindi la copia si toglie come promesso.
                    if let Ok(report) = result {
                        let _ = report.worktree.remove();
                    }
                    return vec![format!("magi: missione #{:04} annullata", m.id)];
                }
                Ok(_) | Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => break,
            }
        }
        vec![format!(
            "magi: missione #{:04} interrotta; se resta una copia, è in {}",
            m.id,
            self.cfg.mission.dir().map(|d| d.display().to_string()).unwrap_or_default()
        )]
    }
}
