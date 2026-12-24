//! What an archangel cannot get by itself, and what becomes of it. Whoever explores, plans,
//! or writes without a plan says what is missing with one of three words: `decision:`,
//! `web:`, `shell:`. There the mission stops: the user decides, a Uriel goes on the web, or
//! the pen passes to somebody with a shell (`steer`). No model is asked what to do about it.

use magi_angels::Angel;
use magi_council::NodeId;
use magi_text as text;
use magi_text::fence::Fence;

/// How many times one stop may ask the user, and a whole mission. Past these the archangel's
/// own answer is taken, and told.
const AT_ONCE: usize = 2;
const IN_ALL: usize = 3;
/// How many answers a question offers.
const OPTIONS: usize = 4;

/// The two answers to whether something may be looked up.
pub const LOOK: &str = "look it up";
pub const GO_ON: &str = "go on without";

/// Said before what was settled on the way, to whoever works from there on.
pub(crate) const SETTLED: &str = "Settled since then: part of the request, and it comes before any plan.";

/// Something an archangel needs and cannot get by itself.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Lack {
    /// Only the user can say. The first answer is what the archangel would do.
    Decision { question: String, options: Vec<String> },
    /// The answer is on the web.
    Web(String),
    /// Something must be run: reading the files does not tell.
    Shell(String),
}

impl Lack {
    /// Reads `decision: question | answer | answer`, `web: what`, `shell: what`. Anything
    /// else (`none`, a remark) is not a lack.
    pub(crate) fn read(record: &str) -> Option<Lack> {
        let marks = |c: char| c.is_whitespace() || matches!(c, '-' | '*' | '`' | '"');
        let (word, rest) = record.split_once(':')?;
        let mut parts = rest.split('|').map(bare).filter(|p| p.chars().any(char::is_alphanumeric));
        let first = parts.next()?;
        match word.trim_matches(marks).to_ascii_lowercase().as_str() {
            "decision" => {
                let mut options: Vec<String> = parts.take(OPTIONS).collect();
                if options.is_empty() {
                    options.push("you decide".into());
                }
                Some(Lack::Decision { question: first, options })
            }
            "web" => Some(Lack::Web(first)),
            "shell" => Some(Lack::Shell(first)),
            _ => None,
        }
    }

    /// What is missing, without its word.
    pub fn what(&self) -> &str {
        match self {
            Lack::Decision { question, .. } => question,
            Lack::Web(what) | Lack::Shell(what) => what,
        }
    }

    fn same(&self, other: &Lack) -> bool {
        self.what().eq_ignore_ascii_case(other.what())
    }
}

/// A question or an answer without what a model puts around it: a list mark, bold, quotes.
/// Quotes that close on the way (`"mission" is nowhere in the project`) are part of the words.
fn bare(part: &str) -> String {
    let mut p = part.trim();
    p = ["- ", "* ", "** "].iter().find_map(|m| p.strip_prefix(m)).unwrap_or(p).trim();
    for around in ["**", "`", "\""] {
        let inner = p.strip_prefix(around).and_then(|x| x.strip_suffix(around));
        p = inner.filter(|x| !x.contains(around)).unwrap_or(p).trim();
    }
    text::one_line(p, 300)
}

/// The lacks of a reply, in a list of its JSON.
pub(crate) fn list(v: &serde_json::Value) -> Vec<Lack> {
    let items = v.as_array().map(Vec::as_slice).unwrap_or_default();
    items.iter().filter_map(|x| x.as_str()).filter_map(Lack::read).collect()
}

/// What a writer without a plan lacks, when it left the files as they were: its lines `LACKS …`.
pub(crate) fn declared(reply: &str) -> Vec<Lack> {
    let line = |l: &str| l.trim_start_matches(['-', '*', '`', ' ']).strip_prefix("LACKS").and_then(Lack::read);
    reply.lines().filter_map(line).collect()
}

/// A lack, and who has it.
pub(crate) struct Voice {
    pub angel: Angel,
    pub node: NodeId,
    pub lack: Lack,
}

/// A question for the user, while the mission waits.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    /// Who asks.
    pub angel: Angel,
    pub node: NodeId,
    pub text: String,
    /// The first is what the archangel would do by itself.
    pub options: Vec<String>,
}

