//! What magi took for something else: the user says so with `:missed`, in their own words.
//! One line each, in the archive's folder; Base Development reads them with what went wrong
//! ([`crate::base`]). The request itself is not in it: these words go to the models.

use crate::archive::Archive;
use magi_text as text;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const FILE: &str = "misread.jsonl";
const WORDS: usize = 300;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Misread {
    /// When it was said, in seconds.
    pub at: u64,
    /// The mission, if the request became one.
    pub mission: Option<String>,
    /// How magi had read it: `create · dev · medium`, `a question`.
    pub read: String,
    /// What the user says about it. It may be empty.
    pub words: String,
}

impl Misread {
    pub fn new(mission: Option<String>, read: &str, words: &str) -> Misread {
        let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        Misread { at, mission, read: text::one_line(read, 120), words: text::one_line(words, WORDS) }
    }

    /// As the models read it.
    pub(crate) fn told(&self) -> String {
        let words = if self.words.is_empty() { String::new() } else { format!("; the user says: {}", self.words) };
        format!("it was not what the user asked: magi had read {}{words}", self.read)
    }
}

fn file(archive: &Archive) -> PathBuf {
    archive.dir().join(FILE)
}

/// Adds one to the others.
pub fn note(archive: &Archive, m: &Misread) -> Result<(), String> {
    let mut all = std::fs::read_to_string(file(archive)).unwrap_or_default();
    let line = json!({"at": m.at, "mission": m.mission, "read": m.read, "words": m.words});
    all.push_str(&format!("{line}\n"));
    archive.keep(&file(archive), all.as_bytes())
}

/// All of them, the newest first.
pub fn all(archive: &Archive) -> Vec<Misread> {
    let read = |l: &str| {
        let v: Value = serde_json::from_str(l).ok()?;
        let text = |k: &str| v[k].as_str().map(String::from);
        let words = text("words").unwrap_or_default();
        Some(Misread { at: v["at"].as_u64()?, mission: text("mission"), read: text("read")?, words })
    };
    let all = std::fs::read_to_string(file(archive)).unwrap_or_default();
    all.lines().rev().filter_map(read).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

    #[test]
    fn what_the_user_says_is_kept_and_nothing_breaks_on_a_bad_line() {
        let dir = TempDir::new();
        let archive = Archive::new(dir.0.join("archive"));
        assert!(all(&archive).is_empty());
        let first = Misread::new(Some("dev_261224".into()), "create · dev · medium", "I wanted\nto run it");
        note(&archive, &first).unwrap();
        std::fs::write(file(&archive), std::fs::read_to_string(file(&archive)).unwrap() + "not json\n").unwrap();
        note(&archive, &Misread::new(None, "a question", "")).unwrap();
        let read = all(&archive);
        assert_eq!((read.len(), read[0].mission.as_deref(), &read[1]), (2, None, &first));
        assert!(first.told().ends_with("read create · dev · medium; the user says: I wanted to run it"));
        assert!(!read[0].told().contains("the user says"));
    }
}
