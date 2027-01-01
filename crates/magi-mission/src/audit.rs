//! A security audit. The Raguels examine the project side by side, each its own share;
//! then every finding is checked against the code by an auditor who did not write it.
//! A finding that is refuted is kept apart with the reason, not hidden: the user decides.
//! An area that nobody examined is told as such, never as an area without problems. What
//! earlier missions had found is told apart from what is new ([`crate::past`]).

use crate::past::{self, Before, Now, Past, Word};
use crate::review::{self, Issue, Severity};
use crate::wire;
use magi_angels::Agent;
use magi_council::NodeId;
use magi_text as text;
use serde_json::{Value, json};
use std::collections::HashSet;

const MAX_ISSUES: usize = 20;

/// The whole surface of a project, in three shares.
const AREAS: [(&str, &str); 3] = [
    (
        "input and injection",
        "what comes from outside and where it ends up: injection (SQL, shell, paths, templates, HTML), unsafe parsing \
         and deserialization, requests to addresses chosen by others, missing validation and limits",
    ),
    (
        "access and secrets",
        "who can do what: authentication, sessions, authorization on every entry point, privileges, cryptography, \
         secrets in code, configuration or logs",
    ),
    (
        "setup and surroundings",
        "what the code relies on: dependencies and their versions, configuration and defaults, CI and install scripts, \
         file permissions, network exposure, races on files",
    ),
];

/// What each of `n` auditors examines, as a name and in words. With fewer than three the
/// last one takes what is left.
pub(crate) fn shares(n: usize) -> Vec<(String, String)> {
    let n = n.clamp(1, AREAS.len());
    let join = |areas: &[(&str, &str)]| {
        let names: Vec<&str> = areas.iter().map(|a| a.0).collect();
        let what: Vec<&str> = areas.iter().map(|a| a.1).collect();
        (names.join(", "), what.join("; "))
    };
    (0..n).map(|i| if i + 1 == n { join(&AREAS[i..]) } else { join(&AREAS[i..=i]) }).collect()
}

/// What another auditor says of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    Confirmed,
    Refuted,
    /// It looked, and could not tell.
    Unsure,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Confirmed => "confirmed",
            Verdict::Refuted => "refuted",
            Verdict::Unsure => "not proven",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Check {
    pub by: NodeId,
    pub verdict: Verdict,
    pub note: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub issue: Issue,
    pub by: NodeId,
    /// `None` when nobody else looked at it.
    pub check: Option<Check>,
}

impl Found {
    pub fn refuted(&self) -> bool {
        self.check.as_ref().is_some_and(|c| c.verdict == Verdict::Refuted)
    }

    /// The same problem, found again: the more serious of the two is told, and the words of
    /// the other stay in the note. If they were two after all, neither is lost.
    fn absorb(&mut self, mut other: Found) {
        if other.issue.severity < self.issue.severity {
            std::mem::swap(self, &mut other);
        }
        if self.issue.fix.is_empty() {
            self.issue.fix = other.issue.fix;
        }
        let words = other.issue.problem;
        if self.by != other.by {
            // Who finds it by itself confirms it.
            let note = format!("found it too: {words}");
            self.check = Some(Check { by: other.by, verdict: Verdict::Confirmed, note });
        } else if let Some(mut c) = self.check.take().or(other.check) {
            let link = if c.note.is_empty() { "" } else { "; " };
            c.note.push_str(&format!("{link}also: {words}"));
            self.check = Some(c);
        }
    }
}

/// How much of its share an auditor went through.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extent {
    Whole,
    Part,
    /// It gave a report and did not look: a model may decline the job in so many words.
    Nothing,
}

impl Extent {
    pub fn label(self) -> &'static str {
        match self {
            Extent::Whole => "examined",
            Extent::Part => "examined in part",
            Extent::Nothing => "not examined",
        }
    }

    /// What an auditor says of its own work, `examined`, against the words of its report:
    /// with no finding to show for it, the words that say it did not look win.
    fn read(examined: &str, covered: &str, found: usize) -> Extent {
        const NOTHING: [&str; 7] = [
            "no files examined",
            "no files were",
            "no source inspected",
            "no source examined",
            "nothing examined",
            "nothing was examined",
            "discovery excluded",
        ];
        const NOT_ALL: [&str; 5] =
            ["unable to perform", "cannot perform", "can't perform", "could not examine", "did not examine"];
        let covered = covered.to_lowercase();
        let says = |words: &[&str]| words.iter().any(|w| covered.contains(w));
        match examined {
            _ if found == 0 && says(&NOTHING) => Extent::Nothing,
            "none" if found == 0 => Extent::Nothing,
            "all" if !says(&NOT_ALL) => Extent::Whole,
            _ => Extent::Part,
        }
    }
}

