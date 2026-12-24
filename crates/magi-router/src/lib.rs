//! The router: decides whether a line is a command, a question for the council or a
//! risky command that needs a vote.
//!
//! - [`lexer`]: reads shell syntax (quotes, separators, `$(…)`)
//! - `risk`: classifies dangerous commands
//! - `cron`: the jobs a line schedules, judged like typed commands
//! - `privacy`: redacts secrets, recognises exfiltration and injection
//! - `paths`: the files that run code by themselves (CI, hooks, build scripts)
//! - `wipe`: code that deletes outside the project
//! - `guards`: the files of magi that guard the user
//! - `errand`: requests that are only for git: commit, push, make the remote
//! - `course`: what a mission is for: to make, to test or to audit something
//! - `want`: what a request wants at all: an answer, a program run, or a mission; `words`: the
//!   words it listens for

mod course;
mod cron;
mod errand;
mod guards;
pub mod lexer;
mod paths;
mod privacy;
mod risk;
mod want;
mod wipe;
mod words;

pub use course::Course;
pub use errand::{GitErrand, git_errand};
pub use guards::guards_the_user;
pub use paths::{autorun, npm_lifecycle, secret_file};
pub use privacy::{dictates_ruling, exfiltration, injection, redact, redact_code, secrets_in_code};
pub use risk::{Risk, RiskClass, assess};
pub use want::{Want, own_words};
pub use wipe::wipes_outside;

#[derive(Debug, Clone)]
pub enum Intent {
    Empty,
    /// `?? question` or `? question`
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
    if let Some(q) = s.strip_prefix("??").or_else(|| s.strip_prefix("? ")) {
        return Intent::Ask(q.trim().to_string());
    }
    let after = |word: &str| {
        s.strip_prefix(word)
            .filter(|r| r.is_empty() || r.starts_with(char::is_whitespace))
            .map(|r| r.trim().to_string())
    };
    if let Some(brief) = after(":mission").or_else(|| after(":missione")) {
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
        assert!(matches!(classify("? hello"), Intent::Ask(_)));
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
        assert!(matches!(classify(":tests"), Intent::Shell { .. }), "only the whole word");
    }
}
