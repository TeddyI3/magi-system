//! What magi remembers of a project: its missions, what the user decided on the way, the
//! problems that nobody has mended yet. It is read out of the archive when it is needed:
//! no other file to keep in step, nothing that runs meanwhile.
//!
//! A problem is open from the mission that met it until one that says to mend what that
//! mission found is applied, an audit no longer finds it, or the user sets it aside.
//! Somebody has written it, not proved it: whoever works from it still looks.

use crate::archive::{self, Archive, Entry};
use crate::base;
use crate::errand::quoted;
use crate::goal::Goal;
use crate::review::{Issue, Severity};
use crate::wire;
use magi_angels::Course;
use magi_text as text;
use std::collections::HashSet;
use std::path::Path;

/// What the models are told at most: a note, not the archive.
const NOTE_MISSIONS: usize = 6;
const NOTE_DECIDED: usize = 6;
const NOTE_LINE: usize = 220;
/// How many open problems whoever answers a question hears of.
pub const ASKED: usize = 24;

/// A problem that earlier missions met.
#[derive(Debug, Clone, PartialEq)]
pub struct Known {
    /// As the latest of them wrote it.
    pub issue: Issue,
    /// Those missions, the newest first.
    pub seen: Vec<String>,
    /// The user does not want it mended: it is not told as new, nor as open.
    pub aside: bool,
}

/// What is known of a project.
#[derive(Debug, Clone, Default)]
pub struct Register {
    /// Its missions, the newest first.
    pub missions: Vec<Entry>,
    /// What the user answered when a mission asked, the newest first.
    pub decided: Vec<String>,
    /// The problems still there, the most serious first; those set aside at the end.
    pub known: Vec<Known>,
    /// What the user is getting to in several missions.
    pub goal: Option<Goal>,
}

/// How to go on from where the last mission stopped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Onward {
    /// Where things stand, for the user.
    pub why: String,
    /// The line that goes on, if one does.
    pub line: Option<String>,
}

/// How a mission ended, as far as what comes after it is concerned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum End {
    /// It got to its end: what it made is in the project, or it was a report.
    Done,
    /// Its work is in the archive, not in the project.
    Kept,
    Discarded,
    /// Cancelled, failed, stopped, or cut short.
    Short,
}

impl End {
    pub(crate) fn of(outcome: &str) -> End {
        let starts = |words: &[&str]| words.iter().any(|w| outcome.starts_with(w));
        if starts(&["applied", "report", "ended without"]) {
            End::Done
        } else if starts(&["kept", "left when"]) {
            End::Kept
        } else if starts(&["discarded"]) {
            End::Discarded
        } else {
            End::Short
        }
    }
}

/// Does what a mission found hold for the project? What reviewers say of a work that never
/// got into it does not.
fn counts(e: &Entry) -> bool {
    match e.course {
        Some(Course::Create) => e.outcome.starts_with("applied"),
        // An old record does not say: an audit has no files to apply, and ends in a report.
        None => ["applied", "report"].iter().any(|w| e.outcome.starts_with(w)),
        Some(_) => End::of(&e.outcome) != End::Short,
    }
}

impl Known {
    /// The user does not want it mended, or wants it again. It is written in the records of
    /// the missions that met it.
    pub fn set_aside(&self, archive: &Archive, yes: bool) -> Result<(), String> {
        let it = |l: &String| wire::issue(l).is_some_and(|i| alike(&i, &self.issue));
        for id in &self.seen {
            archive.amend(id, |aside| aside.retain(|l| !it(l)))?;
        }
        match self.seen.first() {
            Some(latest) if yes => archive.amend(latest, |aside| aside.push(self.issue.wire())),
            _ => Ok(()),
        }
    }
}

