//! A mission's diff read for people and for the alarms: the lines added file by
//! file, an excerpt for the reviewer, the numbered lines for the view, the places that
//! changed, the statistics.

use magi_council::seele::WorkFile;
use magi_git::{FileStat, Snapshot};

/// The files of the diff with their added lines, for SEELE's alarms. The text of
/// sections that cannot be attributed to a file is not lost: it ends up in a
/// `(diff)` entry, so the checks on the content still see it.
pub fn work_files(snap: &Snapshot) -> Vec<WorkFile> {
    let sections = added_by_file(&snap.text());
    let mut files: Vec<WorkFile> = snap
        .files
        .iter()
        .map(|f| WorkFile { path: f.path.clone(), added: String::new(), symlink: f.symlink })
        .collect();
    let mut orphan = String::new();
    for (path, added) in sections {
        match files.iter_mut().find(|f| f.path == path) {
            Some(f) => f.added.push_str(&added),
            None => orphan.push_str(&added),
        }
    }
    if !orphan.is_empty() {
        files.push(WorkFile { path: "(diff)".into(), added: orphan, symlink: false });
    }
    files
}

/// Were only documents changed? Nothing in them can be run: there is nothing to write tests for.
pub(crate) fn only_documents(files: &[FileStat]) -> bool {
    const DOCUMENTS: [&str; 7] = ["md", "markdown", "rst", "adoc", "asciidoc", "org", "tex"];
    let document = |f: &FileStat| {
        let ext = f.path.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase());
        ext.is_some_and(|e| DOCUMENTS.contains(&e.as_str()))
    };
    !files.is_empty() && files.iter().all(document)
}

/// `(path, added lines)` for every file of the patch.
pub fn added_by_file(patch: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut in_hunk = false;
    for line in patch.lines() {
        if let Some(rest) = line.strip_prefix("diff --git ") {
            out.push((header_path(rest), String::new()));
            in_hunk = false;
            continue;
        }
        let Some((path, added)) = out.last_mut() else { continue };
        if !in_hunk {
            if let Some(target) = line.strip_prefix("+++ ")
                && target != "/dev/null"
            {
                let target = unquote(target);
                *path = target.strip_prefix("b/").unwrap_or(&target).to_string();
            } else if let Some(target) = line.strip_prefix("rename to ") {
                *path = unquote(target);
            } else if line.starts_with("@@") {
                in_hunk = true;
            }
            continue;
        }
        if let Some(text) = line.strip_prefix('+') {
            added.push_str(text);
            added.push('\n');
        }
    }
    out
}

/// The path from `a/x b/x` (when the two are equal, as in magi's diffs).
fn header_path(rest: &str) -> String {
    let rest = unquote(rest.split("\" \"").next().unwrap_or(rest));
    let half = rest.strip_prefix("a/").unwrap_or(&rest);
    // `x b/x`: two equal halves separated by " b/".
    match half.len().checked_sub(3).map(|n| n / 2) {
        Some(n) if half.is_char_boundary(n) && half[n..].starts_with(" b/") && half[..n] == half[n + 3..] => {
            half[..n].to_string()
        }
        _ => half.to_string(),
    }
}

