//! The problems that magi already knew of, when a project is audited again. The auditors
//! get them numbered and say of each whether it is still there: so what they list is only
//! what is new, and what nobody finds any more leaves the register ([`crate::register`]).

use crate::register::alike;
use crate::review::Issue;
use crate::trial::problems;
use crate::wire;
use magi_council::NodeId;
use serde_json::Value;

/// How many an audit looks at again: the most serious.
pub(crate) const AGAIN: usize = 30;

/// What was known of a project before an audit.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Before {
    /// Found by earlier missions, and mended by nobody that magi knows of.
    pub open: Vec<Issue>,
    /// The user does not want these mended: nobody is asked about them.
    pub aside: Vec<Issue>,
}

/// What became of a known problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Now {
    Still,
    Gone,
    /// Nobody said: this audit has not met it, and it stays open by those that did.
    Untold,
    /// It is there, and the user had set it aside.
    Aside,
}

impl Now {
    pub const ALL: [Now; 4] = [Now::Still, Now::Gone, Now::Untold, Now::Aside];

    pub fn label(self) -> &'static str {
        match self {
            Now::Still => "still there",
            Now::Gone => "gone",
            Now::Untold => "not looked at again",
            Now::Aside => "set aside by you",
        }
    }
}

/// A known problem after the audit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Past {
    pub issue: Issue,
    pub now: Now,
    /// Who says so.
    pub by: Option<NodeId>,
    pub note: String,
}

/// `3 gone: escaped at a.rs:12`, `4 still`: what an auditor says of a known problem.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Word {
    pub number: usize,
    pub gone: bool,
    pub note: String,
}

pub(crate) fn words(list: &Value) -> Vec<Word> {
    wire::records(list, 2 * AGAIN, 300).iter().filter_map(|r| word(r)).collect()
}

fn word(record: &str) -> Option<Word> {
    let (number, said, rest) = wire::numbered(record)?;
    let gone = match said.as_str() {
        "gone" | "fixed" | "solved" | "resolved" | "mended" => true,
        "still" | "there" | "open" | "present" | "confirmed" => false,
        _ => return None,
    };
    let rest = rest.trim_start();
    let note = rest.strip_prefix("there").unwrap_or(rest).trim_matches([' ', ':', ',', '-', '—']).to_string();
    Some(Word { number, gone, note })
}

/// Puts together what the auditors say of what was open. One who still sees a problem
/// counts more than all those who do not: only what nobody sees any more is gone.
pub(crate) fn settle<'a>(open: &[Issue], said: impl Iterator<Item = (NodeId, &'a Word)>) -> Vec<Past> {
    let untold = |i: &Issue| Past { issue: i.clone(), now: Now::Untold, by: None, note: String::new() };
    let mut out: Vec<Past> = open.iter().map(untold).collect();
    for (by, w) in said {
        let Some(p) = w.number.checked_sub(1).and_then(|i| out.get_mut(i)) else { continue };
        if p.now == Now::Untold || (p.now == Now::Gone && !w.gone) {
            let now = if w.gone { Now::Gone } else { Now::Still };
            (p.now, p.by, p.note) = (now, Some(by), w.note.clone());
        }
    }
    out
}

/// Is what an auditor lists as new a problem that was known? Then it is still there, where
/// it is now, and the words of both stay.
pub(crate) fn known(past: &mut Vec<Past>, aside: &[Issue], issue: &Issue, by: NodeId) -> bool {
    let note = format!("found again: {}", issue.problem);
    if let Some(p) = past.iter_mut().find(|p| alike(&p.issue, issue)) {
        p.issue.line = issue.line.or(p.issue.line);
        p.issue.severity = p.issue.severity.min(issue.severity);
        if p.now != Now::Aside {
            (p.now, p.by, p.note) = (Now::Still, Some(by), note);
        }
        return true;
    }
    let set_aside = aside.iter().find(|a| alike(a, issue));
    past.extend(set_aside.map(|a| Past { issue: a.clone(), now: Now::Aside, by: Some(by), note }));
    set_aside.is_some()
}

/// `known before: 5 still there, 2 gone`; empty when nothing was known.
pub(crate) fn tally(past: &[Past]) -> String {
    let count = |now: Now| Some((past.iter().filter(|p| p.now == now).count(), now)).filter(|(n, _)| *n > 0);
    let parts: Vec<String> =
        Now::ALL.into_iter().filter_map(count).map(|(n, now)| format!("{n} {}", now.label())).collect();
    if parts.is_empty() { String::new() } else { format!("known before: {}", parts.join(", ")) }
}

/// `20 problems, open as far as magi knows`: those that nobody looked at again are not told
/// one by one, the register does it.
pub fn untold(past: &[Past]) -> Option<String> {
    let n = past.iter().filter(|p| p.now == Now::Untold).count();
    (n > 0).then(|| format!("{}, open as far as magi knows", problems(n)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use NodeId::*;

    fn issues(list: &[&str]) -> Vec<Issue> {
        list.iter().map(|l| wire::issue(l).unwrap()).collect()
    }

    #[test]
    fn only_what_nobody_sees_any_more_is_gone() {
        let open = issues(&["H a.py:1 one", "M a.py:9 two", "L b.py:3 three", "L c.py:4 four"]);
        let said =
            serde_json::json!(["1 gone: escaped at a.py:3", "2 gone", "3 still there: only for admins", "x", "9 gone"]);
        let (first, second) = (words(&said), words(&serde_json::json!(["#1: fixed", "2 still"])));
        assert_eq!((first.len(), first[2].note.as_str()), (4, "only for admins"));
        let all = first.iter().map(|w| (Balthasar, w)).chain(second.iter().map(|w| (Melchior, w)));
        let past = settle(&open, all);
        assert_eq!(past.iter().map(|p| p.now).collect::<Vec<_>>(), [Now::Gone, Now::Still, Now::Still, Now::Untold]);
        assert_eq!((past[0].note.as_str(), past[1].by), ("escaped at a.py:3", Some(Melchior)));
        assert_eq!(tally(&past), "known before: 2 still there, 1 gone, 1 not looked at again");
        assert_eq!(tally(&[]), "");
        assert_eq!(untold(&past).as_deref(), Some("1 problem, open as far as magi knows"));
        assert_eq!(untold(&past[..3]), None);
    }

    #[test]
    fn what_is_found_again_is_not_new() {
        let open = issues(&["M store.py:57 the database file is created readable by other users -> chmod 600"]);
        let aside = issues(&["L setup.toml:2 dependencies without an upper version bound"]);
        let gone = Word { number: 1, gone: true, note: String::new() };
        let mut past = settle(&open, [(Casper, &gone)].into_iter());
        let again = &issues(&["H store.py:80 database file readable by every other user of the machine"])[0];
        assert!(known(&mut past, &aside, again, Balthasar));
        assert_eq!((past[0].now, past[0].issue.line, past[0].by), (Now::Still, Some(80), Some(Balthasar)));
        assert_eq!((past[0].issue.severity, past[0].issue.fix.as_str()), (again.severity, "chmod 600"));
        assert!(past[0].note.contains("every other user of the machine"), "the words of both stay");

        let accepted = &issues(&["L setup.toml:2 dependencies have no upper bound on their version"])[0];
        assert!(known(&mut past, &aside, accepted, Balthasar) && known(&mut past, &aside, accepted, Casper));
        assert_eq!(past.len(), 2, "once, whoever finds it");
        assert!(past[1].now == Now::Aside && tally(&past).ends_with("1 set aside by you"));
        assert!(!known(&mut past, &aside, &issues(&["H store.py:12 query built by hand"])[0], Casper));
    }
}
