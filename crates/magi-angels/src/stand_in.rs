//! SEELE's local model can take over a failed CLI call, including an explicit
//! provider refusal. A user cancellation always stops the work.
//!
//! A local model has no tools, so magi does the work of the tools around it:
//! - reading: the files the order names are put in the prompt, as far as the budget goes;
//! - writing: it answers with whole files in blocks, which magi writes into the copy
//!   (relative paths only, never `.git`, never through a symbolic link);
//! - running: `=== RUN:` lines run with `sh -c` in the copy (in a cage with `[security] cage`); their output is part of the reply.

use crate::host::Order;
use magi_backends::{Backend, Call, Place, Reply, Tools, Workdir, cage};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// The local model and how much text it can read in one prompt.
#[derive(Debug, Clone)]
pub struct StandIn {
    pub backend: Backend,
    pub effort: String,
    /// Characters of prompt at most (its context holds the reply too).
    pub budget: usize,
    /// Its commands run in a cage (`[security] cage`).
    pub caged: bool,
}

/// Files listed for the model at most.
const MAX_LISTED: usize = 400;
/// A file larger than this is named, not included.
const MAX_FILE: u64 = 64 * 1024;
/// Commands run for one reply at most.
const MAX_RUNS: usize = 8;
/// How long one command may run.
const RUN_TIMEOUT: Duration = Duration::from_secs(120);
/// How much of a command's output goes back.
const MAX_RUN_OUTPUT: usize = 3000;

const READING: &str = "You have no tools: the files of the project \
     you need are below, as far as they fit; if something you need is missing, say so instead of guessing.";

const WRITING: &str = "You have no tools: magi changes the files for you. To create or change a file, write the whole \
     new content between two marker lines, exactly like this:\n\
     === FILE: path/relative/to/the/project\n\
     (the complete content of the file)\n\
     === END\n\
     To move a file: === MOVE: old/path -> new/path\n\
     To delete a file: === DELETE: path\n\
     To run a command in the project folder (two minutes at most, after the files are written): \
     === RUN: command\n\
     Paths are relative to the project. After the blocks, write your summary.";

const BEGUN: &str = "Part of the work may already be in the folder, done by you or by another agent. Go on from there: keep \
     what is right, finish what is missing.";

impl StandIn {
    /// Provider failures are eligible. User interruptions are final.
    pub fn may_take_over(error: &str) -> bool {
        let error = error.to_ascii_lowercase();
        !["interrupted", "cancelled", "canceled"].iter().any(|stop| error.contains(stop))
    }

    /// The model's label, for the activity: `ollama magi-seele`.
    pub fn label(&self) -> String {
        self.backend.label()
    }

    /// Does the order's work with the local model. `begun` is for the archangels that change
    /// files: what the one it stands in for left in the folder, empty if nothing.
    pub fn work(
        &self,
        folder: &Path,
        order: &Order,
        begun: Option<&str>,
        timeout: Duration,
        cancel: &AtomicBool,
    ) -> Result<Reply, String> {
        if self.backend.place() != Place::Local {
            return Err("SEELE needs a local model to stand in".into());
        }
        let schema = order.schema;
        let rules = if begun.is_some() { WRITING } else { READING };
        let system = format!("{}\n\n{rules}", order.system);
        let mut user = order.user.to_string();
        if let Some(begun) = begun.filter(|b| !b.is_empty()) {
            let begun = format!("\n\n{BEGUN}\n{begun}");
            // Useful, not necessary: the order comes first.
            if system.len() + user.len() + begun.len() <= self.budget {
                user.push_str(&begun);
            }
        }
        let base = system.len() + user.len();
        if base > self.budget {
            return Err(format!(
                "too long for the local model: {} KiB of instructions, it reads {} KiB",
                base / 1024,
                self.budget / 1024
            ));
        }
        let files = bundle(folder, &format!("{system}\n{user}"), self.budget - base);
        let user = format!("{user}\n\n{files}");
        let ask = |system: &str, user: &str, schema: Option<&Value>| {
            self.backend
                .complete(&Call {
                    system,
                    user,
                    effort: &self.effort,
                    schema,
                    workdir: Workdir::Project(folder),
                    timeout,
                    tools: Tools::None,
                    cancel: Some(cancel),
                })
                .map_err(|e| format!("{e:#}"))
        };
        if begun.is_none() {
            return ask(&system, &user, schema);
        }
        let first = ask(&system, &user, None)?;
        let done = apply(folder, &first.text, self.caged, cancel);
        let text = format!("{}\n\n{}", done.said.trim(), done.report());
        match schema {
            None => Ok(Reply { text, ..first }),
            // The role answers in JSON too: a second short call, with what happened.
            Some(schema) => {
                let user = format!(
                    "{user}\n\nYou already did the work; this is what happened:\n{text}\n\nNow answer only as the \
                     instructions ask, in JSON."
                );
                let mut second = ask(&system, &user, Some(schema))?;
                second.input_tokens += first.input_tokens;
                second.cached_tokens += first.cached_tokens;
                second.output_tokens += first.output_tokens;
                Ok(second)
            }
        }
    }
}