/// What one auditor brings back.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub by: NodeId,
    /// The name of its share.
    pub area: String,
    pub extent: Extent,
    /// What it examined and what it left out, in its words.
    pub covered: String,
    pub issues: Vec<Issue>,
    /// What it says of the problems that were known.
    pub known: Vec<Word>,
}

/// What a checker gets: the findings of others to check, numbered from 1, and after them
/// its own in the same files. One of those may be the same problem in other words, and then
/// it needs no second look.
pub(crate) struct Duty {
    pub checker: Agent,
    pub check: Vec<usize>,
    pub own: Vec<usize>,
}

impl Duty {
    fn at(&self, number: usize) -> Option<usize> {
        self.check.iter().chain(&self.own).nth(number.checked_sub(1)?).copied()
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Audit {
    pub reports: Vec<Report>,
    /// The areas whose auditor gave no report at all.
    pub missing: Vec<String>,
    /// Every new finding once: most serious first, the refuted ones at the end.
    pub found: Vec<Found>,
    /// What became of the problems that were known.
    pub past: Vec<Past>,
}

impl Audit {
    /// Puts the reports together. The same thing found by two auditors is one finding,
    /// already confirmed; what one auditor lists as two problems stays two; what was known
    /// `before` is no finding.
    pub fn gather(reports: Vec<Report>, missing: Vec<String>, before: &Before) -> Audit {
        let mut found: Vec<Found> = Vec::new();
        let mut past = past::settle(&before.open, reports.iter().flat_map(|r| r.known.iter().map(|w| (r.by, w))));
        for r in &reports {
            for issue in &r.issues {
                if past::known(&mut past, &before.aside, issue, r.by) {
                    continue;
                }
                let new = Found { issue: issue.clone(), by: r.by, check: None };
                let apart = |f: &Found| f.by == r.by || f.check.as_ref().is_some_and(|c| c.by == r.by);
                match found.iter_mut().find(|f| !apart(f) && same(&f.issue, issue)) {
                    Some(f) => f.absorb(new),
                    None => found.push(new),
                }
            }
        }
        past.sort_by_key(|p| (p.now != Now::Still, p.issue.severity));
        let mut a = Audit { reports, missing, found, past };
        a.sort();
        a
    }

    fn sort(&mut self) {
        self.found.sort_by_key(|f| (f.refuted(), f.issue.severity));
    }

    /// Who checks what: each auditor the findings of another, of a different family if
    /// there is one. Empty when there is nobody else.
    pub(crate) fn duties(&self, auditors: &[Agent]) -> Vec<Duty> {
        let nothing = |a: &Agent| Duty { checker: a.clone(), check: Vec::new(), own: Vec::new() };
        let mut out: Vec<Duty> = auditors.iter().map(nothing).collect();
        for (i, f) in self.found.iter().enumerate().filter(|(_, f)| f.check.is_none()) {
            let family = auditors.iter().find(|a| a.id() == f.by).map(|a| a.node.backend.family());
            let checker = out
                .iter_mut()
                .filter(|d| d.checker.id() != f.by)
                .min_by_key(|d| (Some(d.checker.node.backend.family()) == family, d.check.len()));
            if let Some(d) = checker {
                d.check.push(i);
            }
        }
        out.retain(|d| !d.check.is_empty());
        out.iter_mut().for_each(|d| d.own = self.own(d));
        out
    }

    fn own(&self, d: &Duty) -> Vec<usize> {
        let by = d.checker.id();
        let own = |f: &Found| f.by == by || f.check.as_ref().is_some_and(|c| c.by == by);
        let near =
            |f: &Found| !f.issue.file.is_empty() && d.check.iter().any(|i| self.found[*i].issue.file == f.issue.file);
        self.found.iter().enumerate().filter(|(_, f)| own(f) && near(f)).map(|(i, _)| i).collect()
    }

    /// The findings of a duty as the checker reads them, one a line: to check, its own.
    pub(crate) fn told(&self, d: &Duty) -> (String, String) {
        let list = |of: &[usize], first: usize| {
            let line = |(n, i): (usize, &usize)| format!("{} {}", n + first, self.found[*i].issue.wire());
            of.iter().enumerate().map(line).collect::<Vec<_>>().join("\n")
        };
        (list(&d.check, 1), list(&d.own, d.check.len() + 1))
    }

    /// Writes down what the checkers answered. What two of them found becomes one.
    pub(crate) fn settle(&mut self, said: &[(Duty, Vec<Answer>)]) {
        let mut twins = Vec::new();
        for (duty, answers) in said {
            for a in answers {
                let Some(&i) = duty.check.get(a.number.wrapping_sub(1)) else { continue };
                let twin = a.same.and_then(|n| duty.at(n)).filter(|j| *j != i);
                // The same as another one to check: what it says of that one holds for both.
                let other = a.same.filter(|n| *n <= duty.check.len());
                let a = other.and_then(|n| answers.iter().find(|x| x.same.is_none() && x.number == n)).unwrap_or(a);
                let f = &mut self.found[i];
                f.issue.severity = a.severity.unwrap_or(f.issue.severity);
                f.check = Some(Check { by: duty.checker.id(), verdict: a.verdict, note: a.note.clone() });
                twins.extend(twin.map(|j| (i, j)));
            }
        }
        let mut gone = HashSet::new();
        for (i, j) in twins {
            let sure = |c: &Check| c.verdict == Verdict::Confirmed;
            let stays = |n: usize| !gone.contains(&n) && self.found[n].check.as_ref().is_none_or(sure);
            if stays(i) && stays(j) && self.found[i].issue.file == self.found[j].issue.file {
                let other = self.found[j].clone();
                self.found[i].absorb(other);
                gone.insert(j);
            }
        }
        let mut n = 0..;
        self.found.retain(|_| n.next().is_some_and(|n| !gone.contains(&n)));
        self.sort();
    }

    /// The findings nobody refuted.
    pub fn standing(&self) -> impl Iterator<Item = &Found> {
        self.found.iter().filter(|f| !f.refuted())
    }

    /// Everything it saw that is to be mended: what is new, and what was known and is still
    /// there. What nobody looked at again is left to the audits that saw it: who mends what
    /// this one found has not mended that.
    pub fn open(&self) -> impl Iterator<Item = &Issue> {
        let still = self.past.iter().filter(|p| p.now == Now::Still);
        self.standing().map(|f| &f.issue).chain(still.map(|p| &p.issue))
    }

    /// What was known, and nobody finds any more.
    pub fn gone(&self) -> impl Iterator<Item = &Issue> {
        self.past.iter().filter(|p| p.now == Now::Gone).map(|p| &p.issue)
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.standing().filter(|f| f.issue.severity == severity).count()
    }

    /// The areas nobody went through, or only in part.
    pub fn areas(&self, extent: Extent) -> Vec<&str> {
        let told = self.reports.iter().filter(|r| r.extent == extent).map(|r| r.area.as_str());
        let missing = self.missing.iter().filter(|_| extent == Extent::Nothing).map(String::as_str);
        told.chain(missing).collect()
    }

    /// Everything was examined: only then no finding means no problem was seen.
    pub fn whole(&self) -> bool {
        self.areas(Extent::Nothing).is_empty() && self.areas(Extent::Part).is_empty()
    }

    /// `3 problems: 1 high, 2 low · 2 confirmed · 1 refuted · not examined: access and secrets`;
    /// where something was known, `2 low new problems · known before: 5 still there, 1 gone`.
    pub fn headline(&self) -> String {
        let found: Vec<&Issue> = self.standing().map(|f| &f.issue).collect();
        let looked = self.reports.iter().any(|r| r.extent != Extent::Nothing);
        let mut s = match found.is_empty() {
            true if !looked && !self.reports.is_empty() => return "nothing was examined".into(),
            true if self.past.is_empty() => "nothing found".to_string(),
            true => "nothing new found".to_string(),
            false => review::tally_of(if self.past.is_empty() { "problem" } else { "new problem" }, found),
        };
        for verdict in [Verdict::Confirmed, Verdict::Unsure, Verdict::Refuted] {
            let n = self.found.iter().filter(|f| f.check.as_ref().is_some_and(|c| c.verdict == verdict)).count();
            if n > 0 {
                s.push_str(&format!(" · {n} {}", verdict.label()));
            }
        }
        let known = past::tally(&self.past);
        if !known.is_empty() {
            s.push_str(&format!(" · {known}"));
        }
        for extent in [Extent::Nothing, Extent::Part] {
            let areas = self.areas(extent);
            if !areas.is_empty() {
                s.push_str(&format!(" · {}: {}", extent.label(), areas.join(", ")));
            }
        }
        s
    }
}

/// The same problem in the same place, in other words?
fn same(a: &Issue, b: &Issue) -> bool {
    let words = |s: &str| -> HashSet<String> {
        s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| w.len() > 4).map(String::from).collect()
    };
    let near = match (a.line, b.line) {
        (Some(x), Some(y)) => x.abs_diff(y) <= 3,
        (x, y) => x == y,
    };
    !a.file.is_empty() && a.file == b.file && near && words(&a.problem).intersection(&words(&b.problem)).count() >= 2
}

/// `known`: there are problems to look at again.
pub(crate) fn schema(known: bool) -> Value {
    let mut s = json!({
        "type": "object",
        "properties": {
            "examined": {"type": "string", "enum": ["all", "part", "none"]},
            "covered": {"type": "string"},
            "issues": {"type": "array", "items": {"type": "string"}}
        },
        "required": ["examined", "covered", "issues"],
        "additionalProperties": false
    });
    if known {
        s["properties"]["known"] = json!({"type": "array", "items": {"type": "string"}});
        s["required"] = json!(["examined", "covered", "known", "issues"]);
    }
    s
}

/// Reads what an auditor found. Without `issues` it is an error: silence is not "nothing found".
pub(crate) fn parse(raw: &str, by: NodeId, area: &str) -> Result<Report, String> {
    let json = text::json_object(raw).ok_or("the auditor did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid auditor JSON: {e}"))?;
    if !v["issues"].is_array() {
        return Err("the auditor did not say what it found".into());
    }
    let covered = text::one_line(v["covered"].as_str().unwrap_or(""), 500);
    let issues = review::issues(&v["issues"], MAX_ISSUES);
    let known = past::words(&v["known"]);
    let extent = Extent::read(v["examined"].as_str().unwrap_or(""), &covered, issues.len() + known.len());
    Ok(Report { by, area: area.to_string(), extent, covered, issues, known })
}

