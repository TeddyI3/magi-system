//! The archive: every mission stays readable once it is over, however it ended
//! (applied, kept, discarded, cancelled, failed), also after magi restarts.
//!
//! One folder a mission, named by its id: the kind's code and the local date,
//! `dev_261218`, then `dev_261218_2` for a second one of that kind on the same day.
//! Inside: `mission.json` (what the list shows), `report.md` (everything that
//! happened, readable without magi) and `diff.patch` (the work, if any). Folders 0700,
//! files 0600: the diff and the models' texts may hold what the project holds.

use crate::{Casting, Finding, Plan, Report, Review, Trial};
use magi_angels::Kind;
use magi_council::NodeId;
use magi_council::seele::{Alarm, Ruling};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const META: &str = "mission.json";
const REPORT: &str = "report.md";
const PATCH: &str = "diff.patch";

/// The local date of an id: `261218`.
pub fn date(at: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(at).format("%y%m%d").to_string()
}

fn stamp(at: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(at).format("%Y-%m-%d %H:%M:%S").to_string()
}

/// `dev_261218` or `dev_261218_2`: three lowercase letters, six digits, maybe a number.
/// Only such names are opened, so an id typed by the user never leaves the archive.
pub fn valid_id(id: &str) -> bool {
    let mut parts = id.split('_');
    let (Some(code), Some(day)) = (parts.next(), parts.next()) else { return false };
    let n = parts.next();
    parts.next().is_none()
        && code.len() == 3
        && code.chars().all(|c| c.is_ascii_lowercase())
        && day.len() == 6
        && day.chars().all(|c| c.is_ascii_digit())
        && n.is_none_or(|n| !n.is_empty() && n.len() <= 4 && n.chars().all(|c| c.is_ascii_digit()) && n != "0")
}

/// Everything that is written about a mission when it closes.
pub struct Record<'a> {
    pub id: &'a str,
    pub kind: Kind,
    pub brief: &'a str,
    pub project: &'a Path,
    pub started: SystemTime,
    pub took: Duration,
    /// How it ended, in words: "applied", "discarded", "failed: …".
    pub outcome: &'a str,
    pub casting: Option<&'a Casting>,
    /// One line an agent: who, where, on what, for how long.
    pub agents: &'a [String],
    pub findings: &'a [Finding],
    pub plan: Option<&'a Plan>,
    pub report: Option<&'a Report>,
    /// Every review with its round.
    pub reviews: &'a [(u8, NodeId, Review)],
    pub trial: Option<&'a Trial>,
    pub alarms: &'a [Alarm],
    pub ruling: Option<&'a Ruling>,
    /// What happened, and when.
    pub timeline: &'a [(SystemTime, String)],
}

/// A mission in the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Entry {
    pub id: String,
    pub brief: String,
    pub project: String,
    pub started: Option<SystemTime>,
    pub took: Option<Duration>,
    pub outcome: String,
    /// `2 files · +42 −0`, or empty without work.
    pub stat: String,
}

/// A mission read back from the archive.
pub struct Stored {
    pub entry: Entry,
    pub report: String,
    pub patch: Vec<u8>,
}

pub struct Archive {
    dir: PathBuf,
}

