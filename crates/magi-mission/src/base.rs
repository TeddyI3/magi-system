//! Base Development on magi itself: `:base <request>` works on magi's own source from any
//! folder; `:base` alone starts from what went wrong in the missions of the archive, so
//! that magi gets better from its own mistakes.
//!
//! It is a mission like the others: in a copy, tested, reviewed, and nothing changes until
//! the user applies it. The magi that runs is the installed one: a change is in force only
//! once the user installs it, and one that touches the rules that guard the user always
//! wakes SEELE (`own_rules`).

use crate::archive::{self, Archive, Stored};
use crate::guide::Brief;
use crate::misread::{self, Misread};
use magi_text as text;
use magi_text::fence::Fence;
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

/// What is asked when the user asks for nothing in particular.
pub const IMPROVE: &str = "Improve magi from what went wrong in its missions";
/// Where this magi was built from.
const BUILT_FROM: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");
/// Kinds of trouble told at most, the most frequent first.
const FACTS: usize = 25;
const FACT: usize = 160;
/// The user's own words about a request that was misread.
const SAID: usize = 500;

/// Is this folder the source of magi?
pub fn is_magi(root: &Path) -> bool {
    ["crates/magi-mission/src/base.rs", "crates/magi-council/src/seele/mod.rs"].iter().all(|f| root.join(f).is_file())
}

/// Magi's source: the project of `cwd` if it is magi, else where this magi was built.
pub fn source(cwd: &Path) -> Option<PathBuf> {
    let here = magi_git::toplevel(cwd).filter(|r| is_magi(r));
    here.or_else(|| Path::new(BUILT_FROM).canonicalize().ok().filter(|r| is_magi(r)))
}

/// Why `:base` cannot start.
pub const NO_SOURCE: &str = "magi's source is not where it was built from: go to its folder first";
pub const NO_LESSONS: &str = "nothing went wrong in the archived missions: say what to improve, :base <request>";

/// One kind of trouble, and the missions that met it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lesson {
    pub what: String,
    pub missions: Vec<String>,
}

impl Lesson {
    /// `2x the tests could not run (dev_261221, dev_261222)`: as the models read it.
    pub fn line(&self) -> String {
        format!("{}x {} ({})", self.missions.len(), self.what, self.missions.join(", "))
    }
}

/// What went wrong in the archived missions, the most frequent first; of what came up as
/// often, what the user said of it (`:missed`) before the rest. Otherwise only magi's own
/// words, cut at the first sentence: the requests and the projects of the user stay out,
/// because this text goes to the models.
pub fn lessons(archive: &Archive) -> Vec<Lesson> {
    let of = |m: &Misread| {
        let at = UNIX_EPOCH + Duration::from_secs(m.at);
        m.mission.clone().unwrap_or_else(|| format!("a request of {}", archive::date(at)))
    };
    let misread = misread::all(archive);
    let mut out: Vec<Lesson> =
        misread.iter().map(|m| Lesson { what: clean(&m.told(), SAID), missions: vec![of(m)] }).collect();
    for entry in archive.list() {
        let Some(stored) = archive.load(&entry.id) else { continue };
        for what in troubles(&stored) {
            match out.iter_mut().find(|l| l.what == what) {
                Some(l) if l.missions.contains(&entry.id) => {}
                Some(l) => l.missions.push(entry.id.clone()),
                None => out.push(Lesson { what, missions: vec![entry.id.clone()] }),
            }
        }
    }
    out.sort_by_key(|l| std::cmp::Reverse(l.missions.len()));
    out.truncate(FACTS);
    out
}

fn troubles(s: &Stored) -> Vec<String> {
    let outcome = s.entry.outcome.as_str();
    // `stopped`: a provider refused the job.
    let ends = ["failed", "no record", "stopped"].iter().any(|w| outcome.starts_with(w));
    let bad = ends || outcome.contains("not complete");
    let told = s.report.split("\n## ").find(|p| p.starts_with("What went wrong on the way")).unwrap_or_default();
    let lines = told.lines().filter_map(|l| l.strip_prefix("- "));
    bad.then_some(outcome).into_iter().chain(lines).map(fact).filter(|f| !f.is_empty()).collect()
}

/// The first sentence of what magi wrote.
fn fact(line: &str) -> String {
    clean(line.split(". ").next().unwrap_or_default().trim_end_matches('.'), FACT)
}

/// Without secrets and without the name of the home folder.
fn clean(line: &str, max: usize) -> String {
    let clean = magi_router::redact(line).0;
    let clean = match std::env::var("HOME") {
        Ok(home) if home.len() > 1 => clean.replace(&home, "~"),
        _ => clean,
    };
    text::one_line(&clean, max)
}