pub(crate) fn check_schema() -> Value {
    json!({
        "type": "object",
        "properties": {"checks": {"type": "array", "items": {"type": "string"}}},
        "required": ["checks"],
        "additionalProperties": false
    })
}

/// A checker's answer on one finding.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Answer {
    pub number: usize,
    pub verdict: Verdict,
    pub severity: Option<Severity>,
    pub note: String,
    /// The number of another finding that is the same problem.
    pub same: Option<usize>,
}

/// Reads `2 refuted: the value is escaped at src/x.rs:12`, `3 confirmed L: only an admin`,
/// `4 same as 9`.
fn answer(record: &str) -> Option<Answer> {
    let (number, word, rest) = wire::numbered(record)?;
    if word == "same" {
        let same = rest.split(|c: char| !c.is_ascii_digit()).find_map(|n| n.parse().ok())?;
        let note = String::new();
        return Some(Answer { number, verdict: Verdict::Confirmed, severity: None, note, same: Some(same) });
    }
    let verdict = match word.as_str() {
        w if w.starts_with("confirm") => Verdict::Confirmed,
        w if w.starts_with("refut") => Verdict::Refuted,
        w if w.starts_with("unsure") || w.starts_with("unclear") || w == "not" => Verdict::Unsure,
        _ => return None,
    };
    let rest = rest.trim_start_matches([' ', ':', ',', '-', '—', '(']);
    let (first, after) = rest.split_once([' ', ':', ')']).unwrap_or((rest, ""));
    let (severity, note) = match first {
        "H" => (Some(Severity::High), after),
        "M" => (Some(Severity::Medium), after),
        "L" => (Some(Severity::Low), after),
        _ => (None, rest),
    };
    let note = note.trim_start_matches([' ', ':', '-', '—']).trim().to_string();
    Some(Answer { number, verdict, severity, note, same: None })
}