impl Archive {
    pub fn new(dir: PathBuf) -> Archive {
        Archive { dir }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Takes the first free id of this kind for the day of `at`, creating its folder:
    /// two magi at once never get the same one.
    pub fn reserve(&self, kind: Kind, at: SystemTime) -> Result<String, String> {
        private_dir(&self.dir, true).map_err(|e| format!("{}: {e}", self.dir.display()))?;
        let base = format!("{}_{}", kind.code(), date(at));
        for n in 1..10_000 {
            let id = if n == 1 { base.clone() } else { format!("{base}_{n}") };
            match private_dir(&self.dir.join(&id), false) {
                Ok(()) => return Ok(id),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(format!("{}: {e}", self.dir.join(&id).display())),
            }
        }
        Err(format!("no free id for {base}"))
    }

    /// Writes the record in its folder (reserved, or created now).
    pub fn write(&self, r: &Record) -> Result<PathBuf, String> {
        if !valid_id(r.id) {
            return Err(format!("not an archive id: {}", r.id));
        }
        let folder = self.dir.join(r.id);
        private_dir(&self.dir, true).and_then(|()| private_dir(&folder, true)).map_err(|e| e.to_string())?;
        let stat = r.report.map(Report::stat).unwrap_or_default();
        let meta = json!({
            "id": r.id,
            "kind": r.kind.code(),
            "brief": r.brief,
            "project": r.project.display().to_string(),
            "started": r.started.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            "seconds": r.took.as_secs(),
            "outcome": r.outcome,
            "stat": stat,
        });
        let patch = r.report.map(|rep| rep.snapshot.patch.clone()).unwrap_or_default();
        let write = |name: &str, bytes: &[u8]| private_file(&folder.join(name), bytes);
        write(META, serde_json::to_string_pretty(&meta).unwrap_or_default().as_bytes())
            .and_then(|()| write(REPORT, markdown(r).as_bytes()))
            .and_then(|()| if patch.is_empty() { Ok(()) } else { write(PATCH, &patch) })
            .map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(folder)
    }

    /// Every mission, the newest first.
    pub fn list(&self) -> Vec<Entry> {
        let Ok(dirs) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<Entry> = dirs
            .flatten()
            .filter_map(|d| d.file_name().to_str().map(String::from))
            .filter(|id| valid_id(id))
            .map(|id| self.entry(&id))
            .collect();
        out.sort_by(|a, b| b.started.cmp(&a.started).then_with(|| b.id.cmp(&a.id)));
        out
    }

    fn entry(&self, id: &str) -> Entry {
        let meta: Value = std::fs::read_to_string(self.dir.join(id).join(META))
            .ok()
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or(Value::Null);
        let text = |k: &str| meta[k].as_str().unwrap_or("").to_string();
        let started = meta["started"].as_u64().map(|s| UNIX_EPOCH + Duration::from_secs(s)).or_else(|| {
            // A folder reserved by a magi that closed before the end: its own time.
            std::fs::metadata(self.dir.join(id)).and_then(|m| m.modified()).ok()
        });
        let outcome = if meta.is_null() { "no record: magi closed before the end".into() } else { text("outcome") };
        let took = meta["seconds"].as_u64().map(Duration::from_secs);
        Entry {
            id: id.to_string(),
            brief: text("brief"),
            project: text("project"),
            started,
            took,
            outcome,
            stat: text("stat"),
        }
    }

    /// The mission with this id, if the archive has it.
    pub fn load(&self, id: &str) -> Option<Stored> {
        if !valid_id(id) || !self.dir.join(id).is_dir() {
            return None;
        }
        let folder = self.dir.join(id);
        Some(Stored {
            entry: self.entry(id),
            report: std::fs::read_to_string(folder.join(REPORT)).unwrap_or_default(),
            patch: std::fs::read(folder.join(PATCH)).unwrap_or_default(),
        })
    }
}

fn private_dir(path: &Path, existing_ok: bool) -> std::io::Result<()> {
    let mut b = std::fs::DirBuilder::new();
    b.recursive(existing_ok);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(path)
}

fn private_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    o.open(path)?.write_all(bytes)
}

