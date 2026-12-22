//! What the app wants to show, without knowing how: rows made of segments with a
//! semantic *ink* ("error", "SEELE", "who is speaking"). The interface turns the
//! inks into the colours of its theme. So the app depends on no graphics library
//! and can be tested without a terminal.

use magi_council::engine::Responder;
use std::time::SystemTime;

/// The role of a piece of text, not its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// The text written by the user.
    Text,
    /// Output of commands, text of answers.
    Soft,
    /// Labels and secondary notes.
    Muted,
    /// Keys, warnings, the prompt after a successful command.
    Accent,
    /// Errors, stderr, blocks.
    Alert,
    /// Approvals, suggested code, the current folder.
    Good,
    /// Code inside an answer: it gets its own background.
    Code,
    /// Privacy: redacted secrets.
    Privacy,
    /// SEELE.
    Seele,
    /// Who is speaking: a node of the council or SEELE.
    Who(Responder),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Seg {
    pub text: String,
    pub ink: Ink,
    pub bold: bool,
}

impl Seg {
    pub fn new(text: impl Into<String>, ink: Ink) -> Seg {
        Seg { text: text.into(), ink, bold: false }
    }

    pub fn bold(mut self) -> Seg {
        self.bold = true;
        self
    }
}

/// What a row is, for whoever wants the text without the rest.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Role {
    /// The output of a command, an answer, a list that was asked for.
    #[default]
    Content,
    /// A line typed by the user: here a new block begins.
    Typed,
    /// A remark of magi: who is speaking, how many tokens, how long it took.
    Note,
}

/// A row of the transcript or of the log.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Row {
    pub segs: Vec<Seg>,
    pub role: Role,
    /// The whole text that begins with this row, as it was written (the Markdown of an
    /// answer): what is copied in its place.
    pub source: Option<Box<str>>,
    /// A coloured bar on the left edge: who is speaking, or how it went.
    pub gutter: Option<Ink>,
    /// Indentation of the lines after the first, when the row wraps.
    pub hang: u16,
    /// A short note aligned to the right (a duration, an exit code).
    pub right: Option<Seg>,
}

impl Row {
    pub fn new(segs: Vec<Seg>) -> Row {
        Row { segs, ..Row::default() }
    }

    pub fn one(text: impl Into<String>, ink: Ink) -> Row {
        Row::new(vec![Seg::new(text, ink)])
    }

    pub fn blank() -> Row {
        Row::default()
    }

    pub fn gutter(mut self, ink: Ink) -> Row {
        self.gutter = Some(ink);
        self
    }

    pub fn hang(mut self, columns: u16) -> Row {
        self.hang = columns;
        self
    }

    pub fn role(mut self, role: Role) -> Row {
        self.role = role;
        self
    }

    pub fn note(self) -> Row {
        self.role(Role::Note)
    }

    pub fn source(mut self, text: String) -> Row {
        self.source = Some(text.into());
        self
    }

    pub fn right(mut self, seg: Seg) -> Row {
        self.right = Some(seg);
        self
    }

    /// The text without inks (for the context of the questions, for the tests).
    pub fn text(&self) -> String {
        self.segs.iter().map(|s| s.text.as_str()).collect()
    }
}

/// `[name](target)` → `name`: in a terminal the target is noise.
fn unlink(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let link = rest[open..].find("](").and_then(|mid| {
            let end = rest[open + mid..].find(')')?;
            Some((&rest[open + 1..open + mid], open + mid + end + 1))
        });
        match link {
            Some((name, after)) if !name.is_empty() && !name.contains('[') => {
                out.push_str(&rest[..open]);
                out.push_str(name);
                rest = &rest[after..];
            }
            _ => {
                out.push_str(&rest[..open + 1]);
                rest = &rest[open + 1..];
            }
        }
    }
    out + rest
}

/// A line of an answer: `code` and **bold** become inks, bullets get a hanging indent.
pub fn markdown(line: &str) -> Row {
    let line = &unlink(line);
    let trimmed = line.trim_start();
    let indent = line.len() - trimmed.len();
    let (body, bullet, heading) = if let Some(rest) = trimmed.strip_prefix("- ").or_else(|| trimmed.strip_prefix("* "))
    {
        (rest, true, false)
    } else if trimmed.starts_with('#') && trimmed.trim_start_matches('#').starts_with(' ') {
        (trimmed.trim_start_matches('#').trim_start(), false, true)
    } else {
        (trimmed, false, false)
    };
    let mut segs = vec![Seg::new(" ".repeat(indent), Ink::Soft)];
    if bullet {
        segs.push(Seg::new("• ", Ink::Accent));
    }
    let base = if heading { Ink::Text } else { Ink::Soft };
    let mut push = |text: &str, ink: Ink, bold: bool| {
        if !text.is_empty() {
            segs.push(Seg { text: text.to_string(), ink, bold });
        }
    };
    for (i, part) in body.split('`').enumerate() {
        // An odd number of backticks: the last one is text, not the start of code.
        let code = i % 2 == 1 && i < body.matches('`').count();
        if code {
            push(part, Ink::Code, false);
            continue;
        }
        if i % 2 == 1 {
            push("`", base, heading);
        }
        for (j, chunk) in part.split("**").enumerate() {
            let strong = j % 2 == 1;
            push(chunk, if strong { Ink::Text } else { base }, heading || strong);
        }
    }
    Row::new(segs).hang((indent + if bullet { 2 } else { 0 }) as u16)
}

/// `0.4 s`, `12 s`, `3 min 05 s`.
pub fn duration(d: std::time::Duration) -> String {
    let s = d.as_secs();
    match s {
        0..=9 => format!("{:.1} s", d.as_secs_f32()),
        10..=59 => format!("{s} s"),
        _ => format!("{} min {:02} s", s / 60, s % 60),
    }
}

/// An entry of the router's log, with the time it happened.
#[derive(Clone, Debug)]
pub struct LogEntry {
    pub at: SystemTime,
    pub row: Row,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_keep_text_and_roles() {
        let r = Row::new(vec![Seg::new("SEELE ", Ink::Seele).bold(), Seg::new("veto", Ink::Alert)]);
        assert_eq!(r.text(), "SEELE veto");
        assert!(r.segs[0].bold && !r.segs[1].bold);
    }

    #[test]
    fn light_markdown() {
        let r = markdown("  - use `ls -la` for **all** files");
        assert_eq!(r.text(), "  • use ls -la for all files");
        assert_eq!(r.hang, 4);
        assert!(r.segs.iter().any(|s| s.ink == Ink::Code && s.text == "ls -la"));
        assert!(r.segs.iter().any(|s| s.bold && s.text == "all"));
        assert_eq!(markdown("a lone ` stays").text(), "a lone ` stays");
        assert_eq!(markdown("see [a.py](/tmp/a.py), [b](c) and x[0] (y)").text(), "see a.py, b and x[0] (y)");
        assert_eq!(markdown("## Title").text(), "Title");
        assert_eq!(markdown("#!/bin/sh").text(), "#!/bin/sh");
    }
}
