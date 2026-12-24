//! What a request wants: an answer, a program run, an earlier work taken up again, or work
//! on the project. The cheapest that is enough comes first: a question does not become a
//! mission, and a program that is there is started, not written.
//!
//! The words are heard twice. Before the model, for what they leave no doubt about
//! ([`Want::sure`]); after it, to hold what it read against them ([`Want::checked`]):
//! whatever a model reads, work that the words speak against does not start, and work that no
//! word speaks for waits for the user's yes.

use crate::course::{self, Course};
use crate::words::{
    ACCOUNTS, AND, ARTICLES, ASKING, BACK, DATA, EXPLAINING, HABIT, KNOWING, LOOKING, MEANT, NEEDS, ONWARD, OUGHT,
    PROGRAM, RUNNING, SHORT, TELLING, TOLD, WORK, YES_OR_NO,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Want {
    /// To know something: somebody reads the project, or the web, and answers.
    Answer,
    /// A program that is there is started with some data: the user says yes to the command.
    Run,
    /// What was begun goes on, and nothing new is asked.
    Resume,
    /// Something is made, tried or examined: a mission.
    Work,
}

impl Want {
    pub const ALL: [Want; 4] = [Want::Answer, Want::Run, Want::Resume, Want::Work];

    /// The name in Metatron's JSON.
    pub fn key(self) -> &'static str {
        match self {
            Want::Answer => "answer",
            Want::Run => "run",
            Want::Resume => "resume",
            Want::Work => "work",
        }
    }

    pub fn from_key(key: &str) -> Option<Want> {
        Want::ALL.into_iter().find(|w| key.trim().eq_ignore_ascii_case(w.key()))
    }

    /// What the words leave no doubt about, whatever a model makes of them. `None`:
    /// somebody has to read it.
    pub fn sure(request: &str) -> Option<Want> {
        let text = request.to_lowercase();
        let said = Said::new(&text);
        if said.goes_on() {
            Some(Want::Resume)
        } else if said.shows_a_run() {
            Some(Want::Run)
        } else if said.only_asks() || said.yes_or_no() {
            Some(Want::Answer)
        } else if said.runs() {
            Some(Want::Run)
        } else {
            let work = said.invites() || said.audits() || said.writes_it_down() || Course::sure(&text).is_some();
            work.then_some(Want::Work)
        }
    }

    /// What a model read, held against the words. A run starts something, an earlier work goes
    /// on without a wish for something new, and work is not put as a question. `work`: the user
    /// has said that it is one (`:mission`), so only a question is not.
    ///
    /// The flag says that no word bears it out: then it is work only if the user says so.
    pub fn checked(self, request: &str, work: bool) -> (Want, bool) {
        let text = request.to_lowercase();
        let said = Said::new(&text);
        let asked = said.is_asked();
        if work {
            return match self {
                _ if asked => (Want::Answer, false),
                Want::Run if said.starts() && !said.changes_too() => (Want::Run, false),
                Want::Resume if !said.wishes() => (Want::Resume, false),
                _ => (Want::Work, false),
            };
        }
        match self {
            Want::Run if !asked && said.starts() && !said.changes_too() => (Want::Run, false),
            Want::Resume if !said.wishes() => (Want::Resume, false),
            _ if asked || said.wants_to_know() => (Want::Answer, false),
            // `scan example.com with every module`: data to work on, and nothing to change.
            Want::Work if said.has_a_datum() && !said.wishes() => {
                (if said.starts() { Want::Run } else { Want::Answer }, false)
            }
            Want::Answer if !said.wishes_for_a_thing() => (Want::Answer, false),
            _ if said.asks_for_work() => (Want::Work, self == Want::Answer),
            // Said to be a run or an earlier work, and it is neither: the first step.
            Want::Run | Want::Resume => (Want::Answer, false),
            _ => (Want::Work, true),
        }
    }
}

