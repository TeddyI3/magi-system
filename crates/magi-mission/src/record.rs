//! What a mission was, told in Markdown part by part. The archive keeps it whole; whoever
//! copies one page of it takes only its parts.

use crate::archive::PATCH;
use crate::audit::Extent;
use crate::memory;
use crate::past::{self, Now, Past};
use crate::{Audit, Casting, Course, Finding, Issue, Kind, Plan, Report, Review, Settled, Tokens, Trial};
use magi_council::NodeId;
use magi_council::seele::{Alarm, Ruling, routine};
use std::fmt::Write as _;
use std::path::Path;
use std::time::{Duration, SystemTime};

/// Everything there is to tell about a mission when it closes.
pub struct Record<'a> {
    pub id: &'a str,
    pub kind: Kind,
    pub course: Course,
    pub brief: &'a str,
    pub project: &'a Path,
    pub started: SystemTime,
    pub took: Duration,
    /// How it ended, in words: "applied", "discarded", "failed: …".
    pub outcome: &'a str,
    pub casting: Option<&'a Casting>,
    /// One line an agent: who, where, on what, for how long, at what cost.
    pub agents: &'a [String],
    /// What all the calls cost together.
    pub tokens: Tokens,
    pub findings: &'a [Finding],
    pub settled: &'a [Settled],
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

/// The parts of the story, in the order in which it is told: the results first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Audit,
    Casting,
    Agents,
    Exploration,
    /// What the archangels lacked: the user's answers, and what magi did.
    Settled,
    Plan,
    Work,
    Tests,
    Reviews,
    Notes,
    Troubles,
    Seele,
    Files,
    Activity,
}

impl Part {
    pub const ALL: [Part; 14] = [
        Part::Audit,
        Part::Casting,
        Part::Agents,
        Part::Exploration,
        Part::Settled,
        Part::Plan,
        Part::Work,
        Part::Tests,
        Part::Reviews,
        Part::Notes,
        Part::Troubles,
        Part::Seele,
        Part::Files,
        Part::Activity,
    ];
}

impl Record<'_> {
    /// The whole story, as the archive keeps it.
    pub fn whole(&self) -> String {
        let patch = if self.report.is_some_and(Report::has_work) {
            format!("\nThe diff is in `{PATCH}`, next to this file.\n")
        } else {
            String::new()
        };
        format!("{}\n{}{patch}", self.head(), self.join(&Part::ALL))
    }

    /// Some parts of it. SEELE is silent here too when it looked, as it always does, and
    /// had nothing to say; the archive keeps even that.
    pub fn parts(&self, parts: &[Part]) -> String {
        let silent = routine(self.alarms) && !self.ruling.is_some_and(Ruling::is_veto);
        let some: Vec<Part> = parts.iter().copied().filter(|p| !(silent && *p == Part::Seele)).collect();
        self.join(&some)
    }

    /// The parts one after the other; those with nothing to tell are left out.
    fn join(&self, parts: &[Part]) -> String {
        parts.iter().map(|p| self.part(*p)).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n")
    }

    /// Who asked for what, when, and how it ended.
    fn head(&self) -> String {
        let mut s = String::new();
        let _ = writeln!(s, "# {} · {}\n", self.id, self.kind.about());
        let _ = writeln!(s, "{}\n", quote(self.brief));
        let _ = writeln!(s, "| | |\n|---|---|");
        let _ = writeln!(s, "| project | `{}` |", self.project.display());
        let _ = writeln!(s, "| started | {} |", time(self.started, "%Y-%m-%d %H:%M:%S"));
        let _ = writeln!(s, "| took | {} |", clock(self.took));
        let _ = writeln!(s, "| outcome | {} |", self.outcome.replace('|', "/"));
        if let Some(rep) = self.report {
            let _ = writeln!(s, "| result | {} |", rep.stat().replace('|', "/"));
        }
        if !self.tokens.is_zero() {
            let _ = writeln!(s, "| tokens | {} |", self.tokens.label());
        }
        s
    }

    /// One part, or nothing if there is nothing to tell.
    fn part(&self, part: Part) -> String {
        let mut s = String::new();
        match part {
            Part::Audit => self.report.and_then(|r| r.audit.as_ref()).into_iter().for_each(|a| audit(&mut s, a)),
            Part::Casting => self.casting.into_iter().for_each(|c| casting(&mut s, c)),
            Part::Agents => list(&mut s, "Agents", self.agents.iter().cloned()),
            Part::Exploration => exploration(&mut s, self.findings),
            Part::Settled => {
                let line = |x: &Settled| format!("{} of {}: {}", x.angel.name(), x.node.name(), x.line());
                list(&mut s, "Settled on the way", self.settled.iter().map(line));
            }
            Part::Plan => self.plan.into_iter().for_each(|p| plan(&mut s, p)),
            Part::Work => work(&mut s, self.report),
            Part::Tests => self.trial.into_iter().for_each(|t| tests(&mut s, t)),
            Part::Reviews => reviews(&mut s, self.reviews),
            Part::Notes => {
                let notes = self.report.iter().flat_map(|r| &r.notes);
                list(&mut s, "Notes", notes.map(|p| format!("{} `{}`: {}", p.label(), p.name, p.text())));
            }
            Part::Troubles => {
                let troubles = self.report.iter().flat_map(|r| &r.troubles).cloned();
                list(&mut s, "What went wrong on the way", troubles);
            }
            Part::Seele => seele(&mut s, self.alarms, self.ruling),
            Part::Files => files(&mut s, self.report),
            Part::Activity => {
                let line = |(at, line): &(SystemTime, String)| format!("{} {line}", time(*at, "%H:%M:%S"));
                list(&mut s, "Activity", self.timeline.iter().map(line));
            }
        }
        s
    }
}