impl Brief {
    /// A request about magi itself, with what the archive knows: everything that went wrong
    /// for [`IMPROVE`], else only the missions it names. `None`: there is nothing to learn from.
    pub fn learning(mut self, archive: Option<&Archive>) -> Option<Brief> {
        let all = self.said == IMPROVE;
        let named = archive::named(&self.said);
        let mut known = archive.map(lessons).unwrap_or_default();
        known.retain(|l| all || l.missions.iter().any(|m| named.contains(m)));
        if known.is_empty() {
            return (!all).then_some(self);
        }
        let list: Vec<String> = known.iter().map(Lesson::line).collect();
        let list = Fence::new().wrap("troubles", &list.join("\n"));
        if all {
            self.task.push_str(
                "\n\nThis project is magi, the program you are working for. Below is what went wrong in its missions \
                 (how many times, what, which missions; the six digits of an id are its date). Choose ONE cause that \
                 is in magi's code, prompts or messages and is worth the most: one that comes back counts more. Limits \
                 of a plan, missing programs and wrong settings of the user are not magi's faults. Check in the code \
                 that it has not been solved since. Then correct it at its root, as small as it can be, with a test \
                 that fails without the correction. Do not weaken any check, cage, veto or question to the user to \
                 make a trouble disappear. If nothing is worth a change, change nothing and say why.",
            );
            self.short.push_str(" (one cause, found in the list of its troubles, corrected with a test)");
        }
        self.task.push_str(&format!("\n\nWhat went wrong, as magi recorded it:\n{list}"));
        Some(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    struct TempDir(PathBuf);

    impl TempDir {
        fn new() -> TempDir {
            let p = std::env::temp_dir().join(format!("magi-base-test-{}", text::ids::random_hex()));
            fs::create_dir(&p).unwrap();
            TempDir(p)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn archived(dir: &Path, id: &str, outcome: &str, report: &str) {
        fs::create_dir(dir.join(id)).unwrap();
        let meta = serde_json::json!({"id": id, "brief": "my private trip", "outcome": outcome, "started": 1});
        fs::write(dir.join(id).join("mission.json"), meta.to_string()).unwrap();
        fs::write(dir.join(id).join("report.md"), report).unwrap();
    }

    #[test]
    fn the_archive_teaches_what_comes_back_and_nothing_of_the_user() {
        let dir = TempDir::new();
        let same = "failed: MICHAEL of MELCHIOR-1 did not change any file. I looked at the Lisbon trip";
        archived(&dir.0, "pln_261220", same, "# x");
        archived(&dir.0, "pln_261220_2", same, "# x");
        let report = "# x\n\n## What went wrong on the way\n\n- the tests could not run. pytest is missing\n\n## Activity\n\n- y\n";
        archived(&dir.0, "dev_261221", "applied", report);
        archived(&dir.0, "dev_261222", "discarded", "# x");
        archived(&dir.0, "aud_261222", "stopped: CODEX declined the job. It was about Lisbon", "# x");
        let archive = Archive::new(dir.0.clone());
        let l = lessons(&archive);
        assert_eq!(l.len(), 3, "{l:?}");
        assert!(l.iter().any(|l| l.what == "stopped: CODEX declined the job"), "a refusal counts too: {l:?}");
        assert_eq!(
            (l[0].what.as_str(), l[0].missions.len()),
            ("failed: MICHAEL of MELCHIOR-1 did not change any file", 2)
        );
        assert!(l.iter().any(|l| l.what == "the tests could not run"));
        let said =
            Misread::new(Some("dev_261222".into()), "create · dev · medium", "I wanted to run it. Not to change it");
        misread::note(&archive, &said).unwrap();
        misread::note(&archive, &Misread { at: 1_766_534_400, ..Misread::new(None, "a question", "") }).unwrap();
        let l = lessons(&archive);
        assert_eq!((l.len(), l[0].missions.len()), (5, 2), "what comes back is still first");
        assert!(
            l[1].line().contains("a request of 251224") && l[2].line().ends_with("Not to change it (dev_261222)"),
            "{l:?}"
        );

        let b = Brief::plain(IMPROVE).learning(Some(&archive)).unwrap();
        assert!(b.task.contains("2x failed: MICHAEL") && b.task.contains("dev_261221"), "{}", b.task);
        assert!(!b.task.contains("Lisbon") && !b.task.contains("private trip"), "{}", b.task);
        let one = Brief::plain("why did dev_261221 stop?").learning(Some(&archive)).unwrap();
        assert!(one.task.contains("the tests could not run") && !one.task.contains("MICHAEL"), "{}", one.task);
        assert_eq!(Brief::plain("add x").learning(Some(&archive)).unwrap(), Brief::plain("add x"));
    }

    #[test]
    fn with_nothing_to_learn_only_a_request_starts() {
        assert!(Brief::plain(IMPROVE).learning(None).is_none());
        assert!(Brief::plain("add x").learning(None).is_some());
    }

    #[test]
    fn magi_knows_its_own_source() {
        let root = Path::new(BUILT_FROM).canonicalize().unwrap();
        assert!(is_magi(&root) && !is_magi(&std::env::temp_dir()));
        assert_eq!(source(&std::env::temp_dir()), Some(root));
    }
}