impl Question {
    /// What the user says: the number of an answer, or an answer of their own. `None` when
    /// it is neither.
    pub fn read(&self, said: &str) -> Option<String> {
        let said = text::one_line(said, 500);
        match said.parse::<usize>() {
            Ok(n) => self.options.get(n.checked_sub(1)?).cloned(),
            Err(_) => (!said.is_empty()).then_some(said),
        }
    }
}

/// What became of a lack.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum How {
    /// The user answered.
    Decided(String),
    /// Nobody could be asked, or enough had been asked: what the archangel would do.
    Assumed(String),
    /// A Uriel went on the web: what it found is with the other findings.
    LookedUp,
    /// Why nobody did.
    NotLookedUp(String),
    /// Who writes now, because it can run commands.
    HandedTo(NodeId),
    /// Nobody who can write here has a shell to spare.
    NobodyRuns,
}

/// A lack that is settled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settled {
    pub angel: Angel,
    pub node: NodeId,
    pub lack: Lack,
    pub how: How,
}

impl Settled {
    /// For people: `what is a mission here? → each run of the tool`.
    pub fn line(&self) -> String {
        let what = match &self.lack {
            Lack::Decision { question, .. } => question.clone(),
            Lack::Web(what) => format!("on the web: {what}"),
            Lack::Shell(what) => format!("to be run: {what}"),
        };
        match &self.how {
            How::Decided(answer) => format!("{what} → {answer}"),
            How::Assumed(answer) => format!("{what} → {answer} (assumed: you were not asked)"),
            How::LookedUp => format!("{what} → looked up"),
            How::NotLookedUp(why) => format!("{what} → not looked up: {why}"),
            How::HandedTo(id) => format!("{what} → {} writes, it has a shell", id.name()),
            How::NobodyRuns => format!("{what} → nobody who can write here has a shell now"),
        }
    }

    /// For the others at work. What was looked up reaches them as sources.
    fn wire(&self) -> Option<String> {
        let what = self.lack.what();
        match &self.how {
            How::Decided(answer) => Some(format!("{what} -> {answer}")),
            How::Assumed(answer) => Some(format!("{what} -> {answer} (assumed, not the user's answer: say so)")),
            How::LookedUp => None,
            How::NotLookedUp(_) => Some(format!("{what} -> not looked up: call it unverified")),
            How::HandedTo(_) => Some(format!("must be run, not only read: {what}")),
            How::NobodyRuns => Some(format!("{what} -> nobody can run it here: say that it is left to try")),
        }
    }

    /// Did the user have to answer?
    fn asked(&self) -> bool {
        matches!(self.how, How::Decided(_) | How::LookedUp)
            || matches!(&self.how, How::NotLookedUp(why) if why == REFUSED)
    }
}

/// Why nothing was looked up, when the user would not have it.
pub(crate) const REFUSED: &str = "you said no";

/// What is worth stopping for: each thing once, and nothing that was settled before.
pub(crate) fn open(voices: Vec<Voice>, settled: &[Settled]) -> Vec<Voice> {
    let mut out: Vec<Voice> = Vec::new();
    for v in voices {
        let known = settled.iter().map(|s| &s.lack).chain(out.iter().map(|o| &o.lack)).any(|l| l.same(&v.lack));
        if !known {
            out.push(v);
        }
    }
    out
}

/// May the user be asked again, after `now` questions at this stop?
pub(crate) fn may_ask(now: usize, settled: &[Settled]) -> bool {
    now < AT_ONCE && settled.iter().filter(|s| s.asked()).count() < IN_ALL
}