/// What the user typed of a request, without what they pasted over several lines: a terminal
/// or an error is what the request is about, and does not say what is wanted. All of it when
/// nothing else was typed.
pub fn own_words(request: &str, pasted: &[String]) -> String {
    let mut own = request.to_string();
    for p in pasted.iter().map(|p| p.trim()).filter(|p| p.contains('\n')) {
        own = own.replace(p, "\n");
    }
    let own = own.trim();
    if own.chars().any(char::is_alphanumeric) { own.to_string() } else { request.to_string() }
}

/// The words of a request, in lowercase.
struct Said<'a> {
    text: &'a str,
    all: Vec<&'a str>,
    /// How many polite words come before what is said.
    polite: usize,
}

impl<'a> Said<'a> {
    fn new(text: &'a str) -> Said<'a> {
        let all: Vec<&str> = course::words(text).collect();
        let polite = all.iter().take_while(|w| course::POLITE.contains(w)).count();
        Said { text, all, polite }
    }

    /// From the first word that says something.
    fn open(&self) -> &[&'a str] {
        &self.all[self.polite..]
    }

    /// The `i`-th of those words, or nothing.
    fn at(&self, i: usize) -> &'a str {
        self.open().get(i).copied().unwrap_or_default()
    }

    fn any(&self, words: &[&str]) -> bool {
        self.all.iter().any(|w| words.contains(w))
    }

    fn has_a_datum(&self) -> bool {
        names_a_datum(self.text)
    }

    // ── what a model may have missed ─────────────────────────────────────

    /// Does it ask for something to be made, or say that something is not as it ought to be?
    fn wishes(&self) -> bool {
        self.any(&NEEDS) || self.any(&OUGHT) || self.all.iter().any(|w| course::makes(w))
    }

    /// `mi serve una pagina che…`, `the report should list the sources`: not `I need to
    /// understand it`, nor `vorrei un consiglio`.
    fn wishes_for_a_thing(&self) -> bool {
        let next = |i: usize| self.all[i + 1..].iter().find(|w| !ARTICLES.contains(w)).copied().unwrap_or_default();
        self.all.iter().enumerate().any(|(i, w)| {
            // `Devo`, `I should`: what the user has to do is not for magi.
            let mine = i > 0 && ["i", "we", "io"].contains(&self.all[i - 1]);
            (NEEDS.contains(w) && !TOLD.contains(&next(i)) && !KNOWING.contains(&next(i)))
                || (OUGHT.contains(w) && !mine && !KNOWING.contains(&next(i)))
        })
    }

    /// Does any word ask for work?
    fn asks_for_work(&self) -> bool {
        const DOING: [&str; 7] = ["make", "rendi", "metti", "mettici", "fai", "fammi", "facciamo"];
        // Orders to look into something, and to do things another way.
        const ORDERS: [&str; 16] = [
            "examine",
            "analyze",
            "analyse",
            "inspect",
            "evaluate",
            "look",
            "find",
            "search",
            "switch",
            "using",
            "esamina",
            "analizza",
            "ispeziona",
            "valuta",
            "cerca",
            "trova",
        ];
        // `fammi una pagina`, `make the scan faster`; not `fammi un esempio` nor `fammi un giro
        // di prova`.
        const ONCE: [&str; 8] = ["giro", "prova", "test", "tests", "scansione", "scan", "ricerca", "search"];
        let does = self.all.iter().enumerate().any(|(i, w)| {
            let what = || self.all[i + 1..].iter().find(|w| !ARTICLES.contains(w)).copied().unwrap_or_default();
            let the = self.all.get(i + 1).is_some_and(|w| course::DEFINITE.contains(w));
            let told = || TOLD.contains(&what()) || KNOWING.contains(&what());
            DOING.contains(w) && !told() && (the || !ONCE.contains(&what()))
        });
        // `try the export`, not `prova a cercare luna42`; `run the benchmark` may be a run.
        let infinitive = |w: &str| ["are", "ere", "ire"].iter().any(|e| w.ends_with(e));
        let tries = match self.all.iter().position(|w| course::TRYING.contains(w)) {
            Some(i) => !self.all.get(i + 2).is_some_and(|w| infinitive(w)),
            None => course::tries(self.text) && !is_one_of(&RUNNING, self.at(0)),
        };
        // `complete the documentation of…`: something is left to do, and it is said what.
        let left = onward(self.open())
            .and_then(|rest| rest.iter().find(|w| !ARTICLES.contains(w) && !course::DEFINITE.contains(w)));
        let left = left.is_some_and(|w| ![&BACK[..], &WORK, &AND].iter().any(|l| l.contains(w)));
        does || self.wishes()
            || tries
            || left
            || self.any(&ORDERS)
            || self.any(&HABIT)
            || course::examines(self.text)
            || course::judges(self.text)
    }