/// Paths with special characters arrive in quotes, with C-style escapes.
fn unquote(s: &str) -> String {
    let Some(inner) = s.strip_prefix('"').map(|x| x.strip_suffix('"').unwrap_or(x)) else {
        return s.to_string();
    };
    let mut bytes = Vec::new();
    let mut chars = inner.bytes().peekable();
    while let Some(b) = chars.next() {
        if b != b'\\' {
            bytes.push(b);
            continue;
        }
        match chars.next() {
            Some(b'n') => bytes.push(b'\n'),
            Some(b't') => bytes.push(b'\t'),
            Some(d @ b'0'..=b'7') => {
                let mut value = u32::from(d - b'0');
                for _ in 0..2 {
                    if let Some(&n @ b'0'..=b'7') = chars.peek() {
                        value = value * 8 + u32::from(n - b'0');
                        chars.next();
                    }
                }
                bytes.push(value as u8);
            }
            Some(other) => bytes.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

/// An excerpt of the patch of at most `max` bytes, without the content of binaries
/// (base85 noise). Also returns whether it was shortened.
pub fn excerpt(patch: &str, max: usize) -> (String, bool) {
    let mut out = String::new();
    let mut binary = false;
    let mut cut = false;
    for line in patch.lines() {
        if line.starts_with("diff --git ") {
            binary = false;
        } else if line == "GIT binary patch" {
            binary = true;
            out.push_str("(binary content omitted)\n");
            continue;
        }
        if binary {
            continue;
        }
        if out.len() + line.len() + 1 > max {
            cut = true;
            break;
        }
        out.push_str(line);
        out.push('\n');
    }
    if cut {
        out.push_str(&format!("… (diff shortened: {} bytes in all)\n", patch.len()));
    }
    (out, cut)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiffKind {
    File,
    Hunk,
    Added,
    Removed,
    Context,
    Note,
}

/// A line of the diff ready to be shown: cleaned, with its line numbers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffLine {
    pub kind: DiffKind,
    pub old: Option<u32>,
    pub new: Option<u32>,
    pub text: String,
}

/// The patch line by line, without git's own headers.
pub fn lines(patch: &str, max: usize) -> Vec<DiffLine> {
    let (patch, _) = excerpt(patch, max);
    let mut out: Vec<DiffLine> = Vec::new();
    let (mut old, mut new, mut in_hunk) = (0u32, 0u32, false);
    for raw in patch.lines() {
        let line = |kind, old, new, text: &str| DiffLine { kind, old, new, text: magi_text::clean(text) };
        if let Some(rest) = raw.strip_prefix("diff --git ") {
            in_hunk = false;
            if !out.is_empty() {
                out.push(line(DiffKind::Note, None, None, ""));
            }
            out.push(line(DiffKind::File, None, None, &header_path(rest)));
        } else if raw.starts_with("@@") {
            in_hunk = true;
            let start = |sign: char| -> u32 {
                let at = raw.split(' ').find_map(|w| w.strip_prefix(sign)).unwrap_or("0");
                at.split(',').next().and_then(|n| n.parse().ok()).unwrap_or(0)
            };
            (old, new) = (start('-'), start('+'));
            let around = raw.splitn(3, "@@").nth(2).unwrap_or("").trim();
            out.push(line(DiffKind::Hunk, Some(old), Some(new), around));
        } else if !in_hunk {
            let note = if raw.starts_with("new file") {
                "new file"
            } else if raw.starts_with("deleted file") {
                "deleted"
            } else if raw.starts_with('(') || raw.starts_with('…') {
                raw
            } else {
                continue;
            };
            out.push(line(DiffKind::Note, None, None, note));
        } else if let Some(t) = raw.strip_prefix('+') {
            out.push(line(DiffKind::Added, None, Some(new), t));
            new += 1;
        } else if let Some(t) = raw.strip_prefix('-') {
            out.push(line(DiffKind::Removed, Some(old), None, t));
            old += 1;
        } else if raw.starts_with('\\') || raw.starts_with('…') {
            out.push(line(DiffKind::Note, None, None, raw.trim_start_matches('\\').trim()));
        } else {
            out.push(line(DiffKind::Context, Some(old), Some(new), raw.strip_prefix(' ').unwrap_or(raw)));
            (old, new) = (old + 1, new + 1);
        }
    }
    out
}

/// A run of changed lines, numbered as the file is now. Where lines only went away, it is
/// the line that took their place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    pub path: String,
    pub from: u32,
    pub to: u32,
}

/// Where the patch changes the files: one place for each of git's hunks.
pub fn places(patch: &str) -> Vec<Place> {
    let mut out: Vec<Place> = Vec::new();
    // The file, the next line of its new version, and whether the hunk has a place yet.
    let (mut path, mut next, mut open) = (String::new(), 1, false);
    for l in lines(patch, usize::MAX) {
        let at = l.new.unwrap_or(next).max(1);
        match l.kind {
            DiffKind::File => path = l.text,
            DiffKind::Hunk => (next, open) = (at, false),
            DiffKind::Context => next = at + 1,
            DiffKind::Added | DiffKind::Removed => {
                if !open {
                    out.push(Place { path: path.clone(), from: at, to: at });
                    open = true;
                }
                if l.kind == DiffKind::Added {
                    out.last_mut().into_iter().for_each(|p| p.to = at);
                    next = at + 1;
                }
            }
            DiffKind::Note => {}
        }
    }
    out
}

/// One line per file: status, path, lines added and removed.
pub fn stat_text(files: &[FileStat]) -> String {
    files.iter().map(stat_line).collect::<Vec<_>>().join("\n")
}

/// The path is cleaned: the writer chooses it and it ends up in a terminal.
pub fn stat_line(f: &FileStat) -> String {
    let lines = match (f.added, f.removed) {
        _ if f.symlink => "symbolic link".to_string(),
        (Some(a), Some(0)) => format!("+{a}"),
        (Some(0), Some(r)) => format!("−{r}"),
        (Some(a), Some(r)) => format!("+{a} −{r}"),
        _ => "binary".to_string(),
    };
    match &f.from {
        Some(from) => {
            format!("{} {} → {}  moved", f.status, magi_text::one_line(from, 150), magi_text::one_line(&f.path, 150))
        }
        None => format!("{} {}  {lines}", f.status, magi_text::one_line(&f.path, 300)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_told_from_what_runs() {
        let only = |paths: &[&str]| {
            let file = |p: &&str| FileStat {
                path: p.to_string(),
                added: Some(1),
                removed: None,
                status: 'M',
                symlink: false,
                from: None,
            };
            only_documents(&paths.iter().map(file).collect::<Vec<_>>())
        };
        assert!(only(&["README.md", "docs/guide.rst", "notes/Plan.MD"]));
        assert!(!only(&["README.md", "app.py"]) && !only(&["requirements.txt"]) && !only(&["page.html"]));
        assert!(!only(&["md"]) && !only(&[]));
    }

    const PATCH: &str = "diff --git a/src/app.py b/src/app.py\n\
        index 1..2 100644\n\
        --- a/src/app.py\n\
        +++ b/src/app.py\n\
        @@ -1 +1,2 @@\n\
         import os\n\
        +TOKEN = 'ghp_0123456789abcdefABCDEF'\n\
        diff --git \"a/dir/sp\\303\\250cial file.txt\" \"b/dir/sp\\303\\250cial file.txt\"\n\
        new file mode 100644\n\
        --- /dev/null\n\
        +++ \"b/dir/sp\\303\\250cial file.txt\"\n\
        @@ -0,0 +1 @@\n\
        ++++ is not a header\n\
        diff --git a/old.txt b/old.txt\n\
        deleted file mode 100644\n\
        --- a/old.txt\n\
        +++ /dev/null\n\
        @@ -1 +0,0 @@\n\
        -gone\n";

    #[test]
    fn added_lines_belong_to_their_file() {
        let sections = added_by_file(PATCH);
        let paths: Vec<&str> = sections.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(paths, ["src/app.py", "dir/spècial file.txt", "old.txt"]);
        assert_eq!(sections[0].1, "TOKEN = 'ghp_0123456789abcdefABCDEF'\n");
        assert_eq!(sections[1].1, "+++ is not a header\n", "inside a hunk +++ is content");
        assert!(sections[2].1.is_empty());
    }

    #[test]
    fn lines_carry_their_numbers() {
        let l = lines(PATCH, 10_000);
        assert_eq!((l[0].kind, l[0].text.as_str()), (DiffKind::File, "src/app.py"));
        assert_eq!((l[1].kind, l[1].old, l[1].new), (DiffKind::Hunk, Some(1), Some(1)));
        assert_eq!((l[2].kind, l[2].old, l[2].new), (DiffKind::Context, Some(1), Some(1)));
        assert_eq!((l[3].kind, l[3].old, l[3].new), (DiffKind::Added, None, Some(2)));
        assert!(l.iter().any(|d| d.kind == DiffKind::Note && d.text == "new file"));
        let gone = l.last().unwrap();
        assert_eq!((gone.kind, gone.old, gone.text.as_str()), (DiffKind::Removed, Some(1), "gone"));
    }

    #[test]
    fn places_are_numbered_as_the_file_is_now() {
        let patch = "diff --git a/a.rs b/a.rs\n--- a/a.rs\n+++ b/a.rs\n\
                     @@ -8,6 +8,8 @@ fn first() {\n one\n two\n-old\n+new\n+newer\n+newest\n three\n four\n five\n\
                     @@ -40,5 +42,3 @@ fn second() {\n one\n-gone\n-gone too\n two\n three\n\
                     diff --git a/raw/a.md b/out/a.md\nsimilarity index 100%\nrename from raw/a.md\nrename to out/a.md\n";
        let place = |from, to| Place { path: "a.rs".into(), from, to };
        assert_eq!(places(patch), [place(10, 12), place(43, 43)], "a file only moved has no places");
        let of = |path: &str| {
            places(PATCH).into_iter().filter(|p| p.path == path).map(|p| (p.from, p.to)).collect::<Vec<_>>()
        };
        assert_eq!(
            (of("src/app.py"), of("dir/spècial file.txt"), of("old.txt")),
            (vec![(2, 2)], vec![(1, 1)], vec![(1, 1)])
        );
    }

    #[test]
    fn nothing_escapes_the_alarms() {
        let snap = Snapshot {
            files: vec![FileStat {
                path: "src/app.py".into(),
                added: Some(1),
                removed: Some(0),
                status: 'M',
                symlink: false,
                from: None,
            }],
            patch: PATCH.as_bytes().to_vec(),
        };
        let files = work_files(&snap);
        assert!(files[0].added.contains("ghp_"));
        let orphan = files.iter().find(|f| f.path == "(diff)").expect("text without a file");
        assert!(orphan.added.contains("is not a header"));
    }

    #[test]
    fn excerpts_skip_binaries_and_say_when_they_cut() {
        let patch =
            "diff --git a/x.bin b/x.bin\nGIT binary patch\nliteral 6\nNcmZQzWMFm\n\ndiff --git a/a b/a\n+hello\n";
        let (text, cut) = excerpt(patch, 10_000);
        assert!(!cut && text.contains("(binary content omitted)") && !text.contains("NcmZQzWMFm"));
        assert!(text.contains("+hello"));
        let (short, cut) = excerpt(&"+line\n".repeat(100), 50);
        assert!(cut && short.len() < 120 && short.contains("shortened"));
    }

    #[test]
    fn stat_lines_read_well() {
        let f = |added, removed, status, symlink| FileStat {
            path: "p".into(),
            added,
            removed,
            status,
            symlink,
            from: None,
        };
        assert_eq!(stat_line(&f(Some(3), Some(0), 'A', false)), "A p  +3");
        assert_eq!(stat_line(&f(Some(2), Some(1), 'M', false)), "M p  +2 −1");
        assert_eq!(stat_line(&f(None, None, 'A', false)), "A p  binary");
        assert_eq!(stat_line(&f(Some(1), Some(0), 'A', true)), "A p  symbolic link");
        let hostile = FileStat { path: "x\u{1b}]0;title\u{7}.txt".into(), ..f(Some(1), Some(0), 'A', false) };
        assert_eq!(stat_line(&hostile), "A x.txt  +1", "no escapes reach the terminal");
        let moved = FileStat {
            path: "output/a_COMPILED.pdf".into(),
            from: Some("raw/a.pdf".into()),
            ..f(None, None, 'R', false)
        };
        assert_eq!(stat_line(&moved), "R raw/a.pdf → output/a_COMPILED.pdf  moved");
    }

    #[test]
    fn a_rename_is_attributed_to_its_new_path() {
        let patch = "diff --git a/raw/a.md b/out/a.md\nsimilarity index 100%\nrename from raw/a.md\nrename to out/a.md\n\
                     diff --git a/n.md b/n.md\n--- a/n.md\n+++ b/n.md\n@@ -1 +1,2 @@\n x\n+y\n";
        let files = added_by_file(patch);
        assert_eq!(files[0], ("out/a.md".to_string(), String::new()));
        assert_eq!(files[1], ("n.md".to_string(), "y\n".to_string()));
    }
}