fn time(at: SystemTime, format: &str) -> String {
    chrono::DateTime::<chrono::Local>::from(at).format(format).to_string()
}

fn clock(d: Duration) -> String {
    format!("{:02}:{:02}", d.as_secs() / 60, d.as_secs() % 60)
}

/// Quoted text: every line behind `> `.
fn quote(text: &str) -> String {
    text.lines().map(|l| format!("> {l}")).collect::<Vec<_>>().join("\n")
}

/// Lines as they are, in a block that they cannot close.
fn block(s: &mut String, lines: &[String]) {
    let _ = writeln!(s, "\n```text\n{}\n```", lines.join("\n").replace("```", "` ` `"));
}

/// A title and its points; nothing without points.
fn list(s: &mut String, title: &str, points: impl Iterator<Item = String>) {
    for (i, p) in points.enumerate() {
        if i == 0 {
            let _ = writeln!(s, "## {title}\n");
        }
        let _ = writeln!(s, "- {p}");
    }
}

/// An issue for people: `**high** `src/a.rs:3` the problem → the fix`.
fn issue(i: &Issue) -> String {
    let place = if i.file.is_empty() { String::new() } else { format!("`{}` ", i.place()) };
    let fix = if i.fix.is_empty() { String::new() } else { format!(" → {}", i.fix) };
    format!("**{}** {place}{}{fix}", i.severity.label(), i.problem)
}

fn issues(s: &mut String, all: &[Issue]) {
    if !all.is_empty() {
        let _ = writeln!(s);
    }
    for i in all {
        let _ = writeln!(s, "- {}", issue(i));
    }
}

/// The result of an audit: what was found, who confirmed it, what was known before, what
/// was examined. What is to be mended comes first ([`crate::archive::found`] stops there).
fn audit(s: &mut String, a: &Audit) {
    let _ = writeln!(s, "## Audit\n\n{}", a.headline());
    for (title, refuted) in [("Findings", false), ("Refuted", true)] {
        if refuted {
            known(s, "Known before", a.past.iter().filter(|p| p.now == Now::Still));
        }
        let found: Vec<_> = a.found.iter().filter(|f| f.refuted() == refuted).collect();
        if found.is_empty() {
            continue;
        }
        let _ = writeln!(s, "\n### {title}\n");
        for f in found {
            let check = f.check.as_ref().map_or("not checked by anybody else".to_string(), |c| {
                let note = if c.note.is_empty() { String::new() } else { format!(": {}", c.note) };
                format!("{} by {}{note}", c.verdict.label(), c.by.name())
            });
            let _ = writeln!(s, "- {}\n  - found by {}, {check}", issue(&f.issue), f.by.name());
        }
    }
    known(s, "Gone", a.past.iter().filter(|p| p.now == Now::Gone));
    known(s, "Set aside", a.past.iter().filter(|p| p.now == Now::Aside));
    if let Some(untold) = past::untold(&a.past) {
        let _ = writeln!(s, "\n### Not looked at again\n\n- {untold}: `magi --project` lists them");
    }
    let _ = writeln!(s, "\n### Examined\n");
    for r in &a.reports {
        let _ = writeln!(s, "- **{}** {} ({}): {}", r.extent.label(), r.area, r.by.name(), r.covered);
    }
    for area in &a.missing {
        let _ = writeln!(s, "- **{}** {area}: its auditor gave no report", Extent::Nothing.label());
    }
}