    /// `non ho capito a cosa serve`, `I want to know…`, `elenca i moduli`: told, whatever else
    /// is said, unless something is to change too.
    fn wants_to_know(&self) -> bool {
        let told = [&EXPLAINING[..], &TELLING].iter().any(|l| l.contains(&self.at(0))) && !into_a_file(self.open());
        (told || self.any(&KNOWING)) && !self.all.iter().any(|w| course::makes(w)) && !course::examines(self.text)
    }

    /// Is it put as a question? A polite request (`can you add…?`) is not one, nor is a
    /// complaint (`when I run it, it crashes`).
    fn is_asked(&self) -> bool {
        // `mi fai una pagina?`, `it is broken, can you fix it?`: asked for, not about.
        let does = ["fai", "fammi", "make"].contains(&self.at(0)) || course::makes(self.at(0));
        let requests = course::REQUESTS.iter().any(|r| self.text.contains(r));
        self.only_asks() || (course::asks(self.text) && !does && !requests && !proposes(self.open()))
    }

    /// Does any word start something, or give it something to work on?
    fn starts(&self) -> bool {
        let starts = |w: &&str| is_one_of(&RUNNING, w) || is_one_of(&course::TRYING, w) || PROGRAM.contains(w);
        !self.any(&HABIT) && (self.has_a_datum() || self.all.iter().any(starts))
    }

    // ── what leaves no doubt ─────────────────────────────────────────────

    /// `go on`, `riprendi da dove eri rimasto`, `non fermarti, vai avanti`, `fin quando non
    /// riesci a continuare la missione`.
    fn goes_on(&self) -> bool {
        let back = |w: &&str| BACK.contains(w) || WORK.contains(w) || course::POLITE.contains(w);
        let (mut goes, mut more) = (false, false);
        for clause in sentences(self.text).flat_map(|s| s.split(',')) {
            let clause = Said::new(clause);
            let w = clause.open();
            let short = w.len() == 1 && SHORT.contains(&w[0]);
            if ["go", "vai"].contains(&w.join(" ").as_str())
                || onward(w).is_some_and(|rest| rest.iter().all(back) && !short)
            {
                goes = true;
                continue;
            }
            // Next to it, only a word or two that ask for nothing (`yes`, `do not stop`).
            let order = |x: &&str| is_one_of(&RUNNING, x) || is_one_of(&course::TRYING, x);
            more |= w.len() > 3 || clause.wishes() || w.iter().any(order);
        }
        if goes && !more {
            return true;
        }
        // Said on the way, about the work itself.
        let said = |w: &&str| ONWARD[..MEANT].contains(w);
        let named = |i: usize| self.all[i..].iter().take(4).any(|w| WORK.contains(w));
        self.all.iter().position(said).is_some_and(named) && !self.all.iter().any(|w| course::makes(w))
    }

