//! The router: decides whether a line is a command, a question for the council or a
//! risky command that needs a vote.
//!
//! - [`lexer`]: reads shell syntax (quotes, separators, `$(…)`)
//! - `risk`: classifies dangerous commands
//! - `indirect`: what a command runs in other clothes (variables, `echo … | sh`), or unseen
//! - `code`: programs written on the line (`python3 -c '…'`)
//! - `tools`: what each program destroys by itself (disks, databases, the cloud)
//! - `files`: the places where writing matters; `writes`: what a command writes there
//! - `git`: what throws away work or the history of others
//! - `cron`: the jobs a line schedules, judged like typed commands
//! - `privacy`: redacts secrets, recognises exfiltration and injection
//! - `paths`: the files that run code by themselves (CI, hooks, build scripts)
//! - `wipe`: code that deletes outside the project
//! - `guards`: the files of magi that guard the user
//! - `errand`: requests that are only for git: commit, push, make the remote
//! - `course`: what a mission is for: to make, to test or to audit something

mod code;
mod course;
mod cron;
mod errand;
mod files;
mod git;
mod guards;
mod indirect;
pub mod lexer;
mod paths;
mod privacy;
mod risk;
mod tools;
mod wipe;
mod writes;

pub use course::Course;
pub use errand::{GitErrand, git_errand};
pub use guards::guards_the_user;
pub use paths::{autorun, npm_lifecycle, secret_file};
pub use privacy::{dictates_ruling, exfiltration, injection, redact, redact_code, redact_prose, secrets_in_code};
pub use risk::{Risk, RiskClass, assess};
pub use wipe::wipes_outside;

#[derive(Debug, Clone)]
pub enum Intent {
    Empty,
    /// `?question`: no command starts with a question mark. `??` too.
    Ask(String),
    /// `!cmd`: direct execution, no check by the council.
    Bypass(String),
    /// `:mission request`: done by the archangels in a copy, approved by the user.
    /// `:test` and `:audit` say the course too; alone, they are about the whole project.
    /// The text stays whole (no lexer: the apostrophe in "don't" is not an open quote).
    Mission {
        brief: String,
        course: Option<Course>,
    },
    /// `:base request`: a mission on magi's own source; alone, on what went wrong so far.
    Base(String),
    /// `:dispatch request`: Metatron's analysis alone, without starting anything.
    Dispatch(String),
    /// `:note fact`: written for whoever works on this project next. `:prefer wish` is the user's
    /// `own`, for every project.
    Note {
        text: String,
        own: bool,
    },
    /// `:notes [words]`: what is remembered.
    Notes(String),
    Shell {
        cmd: String,
        risk: Option<Risk>,
    },
}

pub fn classify(input: &str) -> Intent {
    let s = input.trim();
    if s.is_empty() {
        return Intent::Empty;
    }
    if let Some(q) = s.strip_prefix('?') {
        return Intent::Ask(q.trim_start_matches('?').trim().to_string());
    }
    // As in vim, from the first letter to the whole word: `:m`, `:mis`, `:mission`.
    let after = |word: &str| {
        let (typed, rest) = s.split_once(char::is_whitespace).unwrap_or((s, ""));
        (typed.len() > 1 && word.starts_with(typed)).then(|| rest.trim().to_string())
    };
    if let Some(brief) = after(":missione") {
        return Intent::Mission { brief, course: None };
    }
    for (word, course) in [(":test", Course::Test), (":audit", Course::Audit)] {
        if let Some(brief) = after(word) {
            return Intent::Mission { brief: whole(course, brief), course: Some(course) };
        }
    }
    if let Some(request) = after(":base") {
        return Intent::Base(request);
    }
    if let Some(request) = after(":dispatch") {
        return Intent::Dispatch(request);
    }
    // Their text is free: a shell would choke on an apostrophe.
    for (word, own) in [(":note", false), (":prefer", true)] {
        if let Some(text) = after(word) {
            return Intent::Note { text, own };
        }
    }
    if let Some(words) = after(":notes") {
        return Intent::Notes(words);
    }
    if let Some(c) = s.strip_prefix('!') {
        return Intent::Bypass(c.trim().to_string());
    }
    Intent::Shell { cmd: s.to_string(), risk: assess(s) }
}

/// What `:test` and `:audit` are asked: without words, the whole project.
pub fn whole(course: Course, brief: String) -> String {
    match course {
        Course::Test if brief.is_empty() => "Test the whole project".into(),
        Course::Audit if brief.is_empty() => "Audit the security of the whole project".into(),
        _ => brief,
    }
}

/// A question that actually asks for code to be written: better a mission.
pub fn looks_like_work(q: &str) -> bool {
    const VERBS: [&str; 17] = [
        "create",
        "write",
        "implement",
        "add",
        "build",
        "generate",
        "develop",
        "crea",
        "scrivi",
        "implementa",
        "aggiungi",
        "costruisci",
        "genera",
        "sviluppa",
        "realizza",
        "rifattorizza",
        "refactor",
    ];
    let first = q.split_whitespace().next().unwrap_or("").to_lowercase();
    VERBS.iter().any(|v| first.starts_with(v))
}

