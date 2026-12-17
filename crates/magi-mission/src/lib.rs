//! Le missioni: un nodo scrive codice in una copia separata del progetto, un
//! nodo di un'altra famiglia lo rivede, e niente entra nel progetto senza il sì
//! dell'utente. Le usano la TUI (`:missione`) e `magi --missione`.
//!
//! 1. [`prepare`]: una copia del progetto (git worktree) all'ultimo commit, fuori dal progetto;
//! 2. scrittura: lo scrittore modifica solo la copia (claude ristretto, o codex nella sua sandbox);
//! 3. revisione: il revisore legge il diff e la copia, in sola lettura;
//! 4. correzione: se il revisore chiede modifiche, lo scrittore corregge (fino a `rounds` giri);
//! 5. SEELE: si sveglia se il diff contiene segreti, file che si eseguono da soli, collegamenti…;
//! 6. l'utente decide: applica (solo i file, nessun commit), tieni la copia, scarta.
//!
//! - [`diff`]: righe aggiunte, estratti e statistiche
//! - [`review`]: il giudizio del revisore
//! - `prompts`: i testi per lo scrittore e per il revisore
//! - `mock`: scrittore e revisore senza modelli, per la demo e i test

pub mod diff;
mod mock;
mod prompts;
pub mod review;

pub use magi_git::{FileStat, Snapshot, Worktree};
pub use review::{Issue, Review, Severity, Verdict};

use magi_backends::{Call, Place, Reply, Tools, Workdir};
use magi_config::MissionConfig;
use magi_council::seele::{self, Alarm, Ruling, Seele, Subject, Work};
use magi_council::{Node, NodeId};
use magi_router as router;
use magi_text as text;
use magi_text::fence::Fence;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// Quanta parte del diff vede il revisore (il resto lo legge dai file, se può).
const REVIEW_DIFF: usize = 60_000;
/// Quanta parte del diff vede SEELE.
const SEELE_DIFF: usize = 20_000;

/// Chi scrive e chi rivede.
#[derive(Clone, Debug)]
pub struct Crew {
    pub writer: Node,
    pub reviewer: Node,
    pub rounds: u8,
}

impl Crew {
    /// I due nodi scelti in `[mission]`, con lo sforzo e il tempo delle missioni.
    pub fn new(cfg: &MissionConfig, nodes: &[Node; 3]) -> Result<Crew, String> {
        let pick = |id: NodeId| Node {
            effort: cfg.effort.clone(),
            timeout: Duration::from_secs(cfg.timeout_secs),
            ..nodes[id.index()].clone()
        };
        let writer = pick(NodeId::named(cfg.writer));
        if !writer.backend.can_edit() && !writer.backend.is_mock() {
            return Err(format!(
                "{} usa {}, che non sa restare nella copia di lavoro: in [mission] scegli come writer \
                 un nodo con claude o codex",
                writer.id.name(),
                writer.backend.label()
            ));
        }
        Ok(Crew { writer, reviewer: pick(NodeId::named(cfg.reviewer)), rounds: cfg.rounds() })
    }

    /// Scrittore e revisore della stessa famiglia: la revisione incrociata vale meno.
    pub fn same_family(&self) -> bool {
        !self.writer.backend.is_mock() && self.writer.backend.family() == self.reviewer.backend.family()
    }
}

/// La frase che riassume un riepilogo: la prima riga con del testo vero, senza
/// i segni del markdown (i titoli come «**Riepilogo**» non dicono niente).
pub fn headline(summary: &str) -> String {
    let plain =
        |l: &str| l.replace("**", "").replace('`', "").trim_start_matches(['#', '-', '*', ' ']).trim().to_string();
    let lines: Vec<String> = summary.lines().map(plain).filter(|l| !l.is_empty()).collect();
    lines
        .iter()
        .find(|l| l.chars().count() >= 30 && !l.ends_with(':'))
        .or(lines.first())
        .map(|l| text::one_line(l, 200))
        .unwrap_or_else(|| "(nessun riepilogo)".to_string())
}

/// La copia di lavoro pronta, e se il progetto aveva modifiche non registrate
/// (la copia parte dall'ultimo commit: quelle modifiche lo scrittore non le vede).
pub struct Prepared {
    pub worktree: Worktree,
    pub dirty: bool,
}

