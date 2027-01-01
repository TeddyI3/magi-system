//! The language the archangels speak to each other: one fact a line, no prose. Every word
//! they exchange is read by a model that pays for it, often more than once, so what one
//! writes is what the next one reads, without wrapping, and in one language: English,
//! whatever the user wrote the request in.
//!
//! - `src/auth.rs:12 login(): checks the password`: a place and what is there;
//! - `H src/auth.rs:40 empty password accepted -> reject it`: how serious (H, M, L), the
//!   place, the problem and, if known, the fix.
//!
//! People read the same records in the interface and in the archive, laid out for them.

use crate::review::{Issue, Severity};
use magi_text as text;

/// Told to everybody: how to write for the others.
pub(crate) const TERSE: &str = "Other agents read your reply, not people. Always in English, whatever language the \
     request is in: telegraphic, one fact per item, exact names and path:line instead of descriptions; no greetings, \
     no restating the request, nothing obvious.";

/// Splits `path:line rest` into its three pieces. Without a place at the start the whole
/// text is the rest.
pub(crate) fn place(record: &str) -> (String, Option<u32>, String) {
    let record = record.trim();
    let quoted = record.chars().next().filter(|c| matches!(c, '`' | '"'));
    let (head, rest) = match quoted.and_then(|q| record[1..].find(q).map(|end| (end + 1, q))) {
        // A path with spaces comes in quotes, the line inside or right after them.
        Some((end, _)) => {
            let after = &record[end + 1..];
            let tail = after.find(char::is_whitespace).map_or((after, ""), |i| after.split_at(i));
            (format!("{}{}", &record[1..end], tail.0), tail.1)
        }
        None => {
            let (head, rest) = record.split_once(char::is_whitespace).unwrap_or((record, ""));
            (head.to_string(), rest)
        }
    };
    let head = head.trim_end_matches([':', ',', ';']);
    let (path, line) = match head.rsplit_once(':') {
        Some((path, span)) if !path.is_empty() => {
            let digits: String = span.chars().take_while(char::is_ascii_digit).collect();
            match digits.parse::<u32>() {
                Ok(n) => (path, (n > 0).then_some(n)),
                Err(_) => (head, None),
            }
        }
        _ => (head, None),
    };
    // The first word of a sentence is not a path.
    if line.is_none() && !path.contains('/') && !path.contains('.') {
        return (String::new(), None, record.to_string());
    }
    (path.to_string(), line, rest.trim_start_matches([' ', '-', '—', ':']).trim().to_string())
}

/// Reads `H path:line problem -> fix`. `None` when it says nothing.
pub(crate) fn issue(record: &str) -> Option<Issue> {
    let record = text::one_line(record, 600);
    let (first, rest) = record.split_once(char::is_whitespace).unwrap_or((record.as_str(), ""));
    let level = match first.trim_matches(['[', ']', ':', '*']).to_ascii_lowercase().as_str() {
        "h" | "high" | "critical" => Some(Severity::High),
        "m" | "medium" => Some(Severity::Medium),
        "l" | "low" => Some(Severity::Low),
        _ => None,
    };
    let (file, line, said) = place(if level.is_some() { rest } else { &record });
    let (problem, fix) = match said.rsplit_once(" -> ").or_else(|| said.rsplit_once(" → ")) {
        Some((problem, fix)) => (problem.trim().to_string(), fix.trim().to_string()),
        None => (said, String::new()),
    };
    (!problem.is_empty()).then(|| Issue { severity: level.unwrap_or(Severity::Medium), file, line, problem, fix })
}

/// Splits `3 refuted: why`, a word on something that was given with a number: the number,
/// the word in lowercase, what follows it.
pub(crate) fn numbered(record: &str) -> Option<(usize, String, &str)> {
    let record = record.trim().trim_start_matches(['#', '-', ' ']);
    let end = record.find(|c: char| !c.is_ascii_digit())?;
    let number = record[..end].parse().ok()?;
    let rest = record[end..].trim_start_matches(|c: char| !c.is_alphabetic());
    let (word, rest) = rest.split_at(rest.find(|c: char| !c.is_alphabetic()).unwrap_or(rest.len()));
    Some((number, word.to_ascii_lowercase(), rest))
}

/// The strings of a list in a reply, cleaned; anything else in it is kept as it is written.
pub(crate) fn records(list: &serde_json::Value, max: usize, each: usize) -> Vec<String> {
    let items = list.as_array().map(Vec::as_slice).unwrap_or_default();
    let lines = items.iter().map(|v| text::one_line(&v.as_str().map_or_else(|| v.to_string(), String::from), each));
    lines.filter(|l| !l.is_empty()).take(max).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn split(s: &str) -> (String, Option<u32>, String) {
        place(s)
    }

    #[test]
    fn a_place_is_found_at_the_start_or_nowhere() {
        let at = |p: &str, l, r: &str| (p.to_string(), l, r.to_string());
        assert_eq!(split("src/a.rs:12-40 login(): checks"), at("src/a.rs", Some(12), "login(): checks"));
        assert_eq!(split("Cargo.toml: workspace"), at("Cargo.toml", None, "workspace"));
        assert_eq!(split("`my notes/a b.md`:3 title"), at("my notes/a b.md", Some(3), "title"));
        assert_eq!(split("src/a.rs — the parser"), at("src/a.rs", None, "the parser"));
        assert_eq!(split("tests need a database"), at("", None, "tests need a database"));
        assert_eq!(split("Makefile:7 target all"), at("Makefile", Some(7), "target all"));
    }

    #[test]
    fn issues_travel_as_one_line_and_come_back_the_same() {
        let i = issue("H src/auth.rs:40 empty password accepted -> reject it").unwrap();
        assert_eq!((i.severity, i.place().as_str()), (Severity::High, "src/auth.rs:40"));
        assert_eq!((i.problem.as_str(), i.fix.as_str()), ("empty password accepted", "reject it"));
        assert_eq!(issue(&i.wire()), Some(i));
        let loose = issue("[low] unclear names").unwrap();
        assert_eq!(
            (loose.severity, loose.file.as_str(), loose.wire().as_str()),
            (Severity::Low, "", "L unclear names")
        );
        assert_eq!(issue("src/a.rs:3 no test").unwrap().severity, Severity::Medium);
        assert!(issue("H src/a.rs:3").is_none(), "a place without a problem says nothing");
    }

    #[test]
    fn nothing_in_a_list_is_lost_or_dirty() {
        let v = serde_json::json!(["a\u{1b}[2J b", "", {"file": "x"}, "c", "d"]);
        assert_eq!(records(&v, 3, 100), ["a b", "{\"file\":\"x\"}", "c"]);
    }
}