    /// Every sentence that asks for something asks to know: how, what, why. Not `why don't you
    /// add…?`, nor `explain it and fix it`, nor `what is wrong? repair it`. Without a question
    /// mark only `tell me what…` and `explain…` are sure: `when I run it, it crashes` tells.
    fn only_asks(&self) -> bool {
        let mut asked = false;
        for s in sentences(self.text) {
            let w: Vec<&str> = course::words(s).filter(|w| !course::POLITE.contains(w)).collect();
            let Some(mut first) = w.first().copied() else { continue };
            // `tell me how…`, `dimmi perché…`, `che cosa…`.
            let lead = match (first, w.get(1).copied()) {
                // `show me what it finds on example.org` may well be a run.
                ("show" | "mostrami", _) if names_a_datum(s) => return false,
                ("tell" | "show", Some("me")) => 2,
                ("dimmi" | "che" | "mostrami", Some(_)) => 1,
                _ => 0,
            };
            first = w.get(lead).copied().unwrap_or_default();
            let and_more = w.windows(2).any(|p| AND.contains(&p[0]) && course::makes(p[1]));
            if proposes(&w[lead.min(w.len())..]) || and_more || (EXPLAINING.contains(&first) && into_a_file(&w)) {
                return false;
            }
            // `tell me if it is worth it`; not whether it works, which is to be tried.
            let whether = lead > 0 && ["if", "whether", "se"].contains(&first) && !course::examines(s);
            let whether = whether && !course::doubts(&format!("{s}?"));
            let is_question = whether || (ASKING.contains(&first) && (s.ends_with('?') || lead > 0));
            let more = [&ASKING[..], &course::TRYING, &RUNNING].iter().any(|l| l.contains(&first));
            if is_question || EXPLAINING.contains(&first) {
                asked = true;
            } else if more || w.iter().any(|x| course::makes(x)) {
                return false;
            }
        }
        asked
    }

    /// `is there a way to change the folder?`, `serve una chiave?`: one question about how
    /// things are. Not whether something really works, nor whether it is safe from others:
    /// those are tried and examined, not told.
    fn yes_or_no(&self) -> bool {
        let text = self.text;
        // `sono sicuro che è rotto, lo sistemi?` tells something and then asks for a change.
        let one = text.trim_end().ends_with('?') && !text.contains(',') && sentences(text).count() == 1;
        let can_i = self.at(0) == "i" && ["can", "could"].contains(&self.all[0]);
        let asks = can_i || (YES_OR_NO.contains(&self.at(0)) && !["you", "we"].contains(&self.at(1)));
        one && asks && !course::doubts(text) && !course::examines(text)
    }

    /// `mostrami cosa trova su example.org`, `tell me what comes out of example.com`: what the
    /// program finds, not what one knows of it.
    fn shows_a_run(&self) -> bool {
        const FINDS: [&str; 5] = ["finds", "comes", "trova", "trovi", "esce"];
        let open = self.open();
        let shows = matches!(open, ["show" | "tell" | "mostrami" | "dimmi", ..] | ["fammi", "vedere", ..]);
        let what = open.iter().take(4).position(|w| ["what", "cosa", "quello"].contains(w));
        let found = what.is_some_and(|i| open[i..].iter().take(5).any(|w| FINDS.contains(w)));
        shows && found && self.has_a_datum()
    }