/// Problems that were known, and what became of them.
fn known<'a>(s: &mut String, title: &str, past: impl Iterator<Item = &'a Past>) {
    for (i, p) in past.enumerate() {
        if i == 0 {
            let _ = writeln!(s, "\n### {title}\n");
        }
        let by = p.by.map(|id| format!(", says {}", id.name())).unwrap_or_default();
        let note = if p.note.is_empty() { String::new() } else { format!(": {}", p.note) };
        let _ = writeln!(s, "- {}\n  - {}{by}{note}", issue(&p.issue), p.now.label());
    }
}

fn casting(s: &mut String, c: &Casting) {
    let _ = writeln!(s, "## Casting\n\n{}, read by {}", c.reading.label(), c.reading.by);
    if !c.reading.reason.is_empty() {
        let _ = writeln!(s, "\n{}", quote(&c.reading.reason));
    }
    block(s, &c.analysis.lines(100));
}

fn exploration(s: &mut String, findings: &[Finding]) {
    if !findings.is_empty() {
        let _ = writeln!(s, "## Exploration");
    }
    for f in findings {
        let _ = writeln!(s, "\n### URIEL of {} · {}\n", f.by.name(), f.focus);
        for fact in &f.facts {
            let _ = writeln!(s, "- {fact}");
        }
    }
}

fn plan(s: &mut String, p: &Plan) {
    let _ = writeln!(s, "## Plan\n\n{}", p.approach.trim());
    for part in &p.parts {
        if p.parts.len() > 1 {
            let _ = writeln!(s, "\n### {}", part.title);
        }
        let _ = writeln!(s);
        for (i, step) in part.steps.iter().enumerate() {
            let _ = writeln!(s, "{}. {step}", i + 1);
        }
    }
    if !p.risks.is_empty() {
        let _ = writeln!(s);
    }
    for risk in &p.risks {
        let _ = writeln!(s, "- risk: {risk}");
    }
}

fn work(s: &mut String, report: Option<&Report>) {
    let said = report.map(|r| r.said.as_slice()).unwrap_or_default();
    if !said.is_empty() {
        let _ = writeln!(s, "## Work");
    }
    // What became a note is told once, among the notes.
    let noted = report.is_some_and(|r| !r.notes.is_empty());
    for said in said {
        let lines = said.text.trim().lines().filter(|l| !noted || !memory::proposes(l));
        let text = lines.collect::<Vec<_>>().join("\n");
        let _ = writeln!(s, "\n### {} · round {}\n\n{}", said.who(), said.round, text.trim());
    }
}

fn tests(s: &mut String, t: &Trial) {
    let _ = writeln!(s, "## Tests\n\n{}", t.headline());
    if !t.covered.is_empty() {
        let _ = writeln!(s, "\n{}", t.covered);
    }
    issues(s, &t.found);
    let output = t.output();
    if !output.is_empty() {
        block(s, &output);
    }
}

fn reviews(s: &mut String, reviews: &[(u8, NodeId, Review)]) {
    if !reviews.is_empty() {
        let _ = writeln!(s, "## Reviews");
    }
    for (round, by, review) in reviews {
        let verdict = review.verdict.label().to_lowercase();
        let summary = review.summary.trim();
        let _ = writeln!(s, "\n### RAGUEL of {} · round {round} · {verdict}\n\n{summary}", by.name());
        issues(s, &review.issues);
    }
}