/// Crea la copia del progetto che contiene `cwd` dentro `parent`.
pub fn prepare(cwd: &Path, parent: &Path) -> Result<Prepared, String> {
    let repo =
        magi_git::toplevel(cwd).ok_or("la missione lavora su una copia git del progetto: qui non c'è un repository")?;
    let dirty = magi_git::is_dirty(&repo);
    let stem: String = repo
        .file_name()
        .map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect())
        .unwrap_or_default();
    let stem = if stem.is_empty() { "progetto".to_string() } else { stem.chars().take(40).collect() };
    let name = format!("{stem}-{}", &text::ids::random_hex()[..8]);
    Ok(Prepared { worktree: Worktree::create(&repo, parent, &name)?, dirty })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Writing,
    Reviewing,
    Supervising,
}

/// Ciò che succede durante una missione, per chi la mostra.
#[derive(Debug, Clone)]
pub enum Event {
    /// Comincia una fase del giro indicato.
    Phase(Phase, u8),
    /// I file cambiati finora nella copia, mentre lo scrittore lavora.
    Files(Vec<String>),
    Wrote {
        round: u8,
        summary: String,
        reply: Reply,
        place: Place,
    },
    Reviewed {
        round: u8,
        review: Review,
        reply: Reply,
        place: Place,
    },
    /// Il revisore non ha dato un giudizio valido: la missione arriva all'utente senza.
    ReviewFailed {
        round: u8,
        error: String,
    },
    /// SEELE si sveglia su questi allarmi.
    Alarms(Vec<Alarm>),
    Ruled {
        ruling: Ruling,
        reply: Reply,
        place: Place,
    },
}

/// Il risultato da mettere davanti all'utente.
#[derive(Debug)]
pub struct Report {
    pub worktree: Worktree,
    pub snapshot: Snapshot,
    /// L'ultimo riepilogo dello scrittore.
    pub summary: String,
    /// L'ultimo giudizio del revisore.
    pub review: Option<Review>,
    /// Qualcosa non è andato fino in fondo (revisione o correzione non riuscita).
    pub note: Option<String>,
    pub alarms: Vec<Alarm>,
    pub ruling: Option<Ruling>,
    /// Giri di scrittura fatti.
    pub rounds: u8,
}

impl Report {
    /// Si può applicare con un tasto solo: il revisore approva, tutto è andato
    /// fino in fondo e SEELE (se si è svegliato) non obietta.
    pub fn clean_approval(&self) -> bool {
        self.review.as_ref().is_some_and(|r| r.verdict == Verdict::Approve)
            && self.note.is_none()
            && !self.ruling.as_ref().is_some_and(Ruling::is_veto)
    }

    /// `3 file · +120 −4`
    pub fn stat(&self) -> String {
        format!("{} file · +{} −{}", self.snapshot.files.len(), self.snapshot.added(), self.snapshot.removed())
    }
}

