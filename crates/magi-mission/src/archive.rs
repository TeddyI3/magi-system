//! The archive: every mission stays readable once it is over, however it ended
//! (applied, kept, discarded, cancelled, failed), also after magi restarts.
//!
//! One folder a mission, named by its id: the kind's code and the local date,
//! `dev_261218`, then `dev_261218_2` for a second one of that kind on the same day.
//! Inside: `mission.json` (what the list shows, and what [`crate::register`] remembers),
//! `report.md` (everything that happened, readable without magi) and `diff.patch` (the
//! work, if any). Next to the missions: `goals/` ([`crate::goal`]) and `misread.jsonl`
//! ([`crate::misread`]). Folders 0700, files 0600: the diff and the models' texts may hold
//! what the project holds.

pub use crate::record::Record;

use crate::needs::{How, Settled};
use crate::{Issue, Report};
use magi_angels::{Course, Kind};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const META: &str = "mission.json";
const REPORT: &str = "report.md";
pub(crate) const PATCH: &str = "diff.patch";

/// The local date of an id: `261218`.
pub fn date(at: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(at).format("%y%m%d").to_string()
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

/// A mission in the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Entry {
    pub id: String,
    pub brief: String,
    pub project: String,
    pub started: Option<SystemTime>,
    pub took: Option<Duration>,
    pub outcome: String,
    /// `2 files · +42 −0`, or empty without work.
    pub stat: String,
    /// What it was for. Records before December 24th 2026 do not say.
    pub course: Option<Course>,
    /// The problems it met and did not mend, as the agents write them; `None` when the
    /// record does not say.
    pub open: Option<Vec<String>>,
    /// Problems known before, that it no longer found.
    pub gone: Vec<String>,
    /// What the user answered on the way.
    pub decided: Vec<String>,
    /// Problems that the user does not want mended.
    pub aside: Vec<String>,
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
        let wire = |all: Vec<Issue>| all.iter().map(Issue::wire).collect::<Vec<_>>();
        let decided = |s: &&Settled| matches!(s.how, How::Decided(_));
        let meta = json!({
            "id": r.id,
            "kind": r.kind.code(),
            "brief": r.brief,
            "project": r.project.display().to_string(),
            "started": r.started.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            "seconds": r.took.as_secs(),
            "outcome": r.outcome,
            "stat": stat,
            "course": r.course.key(),
            "open": wire(r.report.map(Report::open).unwrap_or_default()),
            "gone": wire(r.report.map(Report::gone).unwrap_or_default()),
            "decided": r.settled.iter().filter(decided).map(Settled::line).collect::<Vec<_>>(),
        });
        let patch = r.report.map(|rep| rep.snapshot.patch.clone()).unwrap_or_default();
        let write = |name: &str, bytes: &[u8]| private_file(&folder.join(name), bytes);
        write(META, serde_json::to_string_pretty(&meta).unwrap_or_default().as_bytes())
            .and_then(|()| write(REPORT, r.whole().as_bytes()))
            .and_then(|()| if patch.is_empty() { Ok(()) } else { write(PATCH, &patch) })
            .map_err(|e| format!("{}: {e}", folder.display()))?;
        Ok(folder)
    }

    /// Writes a small file next to the missions: a goal, what the user said of a request.
    pub(crate) fn keep(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
        let folder = path.parent().unwrap_or(&self.dir);
        private_dir(&self.dir, true)
            .and_then(|()| private_dir(folder, true))
            .and_then(|()| private_file(path, bytes))
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Changes what the user set aside of what the mission `id` met.
    pub(crate) fn amend(&self, id: &str, change: impl FnOnce(&mut Vec<String>)) -> Result<(), String> {
        let path = self.dir.join(id).join(META);
        let read = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut meta: Value = serde_json::from_str(&read).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut aside = self.entry(id).aside;
        change(&mut aside);
        meta["aside"] = json!(aside);
        self.keep(&path, serde_json::to_string_pretty(&meta).unwrap_or_default().as_bytes())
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
        let lines = |k: &str| {
            let all = meta[k].as_array()?;
            Some(all.iter().filter_map(|l| l.as_str().map(String::from)).collect::<Vec<_>>())
        };
        Entry {
            id: id.to_string(),
            brief: text("brief"),
            project: text("project"),
            started,
            took,
            outcome,
            stat: text("stat"),
            course: Course::from_key(&text("course")),
            open: lines("open"),
            gone: lines("gone").unwrap_or_default(),
            decided: lines("decided").unwrap_or_default(),
            aside: lines("aside").unwrap_or_default(),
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

/// The missions that a request names: `fix what sec_261222 found`.
pub(crate) fn named(request: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for word in request.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).filter(|w| valid_id(w)) {
        if !out.iter().any(|w| w == word) {
            out.push(word.to_string());
        }
    }
    out
}

/// What a mission found, out of its report: what whoever goes on from there needs.
pub(crate) fn found(report: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    for part in report.split("\n## ").skip(1) {
        let title = part.lines().next().unwrap_or_default();
        if ["Audit", "Tests", "Reviews"].contains(&title) {
            // What was refuted, is gone, or was only looked at, is not to be fixed.
            const OVER: [&str; 5] =
                ["\n### Refuted", "\n### Gone", "\n### Set aside", "\n### Not looked at", "\n### Examined"];
            let end = OVER.iter().filter_map(|t| part.find(t)).min();
            out.push(part[..end.unwrap_or(part.len())].trim_end());
        }
    }
    out.join("\n\n")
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_can_name_what_an_earlier_mission_found() {
        assert_eq!(
            named("fix what sec_261222 found, then sec_261222 and dev_261218_2."),
            ["sec_261222", "dev_261218_2"]
        );
        assert!(named("rename my_function_2 in dev_tools").is_empty());
        let report = "# sec_261222 · security\n\n## Audit\n\n2 problems\n\n### Findings\n\n- **high** `a.py:3` x\n\n\
                      ### Refuted\n\n- y\n\n### Examined\n\n- z\n\n## Activity\n\n- 10:00:00 w\n";
        assert_eq!(found(report), "Audit\n\n2 problems\n\n### Findings\n\n- **high** `a.py:3` x");
    }
    use crate::Tokens;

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
            course: Course::Create,
            brief: "add a slugify function",
            project,
            started: SystemTime::now(),
            took: Duration::from_secs(75),
            outcome: "discarded",
            casting: None,
            agents: &[],
            tokens: Tokens::default(),
            findings: &[],
            settled: &[],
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
        assert_eq!((stored.entry.course, stored.entry.open), (Some(Course::Create), Some(Vec::new())));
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