fn clock(d: Duration) -> String {
    format!("{:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}

/// Quoted text: every line behind `> `.
fn quote(text: &str) -> String {
    text.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n")
}

/// The whole story of a mission, in Markdown.
pub fn markdown(r: &Record) -> String {
    let mut s = String::new();
    let _ = writeln!(s, "# {} · {}\n", r.id, r.kind.about());
    let _ = writeln!(s, "{}\n", quote(r.brief));
    let _ = writeln!(s, "| | |\n|---|---|");
    let _ = writeln!(s, "| project | `{}` |", r.project.display());
    let _ = writeln!(s, "| started | {} |", stamp(r.started));
    let _ = writeln!(s, "| took | {} |", clock(r.took));
    let _ = writeln!(s, "| outcome | {} |", r.outcome.replace('|', "/"));
    if let Some(rep) = r.report {
        let _ = writeln!(s, "| work | {} |", rep.stat());
    }

    if let Some(c) = r.casting {
        let _ = writeln!(s, "\n## Casting\n\nA {} request, archangels by {}.", c.size.label(), c.by);
        if !c.reason.is_empty() {
            let _ = writeln!(s, "{}", c.reason);
        }
        let _ = writeln!(s);
        for a in c.crew.all() {
            let _ = writeln!(s, "- {}: {} ({})", a.angel.name(), a.id().name(), a.node.backend.label());
        }
    }
    if !r.agents.is_empty() {
        let _ = writeln!(s, "\n## Agents\n");
        for a in r.agents {
            let _ = writeln!(s, "- {a}");
        }
    }
    if !r.findings.is_empty() {
        let _ = writeln!(s, "\n## Exploration");
        for f in r.findings {
            let _ = writeln!(s, "\n### URIEL of {} · {}\n\n{}", f.by.name(), f.focus, f.summary.trim());
            for file in &f.files {
                let _ = writeln!(s, "- `{file}`");
            }
            for note in &f.notes {
                let _ = writeln!(s, "- {note}");
            }
        }
    }
    if let Some(p) = r.plan {
        let _ = writeln!(s, "\n## Plan\n\n{}", p.approach.trim());
        for part in &p.parts {
            if p.parts.len() > 1 {
                let _ = writeln!(s, "\n### {}", part.title);
            }
            let _ = writeln!(s);
            for (i, step) in part.steps.iter().enumerate() {
                let _ = writeln!(s, "{}. {step}", i + 1);
            }
        }
        if !p.files.is_empty() {
            let _ = writeln!(s, "\nFiles: {}", p.files.iter().map(|f| format!("`{f}`")).collect::<Vec<_>>().join(", "));
        }
        for risk in &p.risks {
            let _ = writeln!(s, "- risk: {risk}");
        }
    }
    if let Some(rep) = r.report.filter(|rep| !rep.said.is_empty()) {
        let _ = writeln!(s, "\n## Work");
        for said in &rep.said {
            let _ = writeln!(s, "\n### {} · round {}\n\n{}", said.who(), said.round, said.text.trim());
        }
    }
    if let Some(t) = r.trial {
        let _ = writeln!(s, "\n## Tests\n\n{}: {}", t.label(), t.summary.trim());
        for f in &t.failures {
            let _ = writeln!(s, "- {f}");
        }
    }
    if !r.reviews.is_empty() {
        let _ = writeln!(s, "\n## Reviews");
        for (round, by, review) in r.reviews {
            let _ = writeln!(
                s,
                "\n### RAGUEL of {} · round {round} · {}\n\n{}",
                by.name(),
                review.verdict.label().to_lowercase(),
                review.summary.trim()
            );
            for i in &review.issues {
                let at = i.line.map(|l| format!(":{l}")).unwrap_or_default();
                let _ = writeln!(s, "- [{}] `{}{at}` {}", i.severity.label(), i.file, i.problem);
            }
        }
    }
    if let Some(rep) = r.report.filter(|rep| !rep.problems.is_empty()) {
        let _ = writeln!(s, "\n## Problems\n");
        for p in &rep.problems {
            let _ = writeln!(s, "- {p}");
        }
    }
    if !r.alarms.is_empty() || r.ruling.is_some() {
        let _ = writeln!(s, "\n## SEELE\n");
        for a in r.alarms {
            let _ = writeln!(s, "- alarm, {}: {}", a.trigger.label(), a.detail);
        }
        if let Some(ruling) = r.ruling {
            let _ = writeln!(s, "\n**{} {}**: {}", ruling.kanji(), ruling.label().to_lowercase(), ruling.reason());
        }
    }
    if let Some(rep) = r.report.filter(|rep| !rep.snapshot.files.is_empty()) {
        let _ = writeln!(s, "\n## Files\n");
        for f in &rep.snapshot.files {
            let n = |x: Option<u32>| x.map_or("bin".to_string(), |x| x.to_string());
            let _ = writeln!(s, "- {} `{}` +{} −{}", f.status, f.path, n(f.added), n(f.removed));
        }
        let _ = writeln!(s, "\nThe diff is in `{PATCH}`, next to this file.");
    }
    if !r.timeline.is_empty() {
        let _ = writeln!(s, "\n## Activity\n");
        for (at, line) in r.timeline {
            let time = chrono::DateTime::<chrono::Local>::from(*at).format("%H:%M:%S");
            let _ = writeln!(s, "- {time} {line}");
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A temporary folder that goes away at the end of the test.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-archive-test-{}", magi_text::ids::random_hex()));
            std::fs::create_dir(&p).unwrap();
            TempDir(p)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn record<'a>(id: &'a str, project: &'a Path, timeline: &'a [(SystemTime, String)]) -> Record<'a> {
        Record {
            id,
            kind: Kind::Dev,
            brief: "add a slugify function",
            project,
            started: SystemTime::now(),
            took: Duration::from_secs(75),
            outcome: "discarded",
            casting: None,
            agents: &[],
            findings: &[],
            plan: None,
            report: None,
            reviews: &[],
            trial: None,
            alarms: &[],
            ruling: None,
            timeline,
        }
    }

    #[test]
    fn ids_are_lowercase_kind_and_date() {
        for id in ["dev_261218", "rnd_261218_2", "trv_270101_12"] {
            assert!(valid_id(id), "{id}");
        }
        for id in ["DEV_261218", "dev_26121", "dev_261218_", "dev_261218_0", "r&d_261218", "../x", "dev_261218_2_3"] {
            assert!(!valid_id(id), "{id}");
        }
    }

    #[test]
    fn the_same_kind_on_the_same_day_gets_a_number() {
        let dir = TempDir::new();
        let a = Archive::new(dir.path().join("archive"));
        let now = SystemTime::now();
        let first = a.reserve(Kind::Dev, now).unwrap();
        assert_eq!(first, format!("dev_{}", date(now)));
        assert_eq!(a.reserve(Kind::Dev, now).unwrap(), format!("{first}_2"));
        assert_eq!(a.reserve(Kind::Fix, now).unwrap(), format!("fix_{}", date(now)));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(a.dir().join(&first)).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
    }

    #[test]
    fn a_mission_is_read_back_whole() {
        let dir = TempDir::new();
        let a = Archive::new(dir.path().join("archive"));
        let id = a.reserve(Kind::Dev, SystemTime::now()).unwrap();
        let timeline = [(SystemTime::now(), "copying the project at its last commit".to_string())];
        a.write(&record(&id, Path::new("/work/demo"), &timeline)).unwrap();
        let stored = a.load(&id).unwrap();
        assert_eq!(stored.entry.outcome, "discarded");
        assert_eq!(stored.entry.brief, "add a slugify function");
        assert!(stored.report.starts_with(&format!("# {id} · development")));
        assert!(stored.report.contains("> add a slugify function"));
        assert!(stored.report.contains("copying the project at its last commit"));
        assert!(stored.patch.is_empty());
        assert_eq!(a.list().first().map(|e| e.id.clone()), Some(id));
        assert!(a.load("../../etc").is_none());
    }

    #[test]
    fn a_reserved_folder_without_a_record_is_listed() {
        let dir = TempDir::new();
        let a = Archive::new(dir.path().join("archive"));
        let id = a.reserve(Kind::Res, SystemTime::now()).unwrap();
        let e = &a.list()[0];
        assert_eq!(e.id, id);
        assert!(e.outcome.starts_with("no record"));
        assert!(e.started.is_some());
    }
}