impl Register {
    /// What the archive knows of the project at `root`.
    pub fn of(archive: &Archive, root: &Path) -> Register {
        let goal = Goal::load(archive, root);
        let root = root.display().to_string();
        let missions: Vec<Entry> = archive.list().into_iter().filter(|e| e.project == root).collect();
        let mut known: Vec<Known> = Vec::new();
        for e in missions.iter().rev() {
            let named = archive::named(&e.brief);
            if e.outcome.starts_with("applied") {
                known.retain(|k| k.aside || !k.seen.iter().any(|id| named.contains(id)));
            }
            for gone in e.gone.iter().filter_map(|l| wire::issue(l)) {
                known.retain(|k| k.aside || !alike(&k.issue, &gone));
            }
            if counts(e) {
                let open = match &e.open {
                    Some(lines) => lines.iter().filter_map(|l| wire::issue(l)).collect(),
                    None => archive.load(&e.id).map(|s| read_back(&s.report)).unwrap_or_default(),
                };
                open.into_iter().for_each(|issue| meet(&mut known, issue, &e.id));
            }
            for aside in e.aside.iter().filter_map(|l| wire::issue(l)) {
                known.iter_mut().filter(|k| alike(&k.issue, &aside)).for_each(|k| k.aside = true);
            }
        }
        known.sort_by_key(|k| (k.aside, k.issue.severity));
        let decided = missions.iter().flat_map(|e| e.decided.iter().cloned()).collect();
        Register { missions, decided, known, goal }
    }

    /// The problems still to be mended, the most serious first.
    pub fn open(&self) -> impl Iterator<Item = &Known> {
        self.known.iter().filter(|k| !k.aside)
    }

    pub fn is_empty(&self) -> bool {
        self.missions.is_empty() && self.goal.is_none()
    }

    /// The next step of the goal, if the user has one and it is not reached.
    pub fn next_step(&self, root: &Path) -> Option<Onward> {
        let goal = self.goal.as_ref()?;
        let i = goal.next(&goal.states(&self.missions))?;
        let why = format!("{} toward: {}", goal.place(i), text::one_line(&goal.text, 100));
        Some(Onward { why, line: Some(goal.line(root, i)) })
    }

    /// For whoever plans or answers: what was done here, what the user decided, and at most
    /// `open` of the problems still there. Empty when there is nothing to say.
    pub fn note(&self, open: usize) -> String {
        let mut out = Vec::new();
        let mut part = |title: &str, lines: Vec<String>| {
            if !lines.is_empty() {
                out.push(title.to_string());
                out.extend(lines.iter().map(|l| text::one_line(l, NOTE_LINE)));
            }
        };
        let told = |e: &Entry| {
            let stat = if e.stat.is_empty() { String::new() } else { format!(" · {}", e.stat) };
            format!("{} {}{stat}: {}", e.id, text::one_line(&e.outcome, 60), text::one_line(&e.brief, 120))
        };
        part("Missions here, the newest first:", self.missions.iter().take(NOTE_MISSIONS).map(told).collect());
        part("The user decided:", self.decided.iter().take(NOTE_DECIDED).cloned().collect());
        part("Problems still open:", self.open().take(open).map(|k| k.issue.wire()).collect());
        out.join("\n")
    }

    /// What going on means here: no model is asked, the archive knows. `None`: there is
    /// nothing to go on from.
    pub fn onward(&self, archive: &Archive, root: &Path) -> Option<Onward> {
        let Some(last) = self.missions.first() else { return self.next_step(root) };
        let (id, outcome) = (&last.id, text::one_line(&last.outcome, 160));
        let again = || Some(command(last.course, root, &last.brief));
        Some(match End::of(&last.outcome) {
            End::Short => Onward {
                why: format!("{id} did not get to its end ({outcome}): this asks for it again"),
                line: again(),
            },
            End::Discarded => {
                Onward { why: format!("you discarded what {id} made: this asks for it again"), line: again() }
            }
            End::Kept => {
                let patch = archive.dir().join(id).join(archive::PATCH);
                Onward {
                    why: format!("the work of {id} is not in the project ({outcome}): this brings it in"),
                    line: patch.is_file().then(|| format!("git apply {}", quoted(&patch))),
                }
            }
            End::Done if let Some(step) = self.next_step(root) => step,
            // The latest that left something: an audit, then a mission that mended half of it.
            End::Done => match self.missions.iter().find_map(|e| Some((e, self.left_by(&e.id)?))) {
                Some((e, n)) => Onward {
                    why: format!("{} left open: this mends them", crate::trial::problems(n)),
                    line: Some(command(Some(Course::Create), root, &format!("fix what {} found", e.id))),
                },
                None => Onward { why: format!("{id} got to its end ({outcome}) and nothing is left open"), line: None },
            },
        })
    }