/// The project's files for a model without tools: the list, then the content of the
/// files the text names, first named first, while they fit in `room` characters.
fn bundle(folder: &Path, text: &str, room: usize) -> String {
    let mut paths = Vec::new();
    walk(folder, folder, &mut paths);
    paths.sort();
    let mut list = format!("Files of the project ({}):\n", paths.len());
    for p in paths.iter().take(MAX_LISTED) {
        list.push_str(p);
        list.push('\n');
    }
    if paths.len() > MAX_LISTED {
        list.push_str(&format!("… and {} more\n", paths.len() - MAX_LISTED));
    }
    if list.len() > room {
        return String::new();
    }
    let mut out = list;
    let mut named: Vec<(usize, &String)> =
        paths.iter().filter_map(|p| text.find(p.as_str()).map(|at| (at, p))).collect();
    named.sort();
    let mut left_out = Vec::new();
    for (_, rel) in named {
        if magi_router::secret_file(rel) {
            continue;
        }
        let path = folder.join(rel);
        let content = std::fs::metadata(&path)
            .ok()
            .filter(|m| m.len() <= MAX_FILE)
            .and_then(|_| std::fs::read_to_string(&path).ok());
        let Some(content) = content else {
            left_out.push(rel.clone());
            continue;
        };
        let block = format!("\n--- {rel} ---\n{content}\n--- end of {rel} ---\n");
        if out.len() + block.len() > room {
            left_out.push(rel.clone());
            continue;
        }
        out.push_str(&block);
    }
    if !left_out.is_empty() {
        let note = format!("\nNamed but not included (too large, not text, or no room): {}\n", left_out.join(", "));
        if out.len() + note.len() <= room {
            out.push_str(&note);
        }
    }
    out
}

/// Every file under `dir`, relative to `root`, without `.git` and without following links.
fn walk(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if out.len() > 20_000 {
            return;
        }
        let path = e.path();
        if e.file_name() == ".git" {
            continue;
        }
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(root, &path, out),
            Ok(t) if t.is_file() => {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_string_lossy().into_owned());
                }
            }
            _ => {}
        }
    }
}

/// What magi did with a reply's blocks.
#[derive(Debug, Default)]
struct Done {
    /// The reply without the blocks.
    said: String,
    written: Vec<String>,
    moved: Vec<String>,
    deleted: Vec<String>,
    refused: Vec<String>,
    runs: Vec<String>,
}

impl Done {
    fn report(&self) -> String {
        let mut s = String::from("magi applied the local model's work:");
        let part = |label: &str, v: &[String]| {
            if v.is_empty() { String::new() } else { format!("\n- {label}: {}", v.join(", ")) }
        };
        s.push_str(&part("written", &self.written));
        s.push_str(&part("moved", &self.moved));
        s.push_str(&part("deleted", &self.deleted));
        s.push_str(&part("refused", &self.refused));
        for r in &self.runs {
            s.push_str(&format!("\n{r}"));
        }
        if self.written.is_empty() && self.moved.is_empty() && self.deleted.is_empty() && self.runs.is_empty() {
            s.push_str(" nothing (no blocks in the reply)");
        }
        s
    }
}

