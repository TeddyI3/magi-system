//! What can be copied: the text of what is on screen and nothing else. No frame, no side
//! panel, no margins, no line broken to fit. F4 or `:copy`: the interface prints it
//! outside its own screen, where the terminal selects whole lines.

use crate::view::{Ink, Role, Row, Seg};
use crate::{App, Deliberation, Watch};
use magi_council::NodeId;

/// A text to show by itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Plain {
    pub text: String,
    /// What one key puts in the clipboard: the last answer or output of the transcript,
    /// a page whole.
    pub pick: String,
    /// What `pick` is: `the last answer`, `this page`.
    pub what: &'static str,
}

impl Plain {
    fn page(text: String) -> Plain {
        // Tabs stay, whatever could command the terminal goes: a patch holds what the
        // project and the models wrote.
        let text = magi_text::plain(&text);
        Plain { pick: text.clone(), text, what: "this page" }
    }
}

impl App {
    /// F4, `:copy`: the interface shows it as soon as it can.
    pub(super) fn copy(&mut self) {
        let plain = self.plain();
        if plain.text.trim().is_empty() {
            self.screen.log(vec![Seg::new("nothing to copy yet", Ink::Soft)]);
            return;
        }
        self.pending_copy = Some(plain);
    }

    /// The text of what is on screen now.
    pub fn plain(&self) -> Plain {
        if let Some(d) = &self.deliberation {
            return Plain::page(vote(d));
        }
        match self.shown() {
            Some(m) => Plain::page(m.page()),
            None => transcript(&self.screen.rows),
        }
    }
}

/// A row as it was before it was drawn: code comes with a space on each side, for its
/// background.
fn bare(row: &Row) -> String {
    let text = match row.segs.as_slice() {
        [s] if s.ink == Ink::Code => {
            s.text.strip_prefix(' ').and_then(|t| t.strip_suffix(' ')).unwrap_or(&s.text).to_string()
        }
        _ => row.text(),
    };
    text.trim_end().to_string()
}

fn join(rows: impl Iterator<Item = String>) -> String {
    let mut out: Vec<String> = Vec::new();
    for line in rows {
        // The remarks left out must not leave holes behind.
        if !line.is_empty() || out.last().is_some_and(|l| !l.is_empty()) {
            out.push(line);
        }
    }
    out.join("\n").trim_end().to_string()
}

/// The lines typed and what came out of them, without magi's own remarks.
fn transcript(rows: &[Row]) -> Plain {
    // The line that asked for the copy is not part of it.
    let end = rows.iter().rposition(|r| r.role == Role::Content && !r.segs.is_empty()).map_or(0, |i| i + 1);
    let rows = &rows[..end];
    let text = join(rows.iter().filter(|r| r.role != Role::Note).map(bare));
    let last = rows.iter().rposition(|r| r.role == Role::Typed).map_or(0, |i| i + 1);
    let block = &rows[last..];
    let answers: Vec<&str> = block.iter().filter_map(|r| r.source.as_deref()).collect();
    if !answers.is_empty() {
        // As the model wrote it: its Markdown is worth more than how it is drawn.
        return Plain { text, pick: answers.join("\n\n"), what: "the last answer" };
    }
    let pick = join(block.iter().filter(|r| r.role == Role::Content).map(bare));
    Plain { text, pick, what: "the last output" }
}

/// A vote of the council: the command, who said what, how it ended.
fn vote(d: &Deliberation) -> String {
    let class = &d.risk.class;
    let mut out = vec![
        d.cmd.clone(),
        format!("{} · {} · {}", class.label(), class.quorum(), d.risk.reasons.join("; ")),
        "".into(),
    ];
    for (id, v) in NodeId::ALL.iter().zip(&d.votes) {
        let Some(v) = v else { continue };
        out.push(format!("{} {}: {}", id.name(), v.verdict.label().to_lowercase(), v.reason));
        out.extend(v.safer.iter().map(|s| format!("  proposes: {s}")));
    }
    if let Watch::Ruled(_, r) = &d.seele {
        out.push(format!("SEELE {}: {}", r.label().to_lowercase(), r.reason()));
    }
    out.extend(d.safer.iter().map(|s| format!("\nsafer version: {s}")));
    out.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(text: &str) -> Row {
        Row::one(text, Ink::Soft)
    }

    #[test]
    fn a_transcript_is_copied_without_the_rest() {
        let rows = [
            row("MAGI 三賢者").note(),
            Row::blank(),
            row("~/work ❯ ls").role(Role::Typed),
            row("a.txt").gutter(Ink::Good),
            row("✓ 2.1 s").note(),
            Row::blank(),
            row("~/work ❯ ?? how").role(Role::Typed),
            row("CASPER-3 · agy").note(),
            row("Like this:").source("Like **this**:\n```\n\tmake\n```".into()),
            Row::new(vec![Seg::new("     make ", Ink::Code)]),
            row("1.2k in · 80 out").note(),
            Row::blank(),
            row("~/work ❯ :copy").role(Role::Typed),
        ];
        let p = transcript(&rows);
        assert_eq!(p.text, "~/work ❯ ls\na.txt\n\n~/work ❯ ?? how\nLike this:\n    make");
        assert_eq!((p.pick.as_str(), p.what), ("Like **this**:\n```\n\tmake\n```", "the last answer"));
        let p = transcript(&rows[..5]);
        assert_eq!((p.pick.as_str(), p.what), ("a.txt", "the last output"));
        assert_eq!(transcript(&rows[..2]), Plain { what: "the last output", ..Default::default() });
    }

    #[test]
    fn a_page_cannot_command_the_terminal() {
        let p = Plain::page("+\tall:\n+\x1b]52;c;aGk=\x07 echo".into());
        assert_eq!(p.text, "+\tall:\n+ echo");
        assert_eq!((p.pick, p.what), (p.text, "this page"));
    }
}