    /// `run the script`, `try the scanner on 192.0.2.10`, `testa con username luna42`: a program
    /// that is there, started with some data. Not a part of it that is put to the test, and not
    /// when something must change too; an account of the run is what comes out of it.
    fn runs(&self) -> bool {
        const ONTO: [&str; 10] = ["with", "con", "on", "su", "sul", "sulla", "using", "usando", "of", "di"];
        let (open, w) = (self.open(), |i: usize| self.at(i));
        let repeated = open.iter().any(|x| HABIT.contains(x) || ["when", "quando"].contains(x));
        if course::examines(self.text) || self.changes_too() || repeated {
            return false;
        }
        let datum = self.has_a_datum();
        let does = ["fai", "fammi", "facciamo", "do", "make"].contains(&w(0));
        // The program itself, or a file that is one: `run backup.sh`.
        let script =
            || self.text.split_whitespace().any(|x| [".sh", ".py", ".js", ".rb"].iter().any(|e| x.ends_with(e)));
        let named = |from: usize| open.iter().skip(from).take(3).any(|x| PROGRAM.contains(x)) || script();
        if is_one_of(&RUNNING, w(0)) {
            // `lancialo` says it all; `start using ruff` starts nothing.
            return datum || !RUNNING.contains(&w(0)) || named(1);
        }
        if does && ["partire", "girare"].contains(&w(1)) {
            return datum || named(2);
        }
        // `a test run with luna42`, `un giro di prova`: a run, whatever the data look like.
        const TRIAL: [&[&str]; 4] = [&["giro", "di", "prova"], &["test", "run"], &["trial", "run"], &["dry", "run"]];
        let trial =
            (1..open.len()).take(3).find_map(|i| TRIAL.iter().find(|t| open[i..].starts_with(t)).map(|t| i + t.len()));
        if does && trial.is_some_and(|i| w(i).is_empty() || ONTO[..8].contains(&w(i))) {
            return true;
        }
        // `cerca informazioni su luna42 con il programma`.
        let through = (2..open.len()).any(|i| {
            ["with", "using", "con", "usando"].contains(&open[i])
                && ["the", "this", "my", "our", "il", "lo", "la", "questo", "mio"].contains(&w(i + 1))
                && PROGRAM.contains(&w(i + 2))
                && !["test", "tests", "suite"].contains(&w(i + 2))
                && ["", "and", "e"].contains(&w(i + 3))
        });
        if LOOKING.contains(&w(0)) && through {
            return true;
        }
        let given = |i: usize| ONTO[..8].contains(&w(i)) && open.iter().skip(i + 1).take(3).any(|x| DATA.contains(x));
        if is_one_of(&course::TRYING, w(0)) {
            let program = (1..4).any(|i| PROGRAM.contains(&w(i)));
            return datum || given(1) || (program && (2..6).any(given));
        }
        // `fai dei test con un cognome`, `fai una scansione di example.net`: the noun, for the
        // same thing.
        let noun = |of: &[&str]| (1..4).find(|i| does && of.contains(&w(*i)));
        let tries = noun(&["test", "tests", "prova", "prove", "try", "giro"]);
        let looks = noun(&["scan", "scansione", "search", "ricerca", "run"]).is_some();
        tries.is_some_and(|i| datum || given(i + 1) || given(i + 2)) || (looks && datum)
    }

    /// Is something to be made besides running? `and write a report` tells what came out.
    fn changes_too(&self) -> bool {
        let open = self.open();
        open.iter().enumerate().skip(1).any(|(i, w)| {
            course::makes(w) && !open.iter().skip(i + 1).take(3).any(|x| ACCOUNTS.contains(x) || *x == "nothing")
        })
    }

    /// `why don't you add a --quiet option?`: said to magi, it is a request. (`Perché non crea
    /// la cartella?` may be about the program.)
    fn invites(&self) -> bool {
        matches!(self.open(), ["why", "don", "t", "you" | "we", verb, ..] if course::makes(verb))
    }

    /// `fai un audit`, `controlla la sicurezza dell'export`, `look for vulnerabilities`: an
    /// audit, called by its name. `Look for security news` is not one.
    fn audits(&self) -> bool {
        const DOING: [&str; 21] = [
            "do",
            "make",
            "run",
            "start",
            "check",
            "verify",
            "test",
            "assess",
            "examine",
            "analyze",
            "fai",
            "fammi",
            "esegui",
            "lancia",
            "avvia",
            "controlla",
            "verifica",
            "testa",
            "valuta",
            "esamina",
            "analizza",
        ];
        const SEEKING: [&str; 5] = ["look", "find", "search", "cerca", "trova"];
        const GLUE: [&str; 15] =
            ["the", "a", "an", "for", "if", "there", "are", "any", "la", "le", "un", "una", "se", "ci", "sono"];
        let first = self.at(0);
        let named = self.open().iter().skip(1).find(|w| !GLUE.contains(w)).copied().unwrap_or_default();
        let holes = |w: &str| ["vulnerab", "exploit", "hole", "falle", "falla"].iter().any(|s| w.starts_with(s));
        let itself =
            ["audit", "review", "revisiona", "pentest"].contains(&first) && course::DEFINITE.contains(&self.at(1));
        let sought = (DOING.contains(&first) && (course::examines(named) || holes(named)))
            || (SEEKING.contains(&first) && holes(named));
        let told = self.text.trim_end().ends_with('?') || self.has_a_datum() || self.changes_too();
        (itself || sought) && !told
    }