/// Writes, moves, deletes and runs what the reply asks, inside `folder` only.
fn apply(folder: &Path, reply: &str, caged: bool, cancel: &AtomicBool) -> Done {
    let mut done = Done::default();
    let mut commands = Vec::new();
    let mut lines = reply.lines();
    while let Some(line) = lines.next() {
        if let Some(rel) = line.strip_prefix("=== FILE:").map(str::trim) {
            let mut content = String::new();
            for l in lines.by_ref() {
                if l.trim_end() == "=== END" {
                    break;
                }
                content.push_str(l);
                content.push('\n');
            }
            match inside(folder, rel).and_then(|p| write(&p, &content)) {
                Ok(()) => done.written.push(rel.to_string()),
                Err(e) => done.refused.push(format!("{rel} ({e})")),
            }
        } else if let Some(arg) = line.strip_prefix("=== MOVE:") {
            let Some((from, to)) = arg.split_once("->").map(|(a, b)| (a.trim(), b.trim())) else { continue };
            let moved = inside(folder, from).and_then(|f| inside(folder, to).map(|t| (f, t))).and_then(|(f, t)| {
                if !f.is_file() {
                    return Err("no such file".into());
                }
                if let Some(dir) = t.parent() {
                    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
                }
                std::fs::rename(&f, &t).map_err(|e| e.to_string())
            });
            match moved {
                Ok(()) => done.moved.push(format!("{from} → {to}")),
                Err(e) => done.refused.push(format!("move {from} ({e})")),
            }
        } else if let Some(rel) = line.strip_prefix("=== DELETE:").map(str::trim) {
            let deleted = inside(folder, rel).and_then(|p| {
                if p.is_file() {
                    std::fs::remove_file(&p).map_err(|e| e.to_string())
                } else {
                    Err("no such file".into())
                }
            });
            match deleted {
                Ok(()) => done.deleted.push(rel.to_string()),
                Err(e) => done.refused.push(format!("delete {rel} ({e})")),
            }
        } else if let Some(cmd) = line.strip_prefix("=== RUN:").map(str::trim) {
            commands.push(cmd.to_string());
        } else {
            done.said.push_str(line);
            done.said.push('\n');
        }
    }
    let frozen = [folder.join(".git")];
    for cmd in commands.iter().take(MAX_RUNS) {
        let line = magi_text::one_line(cmd, 200);
        let outcome = match cage::run_in(folder, &frozen, &[], caged, cmd, RUN_TIMEOUT, Some(cancel)) {
            Ok(o) => {
                let out = format!("{}{}", o.stdout, o.stderr);
                let tail: String =
                    out.chars().rev().take(MAX_RUN_OUTPUT).collect::<Vec<_>>().into_iter().rev().collect();
                format!("$ {line} → {}\n{}", if o.ok { "ok" } else { "failed" }, magi_text::clean(&tail))
            }
            Err(e) => format!("$ {line} → not run: {e:#}"),
        };
        done.runs.push(outcome);
    }
    if commands.len() > MAX_RUNS {
        done.runs.push(format!("{} more commands not run (at most {MAX_RUNS})", commands.len() - MAX_RUNS));
    }
    done
}

/// The path of `rel` inside `folder`, if it stays there: relative, no `..`, not in
/// `.git`, and no symbolic link on the way.
fn inside(folder: &Path, rel: &str) -> Result<PathBuf, String> {
    let p = Path::new(rel);
    let plain = !rel.is_empty() && p.components().all(|c| matches!(c, Component::Normal(_)));
    if !plain {
        return Err("not a plain relative path".into());
    }
    if p.components().next().is_some_and(|c| c.as_os_str() == ".git") {
        return Err("inside .git".into());
    }
    let mut at = folder.to_path_buf();
    for c in p.components() {
        at.push(c);
        if std::fs::symlink_metadata(&at).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err("through a symbolic link".into());
        }
    }
    Ok(at)
}