/// A heuristic estimate of how much reasoning a question needs (0–1).
pub fn complexity(q: &str) -> f32 {
    const HARD: [&str; 22] = [
        "design",
        "compare",
        "fails",
        "optimi",
        "implement",
        "analy",
        "perché",
        "perche",
        "why",
        "debug",
        "progetta",
        "architettura",
        "refactor",
        "confronta",
        "fallisce",
        "errore",
        "error",
        "bug",
        "ottimizza",
        "scrivi",
        "implementa",
        "analizza",
    ];
    const EASY: [&str; 13] = [
        "what is",
        "how do i",
        "command to",
        "syntax",
        "which command",
        "cos'è",
        "come si",
        "comando per",
        "sintassi",
        "flag",
        "quale comando",
        "come faccio",
        "elenca",
    ];
    let lower = q.to_lowercase();
    let mut score = 0.3 + (q.chars().count() as f32 / 300.0).min(0.25);
    if HARD.iter().any(|k| lower.contains(k)) {
        score += 0.3;
    }
    if EASY.iter().any(|k| lower.contains(k)) {
        score -= 0.2;
    }
    score.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intents() {
        assert!(matches!(classify("?? why?"), Intent::Ask(q) if q == "why?"));
        for line in ["? hello", "?hello", "??hello"] {
            assert!(matches!(classify(line), Intent::Ask(q) if q == "hello"), "{line}");
        }
        assert!(matches!(classify("!rm -rf x"), Intent::Bypass(_)));
        assert!(matches!(classify("   "), Intent::Empty));
        assert!(matches!(classify("rm -rf ./x"), Intent::Shell { risk: Some(_), .. }));
        assert!(matches!(classify(":missions"), Intent::Shell { .. }));
    }

    #[test]
    fn missions_say_their_course_when_the_word_does() {
        let mission = |line: &str| match classify(line) {
            Intent::Mission { brief, course } => (brief, course),
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(mission(":mission don't split this"), ("don't split this".into(), None));
        assert_eq!(mission(":mission   x"), ("x".into(), None));
        assert_eq!(mission(":missione"), (String::new(), None));
        assert_eq!(mission(":test the parser"), ("the parser".into(), Some(Course::Test)));
        assert_eq!(mission(":audit"), ("Audit the security of the whole project".into(), Some(Course::Audit)));
        assert!(matches!(classify(":base"), Intent::Base(r) if r.is_empty()));
        assert!(matches!(classify(":dispatch build it"), Intent::Dispatch(r) if r == "build it"));
        assert!(matches!(classify(":tests"), Intent::Shell { .. }), "nothing after the word");
    }

    #[test]
    fn a_letter_is_enough_as_in_vim() {
        let mission = |line: &str| match classify(line) {
            Intent::Mission { brief, course } => (brief, course),
            other => panic!("{line}: {other:?}"),
        };
        for line in [":m don't split this", ":mis don't split this", ":mission don't split this"] {
            assert_eq!(mission(line), ("don't split this".into(), None));
        }
        assert_eq!(mission(":t the parser"), ("the parser".into(), Some(Course::Test)));
        assert_eq!(mission(":a"), mission(":audit"), "alone too");
        assert!(matches!(classify(":b fix it"), Intent::Base(r) if r == "fix it"));
        assert!(matches!(classify(":d build it"), Intent::Dispatch(r) if r == "build it"));
        // The shell's own `:`, the other commands, and what is only like them.
        for line in [": > log.txt", ":", ":missions", ":angels", ":tx", ":mx y", "m x"] {
            assert!(matches!(classify(line), Intent::Shell { .. }), "{line}");
        }
    }

    #[test]
    fn notes_are_free_text() {
        let note = |line: &str| match classify(line) {
            Intent::Note { text, own } => (text, own),
            other => panic!("{line}: {other:?}"),
        };
        assert_eq!(note(":note don't use floats"), ("don't use floats".into(), false));
        assert_eq!(note(":n l'ordine conta"), ("l'ordine conta".into(), false));
        assert_eq!(note(":p tabs, not spaces"), ("tabs, not spaces".into(), true));
        assert_eq!(note(":prefer"), (String::new(), true));
        assert!(matches!(classify(":notes"), Intent::Notes(w) if w.is_empty()));
        assert!(matches!(classify(":notes l'ordine"), Intent::Notes(w) if w == "l'ordine"));
        for line in [":nodes", ":nodi", ":preferences"] {
            assert!(matches!(classify(line), Intent::Shell { .. }), "{line}");
        }
    }

    #[test]
    fn work_requests_are_recognised() {
        assert!(looks_like_work("build a web app for notes"));
        assert!(!looks_like_work("how do I create a branch?"));
        // Requests in Italian are recognised too.
        assert!(looks_like_work("crea una webapp per le note"));
        assert!(looks_like_work("Aggiungi i test al parser"));
        assert!(!looks_like_work("come si crea un branch?"));
        assert!(!looks_like_work("perché fallisce il build?"));
    }

    #[test]
    fn complexity_routes() {
        assert!(complexity("why does the router test fail?") >= 0.6);
        assert!(complexity("command to list the hidden files") < 0.6);
        assert!(complexity("perché fallisce il test del router?") >= 0.6);
        assert!(complexity("comando per elencare i file nascosti") < 0.6);
    }
}