    /// `explain in the README how…`: an explanation that is to stay is written.
    fn writes_it_down(&self) -> bool {
        // `in the file menu.py` and `in the page` may just as well say where the thing is.
        let place = ["file", "page", "pagina", "comments", "commenti"];
        EXPLAINING.contains(&self.at(0)) && into_a_file(self.open()) && !self.any(&place)
    }
}

/// `how about…`, `why don't you add…`: something to do, put as a question.
fn proposes(w: &[&str]) -> bool {
    match (w.first().copied().unwrap_or_default(), w.get(1).copied().unwrap_or_default()) {
        ("how" | "what", "about") => true,
        ("why" | "perché" | "perche", "not" | "don" | "non") => w.iter().any(|x| course::makes(x)),
        _ => false,
    }
}

/// `go on with the tests`: what comes after the word that says to go on, if one opens it.
fn onward<'a, 'b>(open: &'a [&'b str]) -> Option<&'a [&'b str]> {
    const PAIRS: [[&str; 2]; 6] =
        [["go", "on"], ["go", "ahead"], ["carry", "on"], ["keep", "going"], ["vai", "avanti"], ["vai", "pure"]];
    match open {
        [first, rest @ ..] if ONWARD.contains(first) => Some(rest),
        [a, b, rest @ ..] if PAIRS.contains(&[*a, *b]) => Some(rest),
        _ => None,
    }
}

/// The sentences of a request.
fn sentences(text: &str) -> impl Iterator<Item = &str> {
    text.split_inclusive(['?', '!', '\n', ';']).flat_map(|s| s.split(". ")).map(str::trim).filter(|s| !s.is_empty())
}

/// `explain in the README how…`: the answer is to be written somewhere.
fn into_a_file(w: &[&str]) -> bool {
    const INTO: [&str; 7] = ["in", "into", "nel", "nella", "nei", "su", "sul"];
    const PLACES: [&str; 16] = [
        "readme",
        "docs",
        "doc",
        "documentation",
        "documentazione",
        "document",
        "documento",
        "file",
        "page",
        "pagina",
        "wiki",
        "manual",
        "manuale",
        "comments",
        "commenti",
        "docstring",
    ];
    (0..w.len()).any(|i| INTO.contains(&w[i]) && w.iter().skip(i + 1).take(2).any(|x| PLACES.contains(x)))
}

/// Is `word` one of `verbs`, as it is (`lancia`) or with its pronoun (`lancialo`)?
fn is_one_of(verbs: &[&str], word: &str) -> bool {
    let bare = |p: &&str| word.strip_suffix(p).is_some_and(|w| verbs.contains(&w));
    verbs.contains(&word) || ["lo", "la", "li", "le", "mi", "melo"].iter().any(bare)
}