fn seele(s: &mut String, alarms: &[Alarm], ruling: Option<&Ruling>) {
    if alarms.is_empty() && ruling.is_none() {
        return;
    }
    let _ = writeln!(s, "## SEELE\n");
    for a in alarms {
        let _ = writeln!(s, "- alarm, {}: {}", a.trigger.label(), a.detail);
    }
    if let Some(ruling) = ruling {
        let _ = writeln!(s, "\n**{} {}**: {}", ruling.kanji(), ruling.label().to_lowercase(), ruling.reason());
    }
}

fn files(s: &mut String, report: Option<&Report>) {
    let Some(rep) = report.filter(|r| r.has_work()) else { return };
    let _ = writeln!(s, "## Files\n");
    for f in &rep.snapshot.files {
        let n = |x: Option<u32>| x.map_or("bin".to_string(), |x| x.to_string());
        let _ = writeln!(s, "- {} `{}` +{} −{}", f.status, f.path, n(f.added), n(f.removed));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::needs::{How, Lack};
    use crate::review::Verdict;
    use magi_angels::Angel;
    use magi_config::Trigger;

    #[test]
    fn what_nobody_looked_at_again_is_only_counted() {
        let past =
            |line: &str, now| Past { issue: crate::wire::issue(line).unwrap(), now, by: None, note: String::new() };
        let known = vec![
            past("M store.py:57 the file is readable by others", Now::Still),
            past("L a.py:9 an old token is kept", Now::Gone),
            past("H far.py:3 this audit is not about it", Now::Untold),
        ];
        let mut s = String::new();
        audit(&mut s, &Audit { past: known, ..Audit::default() });
        assert!(s.contains("### Known before\n\n- **medium** `store.py:57`") && !s.contains("far.py"), "{s}");
        assert!(s.contains("\n- 1 problem, open as far as magi knows: `magi --project` lists them"), "{s}");
        let found = crate::archive::found(&format!("# aud_261224 · x\n\n{s}"));
        assert!(found.contains("store.py") && !found.contains("a.py:9") && !found.contains("as far as"), "{found}");
    }

    #[test]
    fn a_page_takes_only_its_parts() {
        let review =
            Review { verdict: Verdict::Approve, summary: "It does what was asked.".into(), issues: Vec::new() };
        let alarm = Alarm { trigger: Trigger::Trouble, detail: "tests not run".into() };
        let lack = Lack::Decision { question: "which name?".into(), options: vec!["slug".into()] };
        let settled = Settled { angel: Angel::Gabriel, node: NodeId::Melchior, lack, how: How::Decided("slug".into()) };
        let r = Record {
            id: "dev_261218",
            kind: Kind::Dev,
            course: Course::Create,
            brief: "add a slugify function",
            project: Path::new("/work/demo"),
            started: SystemTime::now(),
            took: Duration::from_secs(75),
            outcome: "applied",
            casting: None,
            agents: &["MICHAEL of MELCHIOR-1".to_string()],
            tokens: Tokens { input: 1200, cached: 0, output: 80 },
            findings: &[],
            settled: &[settled],
            plan: None,
            report: None,
            reviews: &[(1, NodeId::Casper, review)],
            trial: None,
            alarms: &[alarm],
            ruling: Some(&Ruling::Pass("nothing dangerous".into())),
            timeline: &[(SystemTime::now(), "ready".to_string())],
        };
        let page = r.parts(&[Part::Tests, Part::Reviews, Part::Seele]);
        assert!(page.starts_with("## Reviews\n\n### RAGUEL of CASPER-3 · round 1 · approves"), "{page}");
        assert!(page.contains("\n\n## SEELE\n\n- alarm, trouble: tests not run"), "{page}");
        assert!(!page.contains("## Tests") && !page.contains("## Agents"), "{page}");
        let whole = r.whole();
        assert!(whole.contains("| tokens | 1.2k in · 80 out |") && whole.contains(&page), "{whole}");
        assert!(whole.contains("## Agents") && whole.ends_with(" ready\n"), "{whole}");
        let settled = "## Settled on the way\n\n- GABRIEL of MELCHIOR-1: which name? → slug\n";
        assert!(whole.contains(settled), "{whole}");
    }
}