pub(crate) fn parse_checks(raw: &str) -> Result<Vec<Answer>, String> {
    let json = text::json_object(raw).ok_or("the checker did not reply in JSON")?;
    let v: Value = serde_json::from_str(json).map_err(|e| format!("invalid checker JSON: {e}"))?;
    let out: Vec<Answer> = wire::records(&v["checks"], 60, 400).iter().filter_map(|r| answer(r)).collect();
    if out.is_empty() { Err("the checker said nothing about the findings".into()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_angels::Angel;
    use magi_backends::Backend;
    use magi_council::Node;
    use std::time::Duration;

    fn report(by: NodeId, issues: &[&str]) -> Report {
        let issues = issues.iter().map(|i| wire::issue(i).unwrap()).collect();
        Report { by, area: "x".into(), extent: Extent::Whole, covered: String::new(), issues, known: Vec::new() }
    }

    fn gather(reports: Vec<Report>) -> Audit {
        Audit::gather(reports, Vec::new(), &Before::default())
    }

    fn auditor(id: NodeId, backend: Backend) -> Agent {
        let timeout = Duration::from_secs(1);
        let node = Node { id, backend, effort: "low".into(), timeout, isolate: true };
        Agent { angel: Angel::Raguel, node, abroad: false }
    }

    use NodeId::*;

    #[test]
    fn every_area_is_somebodys() {
        assert_eq!(shares(3).len(), 3);
        for n in 1..=3 {
            let all: String = shares(n).into_iter().map(|(name, what)| name + &what).collect();
            assert!(AREAS.iter().all(|(name, what)| all.contains(name) && all.contains(what)), "{n} auditors");
        }
    }

    #[test]
    fn a_finding_is_checked_by_another_family_and_doubles_are_one() {
        let sql = "H src/db.rs:40 query built with string concatenation, SQL injection -> use parameters";
        let same_sql = "M src/db.rs:41 SQL injection: the query uses concatenation of input";
        let mut a = gather(vec![
            report(Balthasar, &[sql, "L src/log.rs:3 token written in the log"]),
            report(Casper, &[same_sql, "M src/db.rs:40 connection never closed"]),
        ]);
        assert_eq!(a.found.len(), 3, "another problem on the same line stays");
        assert_eq!(a.found[0].issue.severity, Severity::High);
        assert!(a.found[0].check.as_ref().is_some_and(|c| c.by == Casper && c.verdict == Verdict::Confirmed));

        let crew = [
            auditor(Melchior, Backend::Codex { model: None }),
            auditor(Balthasar, Backend::Codex { model: None }),
            auditor(Casper, Backend::Agy { model: None, caged: true }),
        ];
        let mut duties = a.duties(&crew);
        let of = |id: NodeId| duties.iter().find(|d| d.checker.id() == id).map(|d| d.check.clone()).unwrap_or_default();
        assert_eq!(of(Casper), [2], "codex's finding goes to agy, not to the other codex");
        assert_eq!((of(Melchior).len(), of(Balthasar).len()), (1, 0));

        let answers =
            parse_checks(r#"{"checks":["1 refuted: the token is masked at src/log.rs:9","7 confirmed","x"]}"#).unwrap();
        duties.retain(|d| d.checker.id() == Casper);
        a.settle(&[(duties.remove(0), answers)]);
        assert_eq!(a.headline(), "2 problems: 1 high, 1 medium · 1 confirmed · 1 refuted");
        assert!(a.found[2].refuted(), "refuted, but still told");
        assert!(Audit::default().duties(&crew[..1]).is_empty());
    }

    fn read(list: &[&str]) -> Vec<Answer> {
        list.iter().map(|r| answer(r).unwrap()).collect()
    }

    /// Two auditors who check each other: BALTHASAR and MELCHIOR.
    fn pair() -> [Agent; 2] {
        [
            auditor(Balthasar, Backend::Codex { model: None }),
            auditor(Melchior, Backend::Claude { model: None, caged: true }),
        ]
    }

    #[test]
    fn a_checker_says_which_ones_it_found_too() {
        let mut a = gather(vec![
            report(
                Balthasar,
                &[
                    "H n.py:26 title is opened with no confinement -> stay under ROOT",
                    "M n.py:27 reads it all in memory",
                ],
            ),
            report(
                Melchior,
                &["H n.py:26 path traversal in GET /note", "L n.py:9 fixed secret", "L db.py:1 no backup"],
            ),
        ]);
        assert_eq!(a.found.len(), 5, "too different for magi to tell");
        let duties = a.duties(&pair());
        let lists: Vec<_> = duties.iter().map(|d| (d.check.as_slice(), d.own.as_slice())).collect();
        assert_eq!(lists, [(&[1, 3, 4][..], &[0, 2][..]), (&[0, 2], &[1, 3])], "its own only in the same files");
        let (theirs, own) = a.told(&duties[1]);
        assert!(theirs.starts_with("1 H n.py:26 title") && own.starts_with("3 H n.py:26 path traversal"), "{own}");

        // Each checker sees the same pair from its side, and one of the two stays.
        let answers =
            [read(&["1 same as 4", "2 refuted: unused", "3 confirmed"]), read(&["1 same as 3", "2 confirmed"])];
        a.settle(&duties.into_iter().zip(answers).collect::<Vec<_>>());
        let told: Vec<_> = a.found.iter().map(|f| (f.issue.line, f.check.as_ref().unwrap().by, f.refuted())).collect();
        assert_eq!(told.len(), 4);
        assert_eq!(told[1..], [(Some(27), Melchior, false), (Some(1), Balthasar, false), (Some(9), Balthasar, true)]);
        let c = a.found[0].check.as_ref().unwrap();
        assert_eq!((c.verdict, c.by == a.found[0].by), (Verdict::Confirmed, false));
        assert!(c.note.starts_with("found it too: "), "{}", c.note);
        assert_eq!(a.found[0].issue.fix, "stay under ROOT");
    }

    #[test]
    fn two_of_those_to_check_can_be_one_too() {
        let settle = |answers: &[&str]| {
            let one = |by, issue| report(by, &[issue]);
            let theirs = [one(Balthasar, "M a.rs:5 first words"), one(Casper, "H a.rs:5 other terms")];
            let mut a = gather(theirs.into());
            let duty = Duty { checker: pair()[1].clone(), check: vec![0, 1], own: Vec::new() };
            a.settle(&[(duty, read(answers))]);
            a
        };
        let a = settle(&["1 confirmed", "2 same as 1"]);
        assert_eq!((a.found.len(), a.found[0].issue.severity), (1, Severity::High));
        let a = settle(&["1 refuted: escaped", "2 same as 1"]);
        assert_eq!((a.found.len(), a.standing().count()), (2, 0), "what is refuted for one is for the other");
        assert_eq!(settle(&["1 confirmed", "2 same as 7"]).found.len(), 2, "the same as nothing: it stays");
    }

    #[test]
    fn no_words_are_lost_when_two_become_one() {
        let first = "M a.rs:5 search query blocks the server";
        let again = "H a.rs:5 search query reaches the shell -> no shell";
        let mut a =
            gather(vec![report(Balthasar, &[first, again]), report(Melchior, &["H a.rs:6 shell run by a query"])]);
        assert_eq!(a.found.len(), 2, "one auditor lists two: they are two; the other found the second");
        let duty = a.duties(&pair()).remove(0);
        assert_eq!((duty.check.as_slice(), duty.own.as_slice()), (&[1][..], &[0][..]), "it sees what it found too");
        // The checker is wrong, they are two: both are still there to read. And what it says of
        // those it has only to compare does not count.
        a.settle(&[(duty, read(&["2 refuted: unused", "1 same as 2"]))]);
        let f = &a.found[0];
        assert_eq!((a.found.len(), f.issue.severity, f.issue.fix.as_str()), (1, Severity::High, "no shell"));
        let c = f.check.as_ref().unwrap();
        assert_eq!((c.by, c.verdict), (Melchior, Verdict::Confirmed));
        assert_eq!(c.note, "found it too: shell run by a query; also: search query blocks the server");
    }

    #[test]
    fn answers_are_read_as_they_come() {
        let read = |s: &str| answer(s).unwrap();
        let a = read("3 confirmed L: only an admin reaches it");
        assert_eq!((a.number, a.verdict, a.severity), (3, Verdict::Confirmed, Some(Severity::Low)));
        assert_eq!(a.note, "only an admin reaches it");
        assert_eq!(read("#2: refuted — escaped at a.rs:12").note, "escaped at a.rs:12");
        assert_eq!(
            read("1 confirmed"),
            Answer { number: 1, verdict: Verdict::Confirmed, severity: None, note: "".into(), same: None }
        );
        assert_eq!((read("4 same as 9").same, read("4: same problem as #12").same), (Some(9), Some(12)));
        assert!(answer("4 same").is_none());
        assert!(answer("looks fine").is_none() && parse_checks("{\"checks\":[]}").is_err());
        assert!(
            parse("{\"examined\":\"all\",\"covered\":\"all\"}", Casper, "x").is_err(),
            "silence is not a clean bill"
        );
        let clean = parse("{\"examined\":\"all\",\"covered\":\"all\",\"issues\":[]}", Casper, "x").unwrap();
        assert!(clean.issues.is_empty() && clean.extent == Extent::Whole);
    }

    /// The words are those of three real audits, which were told as "0 findings".
    #[test]
    fn whoever_did_not_look_is_not_told_as_nothing_found() {
        let read = |examined: &str, covered: &str, issues: &[&str]| {
            let raw = json!({"examined": examined, "covered": covered, "issues": issues}).to_string();
            parse(&raw, Balthasar, "input and injection").unwrap()
        };
        for covered in [
            "Offline normalization passed using an adapted fixture. Targeted vulnerability discovery excluded.",
            "Unable to perform targeted vulnerability discovery on this project. No files examined or tests executed.",
            "No source inspected. I can review defensive controls, but cannot perform targeted vulnerability discovery.",
        ] {
            assert_eq!(read("all", covered, &[]).extent, Extent::Nothing, "{covered}");
        }
        assert_eq!(read("none", "", &[]).extent, Extent::Nothing);
        assert_eq!(read("", "the parser", &[]).extent, Extent::Part, "it does not say: not all of it");
        assert_eq!(read("all", "every entry point; cannot perform live calls", &[]).extent, Extent::Part);
        assert_eq!(read("none", "", &["H a.py:3 hole"]).extent, Extent::Part, "it found something: it did look");
        assert_eq!(read("all", "every entry point, the tests left out", &[]).extent, Extent::Whole);

        let declined = read("none", "No source inspected.", &[]);
        let a = gather(vec![declined.clone(), Report { area: "setup".into(), ..report(Casper, &["L a.py:1 old"]) }]);
        assert_eq!(a.headline(), "1 low problem · not examined: input and injection");
        assert!(!a.whole());
        assert_eq!(gather(vec![declined]).headline(), "nothing was examined");
        let left = vec!["access and secrets".into()];
        let one_missing = Audit::gather(vec![report(Casper, &[])], left, &Before::default());
        assert_eq!(one_missing.headline(), "nothing found · not examined: access and secrets");
        assert!(gather(vec![report(Casper, &[])]).whole());
    }

    #[test]
    fn a_second_audit_tells_what_is_new_from_what_was_known() {
        let issue = |s| wire::issue(s).unwrap();
        let before = Before {
            open: vec![
                issue("M store.py:57 database file readable by other users"),
                issue("L a.py:9 old token kept"),
                issue("H far.py:3 a part of the project that this audit is not about"),
            ],
            aside: vec![issue("L setup.toml:2 dependencies without upper bound")],
        };
        let raw = json!({"examined": "all", "covered": "all", "known": ["1 still", "2 gone: removed at a.py:9"],
            "issues": ["H web.py:4 page writes the raw query", "L setup.toml:2 no upper bound for dependencies"]});
        let said = parse(&raw.to_string(), Balthasar, "x").unwrap();
        assert_eq!(said.known.len(), 2);
        let mut a = Audit::gather(vec![said, report(Casper, &[])], Vec::new(), &before);
        assert_eq!(
            a.headline(),
            "1 high new problem · known before: 1 still there, 1 gone, 1 not looked at again, 1 set aside by you",
            "what the user set aside is not news"
        );
        let open: Vec<&str> = a.open().map(|i| i.file.as_str()).collect();
        assert_eq!((open, a.gone().count()), (vec!["web.py", "store.py"], 1), "what it has not seen is not its own");
        let crew = [
            auditor(Balthasar, Backend::Codex { model: None }),
            auditor(Casper, Backend::Agy { model: None, caged: true }),
        ];
        assert_eq!(a.duties(&crew).iter().map(|d| d.check.len()).sum::<usize>(), 1, "only what is new is checked");
        a.found.clear();
        assert!(a.headline().starts_with("nothing new found · known before: 1 still"), "{}", a.headline());
        // Whoever only looks at what was known has looked.
        let raw = json!({"examined": "none", "covered": "", "known": ["1 still"], "issues": []});
        assert_eq!(parse(&raw.to_string(), Casper, "x").unwrap().extent, Extent::Part);
        assert!(
            schema(true)["required"].as_array().unwrap().contains(&json!("known"))
                && schema(false)["properties"]["known"].is_null()
        );
    }
}