/// Is there an address, a domain or a link in it? A file name is not a domain.
fn names_a_datum(text: &str) -> bool {
    const FILES: [&str; 32] = [
        "rs", "py", "js", "ts", "tsx", "jsx", "md", "txt", "json", "toml", "yaml", "yml", "html", "css", "sh", "go",
        "c", "h", "cpp", "java", "rb", "php", "sql", "db", "csv", "pdf", "png", "jpg", "log", "lock", "cfg", "ini",
    ];
    text.split(|c: char| c.is_whitespace() || "\"'(),;<>".contains(c)).any(|word| {
        let word = word.trim_end_matches(['.', '?', '!', ':']);
        if word.contains("://") || word.parse::<std::net::IpAddr>().is_ok() {
            return true;
        }
        let host = word.rsplit('@').next().unwrap_or(word);
        let labels: Vec<&str> = host.split('.').collect();
        let named = labels.len() > 1
            && labels.iter().all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
        let end = labels.last().copied().unwrap_or_default();
        named && end.len() > 1 && end.chars().all(|c| c.is_ascii_lowercase()) && !FILES.contains(&end)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The requests of the trial, each with the wants that are right.
    fn phrases() -> impl Iterator<Item = (Vec<Want>, &'static str)> {
        let lines = include_str!("../phrases.tsv").lines().filter(|l| !l.starts_with('#'));
        let want = |name: &str| Want::from_key(name).unwrap_or_else(|| panic!("{name}: not a want"));
        lines.map(|l| l.split_once('\t').unwrap()).map(move |(wants, r)| (wants.split('/').map(want).collect(), r))
    }

    #[test]
    fn sure_words_are_never_wrong() {
        let (mut wrong, mut left) = (Vec::new(), Vec::new());
        for (right, request) in phrases() {
            match Want::sure(request) {
                Some(w) if !right.contains(&w) => wrong.push(format!("{w:?} · {request}")),
                Some(_) => {}
                None => left.push(format!("{:?} · {request}", right[0])),
            }
        }
        println!("left to a model: {} of {} {left:#?}", left.len(), phrases().count());
        assert!(wrong.is_empty(), "wrong: {wrong:#?}");
    }

    /// The promise of the entrance: a model that is always wrong may cost the user a key, never
    /// a mission.
    #[test]
    fn no_reading_starts_work_that_nobody_asked_for() {
        let mut wrong = Vec::new();
        for (right, request) in phrases().filter(|(_, request)| Want::sure(request).is_none()) {
            for read in Want::ALL {
                let (want, doubtful) = read.checked(request, false);
                if want == Want::Work && !doubtful && !right.contains(&Want::Work) {
                    wrong.push(format!("read as {read:?} · {request}"));
                }
            }
        }
        assert!(wrong.is_empty(), "work nobody asked for: {wrong:#?}");
    }

    #[test]
    fn work_that_a_model_reads_is_not_lost() {
        for (_, request) in phrases().filter(|(right, _)| right == &[Want::Work]) {
            assert_eq!(Want::Work.checked(request, false).0, Want::Work, "{request}");
            // Whatever a model makes of it, the word `:mission` keeps it one.
            assert_eq!(Want::Answer.checked(request, true), (Want::Work, false), "{request}");
        }
    }

    #[test]
    fn what_was_pasted_does_not_say_what_is_wanted() {
        let terminal = "~/work\n› tool\nWhat do you want to look for? 1 person 2 site\nScan 1: done\nRelated (0)";
        let pasted = [terminal.to_string(), "luna42".to_string()];
        let own = |typed: &str| own_words(&format!("{terminal} {typed}"), &pasted);
        let run = own("fai dei test con l'username luna42 e preparami una sintesi in markdown");
        assert!(run.starts_with("fai dei test") && run.contains("luna42"), "a word that was pasted stays: {run}");
        assert_eq!(Want::sure(&run), Some(Want::Run));
        assert_eq!(Want::sure(&own("perché?")), Some(Want::Answer));
        assert_eq!(Want::Work.checked(&own("sistemalo"), false), (Want::Work, false));
        assert_eq!(own(" ?"), format!("{terminal}  ?"), "nothing was typed: all of it is the request");
        assert_eq!(own_words("why is it slow?", &[]), "why is it slow?");
    }

    #[test]
    fn a_model_is_held_against_the_words() {
        let read = |w: Want, request: &str| w.checked(request, false);
        assert_eq!(read(Want::Work, "non capisco il menu"), (Want::Answer, false), "they want to understand");
        assert_eq!(read(Want::Work, "raddoppia il timeout"), (Want::Work, true), "no list knows every verb");
        assert_eq!(read(Want::Answer, "mi serve una pagina con lo storico"), (Want::Work, true), "it is not there");
        assert_eq!(read(Want::Answer, "mi serve un consiglio sui nomi"), (Want::Answer, false));
        assert_eq!(read(Want::Run, "run the linter and fix what it reports"), (Want::Work, false));
        assert_eq!(read(Want::Run, "mi serve una pagina con lo storico"), (Want::Work, false), "nothing is started");
        assert_eq!(read(Want::Run, "che comando devo lanciare?"), (Want::Answer, false));
        assert_eq!(read(Want::Work, "scan example.com with every module"), (Want::Run, false));
        assert_eq!(read(Want::Resume, "the user should be able to continue a scan"), (Want::Work, false));
        assert_eq!(read(Want::Resume, "pick up where you left off"), (Want::Resume, false));
        assert_eq!(Want::Answer.checked("why is it slow?", true), (Want::Answer, false), "a question stays one");
    }
}