    /// How many open problems the mission `id` met.
    fn left_by(&self, id: &String) -> Option<usize> {
        Some(self.open().filter(|k| k.seen.contains(id)).count()).filter(|n| *n > 0)
    }
}

/// The line that asks for a mission: `:audit the login`, `:base …` on magi itself.
pub fn command(course: Option<Course>, root: &Path, brief: &str) -> String {
    let word = match course {
        Some(Course::Test) => ":test",
        Some(Course::Audit) => ":audit",
        _ if base::is_magi(root) => ":base",
        _ => ":mission",
    };
    if brief == base::IMPROVE { word.to_string() } else { format!("{word} {brief}") }
}

/// A mission has met a problem: maybe one that is known.
fn meet(known: &mut Vec<Known>, issue: Issue, id: &str) {
    match known.iter_mut().find(|k| alike(&k.issue, &issue)) {
        Some(k) => {
            // A twin in the same report stays one, and the more serious of the two is told.
            if k.seen.first().is_none_or(|first| first != id) {
                k.seen.insert(0, id.to_string());
                k.issue = issue;
            } else if issue.severity < k.issue.severity {
                k.issue = issue;
            }
        }
        None => known.push(Known { issue, seen: vec![id.to_string()], aside: false }),
    }
}

/// The same problem in the words of two missions? The code has moved in between, so the
/// line says little: near lines take fewer words in common than far ones.
pub(crate) fn alike(a: &Issue, b: &Issue) -> bool {
    const EMPTY: [&str; 8] = ["without", "before", "after", "which", "these", "their", "there", "where"];
    let words = |s: &str| -> HashSet<String> {
        let all = s.to_lowercase();
        let all = all.split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 4 && !EMPTY.contains(w));
        all.map(String::from).collect()
    };
    if a.file != b.file {
        return false;
    }
    let (x, y) = (words(&a.problem), words(&b.problem));
    let common = x.intersection(&y).count();
    let near = matches!((a.line, b.line), (Some(x), Some(y)) if x.abs_diff(y) <= 3) && !a.file.is_empty();
    a.problem == b.problem || (near && common >= 2) || (common >= 3 && common * 5 >= x.len().min(y.len()) * 2)
}

/// The problems in the report of a mission that did not list them apart (before December
/// 24th 2026): what an audit or a test found, and nobody refuted.
fn read_back(report: &str) -> Vec<Issue> {
    archive::found(report).lines().filter_map(issue_told).collect()
}

