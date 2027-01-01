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
//! - `want`: what a request wants at all: an answer, a program run, or a mission; `words`: the
//!   words it listens for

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
mod want;
mod wipe;
mod words;
mod writes;

pub use course::Course;
pub use errand::{GitErrand, git_errand};
pub use guards::guards_the_user;
pub use paths::{autorun, npm_lifecycle, secret_file};
pub use privacy::{dictates_ruling, exfiltration, injection, redact, redact_code, redact_prose, secrets_in_code};
pub use risk::{Risk, RiskClass, assess};
pub use want::{Want, own_words};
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
    /// `:answer words`: to an archangel that has asked something.
    Answer(String),
    /// `:goal what`: something to get to in several missions; alone, `skip` or `drop`, about
    /// the one there is.
    Goal(String),
    /// `:missed words`: magi took a request for something else.
    Missed(String),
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
    if let Some(said) = after(":answer") {
        return Intent::Answer(said);
    }
    if let Some(goal) = after(":goal") {
        return Intent::Goal(goal);
    }
    if let Some(said) = after(":missed") {
        return Intent::Missed(said);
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
        assert!(matches!(classify(":answer don't"), Intent::Answer(r) if r == "don't"));
        assert!(matches!(classify(":goal a site: 1. it's 2. x"), Intent::Goal(r) if r.starts_with("a site")));
        assert!(matches!(classify(":missed it's not that"), Intent::Missed(r) if r == "it's not that"));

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
}