/// The request as whoever works from here on reads it.
pub(crate) fn task(request: &str, settled: &[Settled]) -> String {
    let told: Vec<String> = settled.iter().filter_map(Settled::wire).collect();
    if told.is_empty() {
        return request.to_string();
    }
    format!("{request}\n\n{SETTLED}\n{}", Fence::new().wrap("settled", &told.join("\n")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn voice(record: &str) -> Voice {
        Voice { angel: Angel::Gabriel, node: NodeId::Melchior, lack: Lack::read(record).unwrap() }
    }

    fn settled(record: &str, how: How) -> Settled {
        let Voice { angel, node, lack } = voice(record);
        Settled { angel, node, lack, how }
    }

    #[test]
    fn three_words_say_what_is_missing() {
        let lack = Lack::read("decision: what is a mission here? | each run | each file | a | b | c").unwrap();
        let Lack::Decision { question, options } = &lack else { panic!("{lack:?}") };
        assert_eq!((question.as_str(), options.len(), options[0].as_str()), ("what is a mission here?", 4, "each run"));
        assert_eq!(Lack::read("**Web**: the limits of the API"), Some(Lack::Web("the limits of the API".into())));
        assert_eq!(Lack::read("shell: run\u{1b}[2J it"), Some(Lack::Shell("run it".into())));
        let quoted =
            r#"- **decision:** "mission" is nowhere here: a scan? | `hawk runs` or `report` | "each scan" | -"#;
        let Some(Lack::Decision { question, options }) = Lack::read(quoted) else { panic!("{quoted}") };
        assert_eq!(question, r#""mission" is nowhere here: a scan?"#);
        assert_eq!(options, ["`hawk runs` or `report`", "each scan"], "quotes that close on the way stay");
        let open = Lack::read("decision: which name?").unwrap();
        assert!(matches!(open, Lack::Decision { options, .. } if options == ["you decide"]));
        for nothing in ["none", "nothing", "web:", "note: the tests are slow", ""] {
            assert_eq!(Lack::read(nothing), None, "{nothing}");
        }
        let reply = "I changed nothing.\n- LACKS decision: which one? | a | b\n`LACKS web: the price`\nLACKS nothing";
        assert_eq!(declared(reply).len(), 2);
        assert_eq!(list(&serde_json::json!(["web: x", 3, "none"])), [Lack::Web("x".into())]);
    }

    #[test]
    fn an_answer_is_a_number_or_words() {
        let options = vec!["each run".to_string(), "each file".to_string()];
        let q = Question { angel: Angel::Uriel, node: NodeId::Casper, text: "which?".into(), options };
        assert_eq!(q.read(" 2 ").as_deref(), Some("each file"));
        assert_eq!(q.read("both of\nthem").as_deref(), Some("both of them"));
        assert_eq!((q.read("3"), q.read("0"), q.read("  ")), (None, None, None));
    }

    #[test]
    fn the_user_is_asked_a_few_times_and_never_twice() {
        let same = open(vec![voice("web: X"), voice("decision: a? | b"), voice("web: x")], &[]);
        assert_eq!(same.len(), 2);
        let done = [settled("web: x", How::LookedUp)];
        assert_eq!(open(same, &done).len(), 1);
        assert!(may_ask(1, &done) && !may_ask(2, &done), "two at one stop");
        let three = ["a", "b", "c"].map(|q| settled(&format!("decision: {q} | d"), How::Decided("d".into())));
        assert!(may_ask(0, &three[..2]) && !may_ask(0, &three));
        let assumed = [settled("decision: a | d", How::Assumed("d".into()))];
        assert!(may_ask(0, &[&three[..2], &assumed[..]].concat()), "what was assumed was not asked");
    }

    #[test]
    fn what_was_settled_reaches_the_others_as_part_of_the_request() {
        assert_eq!(task("do it", &[settled("web: x", How::LookedUp)]), "do it", "the sources say it");
        let all = [
            settled("decision: what is a mission? | each run", How::Decided("each file".into())),
            settled("decision: which format? | md", How::Assumed("md".into())),
            settled("web: the price", How::NotLookedUp(REFUSED.into())),
            settled("shell: the migration", How::HandedTo(NodeId::Balthasar)),
        ];
        let told = task("do it", &all);
        assert!(told.starts_with("do it\n\nSettled since then: part of the request"), "{told}");
        assert!(told.contains("what is a mission? -> each file\n") && told.contains("which format? -> md (assumed"));
        assert!(told.contains("call it unverified") && told.contains("must be run, not only read: the migration"));
        assert_eq!(all[0].line(), "what is a mission? → each file");
        assert_eq!(all[3].line(), "to be run: the migration → BALTHASAR-2 writes, it has a shell");
    }
}