/// An issue as the report tells it: `- **low** `a.py:3` the problem → the fix`.
fn issue_told(line: &str) -> Option<Issue> {
    let (level, rest) = line.strip_prefix("- **")?.split_once("** ")?;
    let severity = [Severity::High, Severity::Medium, Severity::Low].into_iter().find(|s| s.label() == level)?;
    wire::issue(&format!("{} {rest}", severity.letter()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;
    use serde_json::{Value, json};

    /// Missions written one after the other, the oldest first.
    fn archive(dir: &TempDir, missions: &[(&str, &str, Value)]) -> Archive {
        for (i, (id, brief, more)) in missions.iter().enumerate() {
            let folder = dir.0.join(id);
            std::fs::create_dir(&folder).unwrap();
            let mut meta =
                json!({"id": id, "brief": brief, "project": "/work/demo", "outcome": "report", "started": i + 1});
            let extra = more.as_object().unwrap();
            extra.iter().filter(|(k, _)| *k != "report").for_each(|(k, v)| meta[k] = v.clone());
            std::fs::write(folder.join("mission.json"), meta.to_string()).unwrap();
            std::fs::write(folder.join("report.md"), more["report"].as_str().unwrap_or("# x")).unwrap();
        }
        Archive::new(dir.0.clone())
    }

    fn of(a: &Archive) -> Register {
        Register::of(a, Path::new("/work/demo"))
    }

    fn open(r: &Register) -> Vec<String> {
        r.open().map(|k| format!("{} ({})", k.issue.place(), k.seen.join(" "))).collect()
    }

    const LINK: &str =
        "M store.py:59 touch(mode) follows symlinks and keeps permissive modes of existing files -> O_NOFOLLOW";
    const LINK_MOVED: &str =
        "M store.py:88 touch(mode) follows symlinks, leaves permissive modes on existing files -> open with O_NOFOLLOW";
    const RAW: &str =
        "L cli.py:122 _scan() passes the error to parser.error() without redact(), echoing invalid lines -> redact it";
    const VALUE: &str = "L cli.py:145 _print_runs() prints the value of a scan without redact() -> redact it";

    #[test]
    fn a_problem_met_twice_is_one_and_stays_open_until_it_is_mended() {
        let dir = TempDir::new();
        let audit = |open: &[&str]| json!({"course": "audit", "open": open});
        let a = archive(
            &dir,
            &[
                ("aud_261222", "audit it", audit(&[LINK, RAW])),
                ("aud_261223", "audit it", audit(&[VALUE, LINK_MOVED])),
                (
                    "dev_261223",
                    "add a menu",
                    json!({"course": "create", "outcome": "discarded", "open": ["H menu.py:1 it never starts"]}),
                ),
            ],
        );
        let r = of(&a);
        assert_eq!(
            open(&r),
            ["store.py:88 (aud_261223 aud_261222)", "cli.py:122 (aud_261222)", "cli.py:145 (aud_261223)"]
        );
        let note = r.note(ASKED);
        assert!(note.contains("Problems still open:\nM store.py:88 touch(mode)"), "{note}");
        assert!(!note.contains("never starts"), "a work that was discarded left nothing in the project");
        assert!(!r.note(0).contains("still open"));
        let brief = crate::Brief::plain("audit it").knowing(&r);
        assert!(!brief.before.open.is_empty() && brief.memory.starts_with("Missions here"), "{brief:?}");

        // Discarded: the last mission is asked again. Then what the latest audit left is mended.
        assert_eq!(r.onward(&a, Path::new("/work/demo")).unwrap().line.as_deref(), Some(":mission add a menu"));
        let dir = TempDir::new();
        let a = archive(
            &dir,
            &[
                ("aud_261222", "audit it", audit(&[LINK, RAW])),
                ("aud_261223", "audit it", audit(&[VALUE, LINK_MOVED])),
                (
                    "fix_261223",
                    "fix what aud_261223 found",
                    json!({"course": "create", "outcome": "applied", "open": []}),
                ),
            ],
        );
        let r = of(&a);
        assert_eq!(open(&r), ["cli.py:122 (aud_261222)"], "what both audits had met is mended for both");
        let on = r.onward(&a, Path::new("/work/demo")).unwrap();
        assert_eq!(
            (on.why.as_str(), on.line.as_deref()),
            ("1 problem left open: this mends them", Some(":mission fix what aud_261222 found"))
        );
    }

    #[test]
    fn what_is_gone_or_set_aside_is_not_open() {
        let dir = TempDir::new();
        let a = archive(
            &dir,
            &[
                ("aud_261222", "audit it", json!({"course": "audit", "open": [LINK, RAW], "aside": [RAW]})),
                ("aud_261223", "audit it", json!({"course": "audit", "open": [RAW], "gone": [LINK]})),
            ],
        );
        let r = of(&a);
        assert_eq!((r.open().count(), r.known.len()), (0, 1), "met again, it stays aside");
        let on = r.onward(&a, Path::new("/work/demo")).unwrap();
        assert!(on.line.is_none() && on.why.contains("nothing is left open"), "{on:?}");
        assert!(of(&archive(&TempDir::new(), &[])).is_empty());
    }

    #[test]
    fn the_user_sets_a_problem_aside_and_takes_it_back() {
        let dir = TempDir::new();
        let audit = |open: &[&str]| json!({"course": "audit", "open": open});
        let a = archive(&dir, &[("aud_261222", "x", audit(&[LINK, RAW])), ("aud_261223", "x", audit(&[LINK_MOVED]))]);
        of(&a).known[0].set_aside(&a, true).unwrap();
        let r = of(&a);
        assert_eq!((open(&r), r.known.len()), (vec!["cli.py:122 (aud_261222)".to_string()], 2));
        assert!(r.known[1].aside && r.missions[0].brief == "x", "the rest of the record is as it was");
        let before = crate::Brief::plain("audit it").knowing(&r).before;
        assert_eq!((before.open.len(), before.aside.len()), (1, 1));
        r.known[1].set_aside(&a, false).unwrap();
        assert_eq!(of(&a).open().count(), 2);
    }

    #[test]
    fn going_on_means_the_next_step_of_the_goal() {
        let (dir, root) = (TempDir::new(), Path::new("/work/demo"));
        let a = archive(&dir, &[]);
        let (text, steps) = crate::goal::listed("a site: 1. the page 2. test: the page with accents").unwrap();
        Goal { started: 1, ..Goal::new(&text, steps) }.save(&a, root).unwrap();
        let line = |a: &Archive| of(a).onward(a, root).unwrap().line;
        assert_eq!(line(&a).as_deref(), Some(":mission the page"), "even before any mission");
        let a =
            archive(&dir, &[("dev_261224", "the page, in blue", json!({"course": "create", "outcome": "discarded"}))]);
        assert_eq!(line(&a).as_deref(), Some(":mission the page, in blue"), "what the user added stays");
        let done =
            json!({"course": "create", "outcome": "applied", "started": 5, "open": ["L a.py:1 a problem left there"]});
        let a = archive(&dir, &[("dev_261224_2", "the page", done)]);
        let on = of(&a).onward(&a, root).unwrap();
        assert_eq!(
            (on.why.as_str(), on.line.as_deref()),
            ("step 2 of 2 toward: a site", Some(":test the page with accents"))
        );
        let brief = crate::Brief::plain("the page with accents").knowing(&of(&a));
        assert!(brief.task.contains("step 2 of 2 toward") && brief.memory.contains("a problem left there"));
        assert!(!crate::Brief::plain("something else").knowing(&of(&a)).task.contains("toward"));
    }

    #[test]
    fn a_mission_cut_short_or_kept_is_taken_up_again() {
        let line = |outcome: &str, course: &str| {
            let dir = TempDir::new();
            let a = archive(&dir, &[("dev_261222", "the login", json!({"course": course, "outcome": outcome}))]);
            std::fs::write(dir.0.join("dev_261222").join(archive::PATCH), "x").unwrap();
            of(&a).onward(&a, Path::new("/work/demo")).unwrap().line.unwrap()
        };
        assert_eq!(line("cancelled", "create"), ":mission the login");
        assert_eq!(line("stopped: request stopped by the model's safety filters", "audit"), ":audit the login");
        assert_eq!(line("no record: magi closed before the end", "test"), ":test the login");
        assert!(line("kept: the copy stays in /x", "create").starts_with("git apply /"));
        assert_eq!(
            command(None, Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap().parent().unwrap(), base::IMPROVE),
            ":base"
        );
    }

    #[test]
    fn earlier_reports_are_read_back() {
        let report = "# aud_261220 · x\n\n## Audit\n\n2 problems\n\n### Findings\n\n- **medium** `store.py:59` touch() follows \
                      symlinks → O_NOFOLLOW\n  - found by CASPER-3, confirmed by MELCHIOR-1\n- **low** `a b.md:2` x y\n\n### Refuted\n\n\
                      - **high** `no.py:1` z\n";
        let dir = TempDir::new();
        let a = archive(&dir, &[("aud_261220", "audit it", json!({"report": report}))]);
        let r = of(&a);
        assert_eq!(open(&r), ["store.py:59 (aud_261220)", "a b.md:2 (aud_261220)"]);
        assert_eq!(r.known[0].issue.fix, "O_NOFOLLOW");
    }
}