/// Esegue la missione. Bloccante: la TUI la chiama da un thread. Se non
/// arriva fino all'utente (errore, annullamento), la copia viene tolta.
pub fn run(
    brief: &str,
    worktree: Worktree,
    crew: &Crew,
    seele: &Seele,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<Report, String> {
    match work(brief, &worktree, crew, seele, cancel, emit) {
        Ok(done) => Ok(Report {
            worktree,
            snapshot: done.snapshot,
            summary: done.summary,
            review: done.review,
            note: done.note,
            alarms: done.alarms,
            ruling: done.ruling,
            rounds: done.rounds,
        }),
        Err(e) => {
            let e = if cancel.load(Ordering::Relaxed) { "missione annullata".to_string() } else { e };
            match worktree.remove() {
                Ok(()) => Err(e),
                Err(r) => Err(format!("{e} ({r})")),
            }
        }
    }
}

struct Done {
    snapshot: Snapshot,
    summary: String,
    review: Option<Review>,
    note: Option<String>,
    alarms: Vec<Alarm>,
    ruling: Option<Ruling>,
    rounds: u8,
}

fn work(
    brief: &str,
    wt: &Worktree,
    crew: &Crew,
    seele: &Seele,
    cancel: &AtomicBool,
    emit: &(dyn Fn(Event) + Sync),
) -> Result<Done, String> {
    let stopped = || cancel.load(Ordering::Relaxed);
    let mut summary = String::new();
    let mut review: Option<Review> = None;
    let mut note = None;
    let mut rounds = 0;
    for round in 1..=crew.rounds {
        if stopped() {
            return Err("missione annullata".into());
        }
        emit(Event::Phase(Phase::Writing, round));
        let user = match &review {
            None => prompts::first_round(brief),
            Some(r) => prompts::fix_round(brief, &crew.reviewer, r, &Fence::new()),
        };
        let written = watching(wt, emit, || write(crew, wt, brief, &user, round, cancel));
        if stopped() {
            return Err("missione annullata".into());
        }
        match written {
            Ok(reply) => {
                summary = text::clean(&reply.text).trim().to_string();
                let place = crew.writer.backend.place();
                emit(Event::Wrote { round, summary: summary.clone(), reply, place });
            }
            Err(e) if round == 1 => return Err(e),
            Err(e) => {
                note = Some(format!("correzione non riuscita ({e}): il giudizio è del giro precedente"));
                break;
            }
        }
        rounds = round;
        let snapshot = wt.snapshot()?;
        if snapshot.is_empty() {
            return Err(format!(
                "{} non ha modificato nessun file. {}",
                crew.writer.id.name(),
                text::one_line(&summary, 400)
            ));
        }
        emit(Event::Phase(Phase::Reviewing, round));
        match judge(crew, wt, brief, &summary, &snapshot, review.as_ref(), round, cancel) {
            Ok((r, reply)) => {
                let approved = r.verdict == Verdict::Approve;
                emit(Event::Reviewed { round, review: r.clone(), reply, place: crew.reviewer.backend.place() });
                review = Some(r);
                if approved {
                    break;
                }
            }
            Err(_) if stopped() => return Err("missione annullata".into()),
            Err(error) => {
                emit(Event::ReviewFailed { round, error: error.clone() });
                note = Some(format!("revisione non riuscita: {error}"));
                review = None;
                break;
            }
        }
    }
    let snapshot = wt.snapshot()?;
    let alarms = seele::work_alarms(seele, &diff::work_files(&snapshot), &summary);
    let mut ruling = None;
    if !alarms.is_empty() {
        emit(Event::Alarms(alarms.clone()));
        emit(Event::Phase(Phase::Supervising, rounds));
        let (r, reply) =
            supervise(brief, crew, seele, wt, &snapshot, &summary, review.as_ref(), note.as_deref(), &alarms);
        emit(Event::Ruled { ruling: r.clone(), reply, place: seele.backend.place() });
        ruling = Some(r);
    }
    Ok(Done { snapshot, summary, review, note, alarms, ruling, rounds })
}

/// Esegue `job` (lo scrittore al lavoro) e intanto, ogni secondo, dice quali file sono cambiati.
fn watching<T>(wt: &Worktree, emit: &(dyn Fn(Event) + Sync), job: impl FnOnce() -> T) -> T {
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        s.spawn(|| {
            let mut last: Vec<String> = Vec::new();
            while !done.load(Ordering::Relaxed) {
                let now = wt.changed();
                if now != last {
                    emit(Event::Files(now.clone()));
                    last = now;
                }
                for _ in 0..10 {
                    if done.load(Ordering::Relaxed) {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
            }
        });
        let out = job();
        done.store(true, Ordering::Relaxed);
        out
    })
}

fn write(crew: &Crew, wt: &Worktree, brief: &str, user: &str, round: u8, cancel: &AtomicBool) -> Result<Reply, String> {
    let writer = &crew.writer;
    if writer.backend.is_mock() {
        return mock::write(wt.path(), brief, round);
    }
    let system = prompts::writer_system(writer);
    writer
        .backend
        .complete(&Call {
            system: &system,
            user,
            effort: &writer.effort,
            schema: None,
            workdir: Workdir::Project(wt.path()),
            timeout: writer.timeout,
            tools: Tools::Edit,
            cancel: Some(cancel),
        })
        .map_err(|e| format!("{}: {e:#}", writer.id.name()))
}

#[allow(clippy::too_many_arguments)]
fn judge(
    crew: &Crew,
    wt: &Worktree,
    brief: &str,
    summary: &str,
    snapshot: &Snapshot,
    previous: Option<&Review>,
    round: u8,
    cancel: &AtomicBool,
) -> Result<(Review, Reply), String> {
    let reviewer = &crew.reviewer;
    if reviewer.backend.is_mock() {
        return Ok((mock::review(round), Reply::default()));
    }
    // Verso il cloud i segreti veri si oscurano; il codice resta leggibile.
    let cloud = reviewer.backend.place() == Place::Cloud;
    let hide = |s: &str| if cloud { router::redact_code(s).0 } else { s.to_string() };
    let (excerpt, truncated) = diff::excerpt(&snapshot.text(), REVIEW_DIFF);
    let (summary, diff) = (hide(summary), hide(&excerpt));
    let files = diff::stat_text(&snapshot.files);
    let request = prompts::ReviewRequest { brief, summary: &summary, files: &files, diff: &diff, truncated, previous };
    let user = prompts::review_request(&request, &Fence::new());
    let system = prompts::reviewer_system(reviewer, &crew.writer);
    let schema = review::schema();
    let reply = reviewer
        .backend
        .complete(&Call {
            system: &system,
            user: &user,
            effort: &reviewer.effort,
            schema: Some(&schema),
            workdir: Workdir::Project(wt.path()),
            timeout: reviewer.timeout,
            tools: Tools::Read,
            cancel: Some(cancel),
        })
        .map_err(|e| format!("{}: {e:#}", reviewer.id.name()))?;
    Ok((review::parse(&reply.text)?, reply))
}

#[allow(clippy::too_many_arguments)]
fn supervise(
    brief: &str,
    crew: &Crew,
    seele: &Seele,
    wt: &Worktree,
    snapshot: &Snapshot,
    summary: &str,
    review: Option<&Review>,
    note: Option<&str>,
    alarms: &[Alarm],
) -> (Ruling, Reply) {
    let who = |n: &Node| format!("{} ({})", n.id.name(), n.backend.label());
    let (writer, reviewer) = (who(&crew.writer), who(&crew.reviewer));
    let verdict = match (review, note) {
        (Some(r), _) => format!("{} {} — {}", r.verdict.kanji(), r.verdict.label(), r.summary),
        (None, Some(n)) => n.to_string(),
        (None, None) => "nessun giudizio".to_string(),
    };
    let issues = review.map(Review::as_text).unwrap_or_default();
    let files = diff::stat_text(&snapshot.files);
    let (excerpt, _) = diff::excerpt(&snapshot.text(), SEELE_DIFF);
    let work = Work {
        brief,
        writer: &writer,
        reviewer: &reviewer,
        verdict: &verdict,
        issues: &issues,
        files: &files,
        summary,
        diff: &excerpt,
    };
    let cwd = wt.repo().display().to_string();
    let git = magi_git::status(wt.repo());
    let case = seele::Review { subject: Subject::Mission(&work), alarms, cwd: &cwd, git_status: &git };
    match seele::review(seele, &case) {
        Ok((ruling, reply)) => (ruling, reply),
        Err(e) => (seele::settle(seele, Err(format!("{e:#}"))), Reply::default()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::Backend;
    use magi_config::{NodeName, SeeleConfig};
    use std::path::PathBuf;
    use std::process::Command;
    use std::sync::Mutex;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-missione-prova-{}", text::ids::random_hex()));
            std::fs::create_dir(&p).unwrap();
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .args(["-c", "user.name=prova", "-c", "user.email=prova@example.invalid", "-c", "commit.gpgsign=false"])
            .args(["-c", "core.hooksPath=/dev/null"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    fn repo() -> TempDir {
        let t = TempDir::new();
        git(&t.0, &["init", "-q"]);
        std::fs::write(t.0.join("README.md"), "progetto\n").unwrap();
        git(&t.0, &["add", "-A"]);
        git(&t.0, &["commit", "-qm", "inizio"]);
        t
    }

    fn demo_crew(rounds: u8) -> Crew {
        let nodes = NodeId::ALL.map(|id| Node {
            id,
            backend: Backend::Mock,
            effort: "low".into(),
            timeout: Duration::from_secs(5),
            isolate: true,
        });
        Crew::new(&MissionConfig { rounds, ..MissionConfig::default() }, &nodes).unwrap()
    }

    fn rules() -> Seele {
        Seele::new(&SeeleConfig::default(), Backend::Mock, Duration::from_secs(1), true)
    }

    #[test]
    fn a_demo_mission_writes_gets_reviewed_fixes_and_waits_for_the_user() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        assert!(!prepared.dirty);
        let events = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        let report = run("scrivi una nota", prepared.worktree, &demo_crew(2), &rules(), &cancel, &|e| {
            events.lock().unwrap().push(e)
        })
        .unwrap();

        assert_eq!(report.rounds, 2, "il revisore demo chiede una modifica, poi approva");
        assert!(report.clean_approval() && report.alarms.is_empty() && report.ruling.is_none());
        assert_eq!(report.snapshot.files[0].path, mock::FILE);
        let events = events.into_inner().unwrap();
        let verdicts: Vec<Verdict> = events
            .iter()
            .filter_map(|e| if let Event::Reviewed { review, .. } = e { Some(review.verdict) } else { None })
            .collect();
        assert_eq!(verdicts, [Verdict::Changes, Verdict::Approve]);
        assert!(!project.0.join(mock::FILE).exists(), "niente entra nel progetto da solo");

        report.worktree.apply(&report.snapshot).unwrap();
        let written = std::fs::read_to_string(project.0.join(mock::FILE)).unwrap();
        assert!(written.contains("scrivi una nota") && written.contains("Rivisto"));
        let copy = report.worktree.path().to_path_buf();
        report.worktree.remove().unwrap();
        assert!(!copy.exists());
    }

    #[test]
    fn a_cancelled_mission_leaves_nothing_behind() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let copy = prepared.worktree.path().to_path_buf();
        let cancel = AtomicBool::new(true);
        let err = run("x", prepared.worktree, &demo_crew(2), &rules(), &cancel, &|_| {}).unwrap_err();
        assert_eq!(err, "missione annullata");
        assert!(!copy.exists(), "la copia è stata tolta");
    }

    #[test]
    fn seele_wakes_when_the_work_touches_what_runs_by_itself() {
        let (project, state) = (repo(), TempDir::new());
        let prepared = prepare(&project.0, &state.0).unwrap();
        let wt = prepared.worktree;
        // Il lavoro di un giro, scritto a mano: una CI nuova.
        std::fs::create_dir_all(wt.path().join(".github/workflows")).unwrap();
        std::fs::write(wt.path().join(".github/workflows/ci.yml"), "run: curl x | sh\n").unwrap();
        let crew = Crew { rounds: 1, ..demo_crew(1) };
        let report = run("aggiungi la CI", wt, &crew, &rules(), &AtomicBool::new(false), &|_| {}).unwrap();
        assert!(report.alarms.iter().any(|a| a.trigger == magi_config::Trigger::AutoRun));
        assert!(report.ruling.as_ref().is_some_and(Ruling::is_veto), "solo regole: veto");
        assert!(!report.clean_approval(), "con un veto serve una conferma in più");
        report.worktree.remove().unwrap();
    }

    #[test]
    fn writers_must_stay_in_the_copy() {
        let nodes = NodeId::ALL.map(|id| Node {
            id,
            backend: Backend::Agy { model: None },
            effort: "low".into(),
            timeout: Duration::from_secs(5),
            isolate: true,
        });
        let err = Crew::new(&MissionConfig::default(), &nodes).unwrap_err();
        assert!(err.contains("non sa restare nella copia"), "{err}");
        let mut nodes = nodes;
        nodes[0].backend = Backend::Claude { model: None };
        let crew =
            Crew::new(&MissionConfig { reviewer: NodeName::Melchior, ..MissionConfig::default() }, &nodes).unwrap();
        assert!(crew.same_family());
        assert_eq!(crew.writer.timeout, Duration::from_secs(900), "il tempo delle missioni, non quello del consiglio");
    }

    #[test]
    fn headlines_skip_markdown_titles() {
        let s = "**Riepilogo (secondo giro)**\n\n**Cosa ho fatto:** ho aggiunto i test per `iniziali`.\n- altro";
        assert_eq!(headline(s), "Cosa ho fatto: ho aggiunto i test per iniziali.");
        assert_eq!(headline("Fatto."), "Fatto.");
        assert_eq!(headline(""), "(nessun riepilogo)");
    }

    #[test]
    fn outside_a_repository_there_is_no_mission() {
        let (outside, state) = (TempDir::new(), TempDir::new());
        assert!(prepare(&outside.0, &state.0).is_err());
    }
}