fn write(path: &Path, content: &str) -> Result<(), String> {
    if path.is_dir() {
        return Err("a folder is there".into());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, content).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use magi_backends::process::PrivateDir;

    #[test]
    fn blocks_change_only_the_copy() {
        let dir = PrivateDir::new().unwrap();
        std::fs::write(dir.file("old.md"), "old\n").unwrap();
        std::fs::write(dir.file("gone.md"), "x\n").unwrap();
        std::os::unix::fs::symlink("/etc", dir.file("link")).unwrap();
        let reply = "I did it.\n=== FILE: notes/new.md\n# New\ntext\n=== END\n=== MOVE: old.md -> archive/old.md\n\
                     === DELETE: gone.md\n=== FILE: ../escape.md\nx\n=== END\n=== FILE: .git/config\nx\n=== END\n\
                     === FILE: link/passwd\nx\n=== END\nDone.";
        let done = apply(dir.path(), reply, false, &AtomicBool::new(false));
        assert_eq!(std::fs::read_to_string(dir.file("notes/new.md")).unwrap(), "# New\ntext\n");
        assert!(dir.file("archive/old.md").exists() && !dir.file("old.md").exists() && !dir.file("gone.md").exists());
        assert_eq!(done.refused.len(), 3, "{:?}", done.refused);
        assert!(!dir.path().parent().unwrap().join("escape.md").exists());
        assert_eq!(done.said.trim(), "I did it.\nDone.");
        assert!(done.report().contains("written: notes/new.md"));
    }

    #[test]
    fn commands_run_in_the_folder() {
        let dir = PrivateDir::new().unwrap();
        let done = apply(dir.path(), "=== RUN: echo made > out.txt && cat out.txt", false, &AtomicBool::new(false));
        assert!(done.runs[0].contains("→ ok") && done.runs[0].contains("made"), "{:?}", done.runs);
        assert!(dir.file("out.txt").exists());
    }

    #[test]
    fn the_files_named_are_read_for_it() {
        let dir = PrivateDir::new().unwrap();
        std::fs::create_dir(dir.file("src")).unwrap();
        std::fs::write(dir.file("src/a.py"), "print('a')\n").unwrap();
        std::fs::write(dir.file("src/b.py"), "print('b')\n").unwrap();
        std::fs::write(dir.file(".env"), "TOKEN=x\n").unwrap();
        let b = bundle(dir.path(), "fix src/b.py, keep .env", 10_000);
        assert!(b.contains("src/a.py") && b.contains("--- src/b.py ---\nprint('b')"));
        assert!(!b.contains("print('a')"), "only what is named");
        assert!(!b.contains("TOKEN"), "never a credential file");
        assert!(bundle(dir.path(), "src/b.py", 10).is_empty(), "nothing when nothing fits");
    }

    #[test]
    fn what_was_begun_is_told_if_there_is_room() {
        let dir = PrivateDir::new().unwrap();
        // `cat` gives the prompt back.
        let spec = magi_backends::CommandSpec { argv: vec!["cat".into()], stdin: true, local: true };
        let order = Order { system: "", user: "the work", schema: None };
        let asked = |begun: Option<&str>, room: usize| {
            let backend = Backend::Cmd { name: "echo".into(), spec: spec.clone() };
            let local = StandIn {
                backend,
                effort: "off".into(),
                budget: WRITING.len() + order.user.len() + room,
                caged: false,
            };
            local.work(dir.path(), &order, begun, Duration::from_secs(5), &AtomicBool::new(false)).unwrap().text
        };
        let told = asked(Some("M a.rs"), 1_000);
        assert!(told.contains(&format!("the work\n\n{BEGUN}\nM a.rs")), "{told}");
        let tight = asked(Some("M a.rs"), 50);
        assert!(tight.contains("the work") && !tight.contains("M a.rs"), "the order comes first: {tight}");
        assert!(!asked(Some(""), 1_000).contains(BEGUN), "nothing was begun");
        assert!(!asked(None, 1_000).contains(BEGUN), "whoever only reads leaves nothing halfway");
    }

    #[test]
    fn provider_blocks_allow_takeover_but_user_stops_do_not() {
        assert!(StandIn::may_take_over("claude: You've hit your 5-hour limit"));
        assert!(StandIn::may_take_over("agy: starting bwrap: Argument list too long"));
        assert!(StandIn::may_take_over("claude: request stopped by the model's safety filters"));
        assert!(!StandIn::may_take_over("codex: interrupted"));
        assert!(!StandIn::may_take_over("Canceled"));
        assert!(!StandIn::may_take_over("cancelled"));
    }
}
