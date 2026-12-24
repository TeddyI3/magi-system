//! The user's commands: captured (output in the TUI's transcript) or direct, with
//! the real terminal, for interactive programs. (The git information of the prompt
//! lives in `magi-git`.)
//!
//! It does not know the TUI: the events leave through an `emit` function given by the caller.

use magi_router::lexer;
use magi_text as text;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

/// A line longer than this is split (a binary stream without newlines does not exhaust the memory).
const MAX_LINE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum ShellEvent {
    Out { text: String, is_err: bool },
    Done(i32),
}

/// Receives the events; returns `false` if nobody is listening any more.
pub type Emit = Arc<dyn Fn(ShellEvent) -> bool + Send + Sync>;

pub struct Running {
    pub pid: u32,
    pub cmd: String,
}

fn base(shell: &str, cmd: &str, cwd: &Path, env: &[(String, String)]) -> Command {
    let mut c = Command::new(shell);
    c.arg("-c").arg(cmd).current_dir(cwd).env("MAGI", "1");
    for (k, v) in env {
        c.env(k, v);
    }
    c
}

/// Starts the command in its own process group and forwards stdout/stderr line by line.
pub fn spawn_captured(
    shell: &str,
    cmd: &str,
    cwd: &Path,
    env: &[(String, String)],
    emit: Emit,
) -> std::io::Result<Running> {
    let mut child = base(shell, cmd, cwd, env)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()?;
    let pid = child.id();
    let readers = [
        child.stdout.take().map(|p| forward(p, false, emit.clone())),
        child.stderr.take().map(|p| forward(p, true, emit.clone())),
    ];
    std::thread::spawn(move || {
        let code = child.wait().map(|s| s.code().unwrap_or(130)).unwrap_or(1);
        for r in readers.into_iter().flatten() {
            let _ = r.join();
        }
        emit(ShellEvent::Done(code));
    });
    Ok(Running { pid, cmd: cmd.to_string() })
}

fn forward<R: Read + Send + 'static>(r: R, is_err: bool, emit: Emit) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let mut reader = BufReader::new(r);
        let mut buf = Vec::new();
        loop {
            buf.clear();
            let n = (&mut reader).take(MAX_LINE as u64).read_until(b'\n', &mut buf).unwrap_or(0);
            if n == 0 {
                break;
            }
            let line = text::clean(String::from_utf8_lossy(&buf).trim_end_matches(['\n', '\r']));
            if !emit(ShellEvent::Out { text: line, is_err }) {
                break;
            }
        }
    })
}

/// Interrupts the whole process group of the running command.
pub fn interrupt(pid: u32) {
    let _ = Command::new("kill")
        .args(["-s", "INT", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Runs a command with the real terminal (vim, htop, ssh, …).
pub fn run_direct(shell: &str, cmd: &str, cwd: &Path, env: &[(String, String)]) -> i32 {
    base(shell, cmd, cwd, env)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map(|s| s.code().unwrap_or(130))
        .unwrap_or(127)
}

/// The words of the first command of a line and the position of the program (after
/// sudo, env and assignments).
fn first_command(cmd: &str) -> (Vec<String>, Option<usize>) {
    let parsed = lexer::parse(cmd);
    let words = parsed.commands.into_iter().next().map(|c| c.words).unwrap_or_default();
    let at = words.iter().position(|w| {
        !matches!(w.as_str(), "sudo" | "doas" | "env" | "exec" | "command" | "nohup") && !w.contains('=')
    });
    (words, at)
}

fn base_name(word: &str) -> &str {
    word.rsplit('/').next().unwrap_or(word)
}

/// Is `name` a program the shell would find: a path to a file, or a file on `path`
/// (a `PATH` value)? magi's own words never hide a real program of the same name.
pub fn on_path(name: &str, path: Option<&str>) -> bool {
    if name.is_empty() {
        return false;
    }
    if name.contains('/') {
        return std::path::Path::new(name).exists();
    }
    path.unwrap_or_default().split(':').filter(|d| !d.is_empty()).any(|d| std::path::Path::new(d).join(name).is_file())
}

/// Do two lines start the same program the same way, whatever the data they give it?
/// `hawk scan ""` and `hawk scan "x.org"` do; an empty word stands for any other.
pub fn same_start(a: &str, b: &str) -> bool {
    let words = |cmd: &str| {
        let (words, at) = first_command(cmd);
        at.map(|i| words[i..].to_vec()).unwrap_or_default()
    };
    let (a, b) = (words(a), words(b));
    let same = a.iter().zip(&b).take_while(|(x, y)| x == y || x.is_empty()).count();
    same >= 1 && same >= a.len().saturating_sub(1).min(3)
}

/// The main program of a line, for the log and to decide whether it needs the real
/// terminal.
pub fn program(cmd: &str) -> String {
    let (words, at) = first_command(cmd);
    at.map(|i| base_name(&words[i]).to_string()).unwrap_or_default()
}

/// Does the command want the real terminal? The `interactive` programs do, but an
/// interpreter (python, node, a shell) only if it starts without a script, a module
/// or code to run: `python3 -m unittest` just prints, and its output must stay in
/// the transcript.
pub fn needs_terminal(cmd: &str, interactive: &[String]) -> bool {
    const INTERPRETERS: [&str; 10] =
        ["python", "python3", "node", "ipython", "bash", "zsh", "fish", "sh", "dash", "irb"];
    const RUN_CODE: [&str; 6] = ["-c", "-m", "-e", "--eval", "--command", "-p"];
    let (words, at) = first_command(cmd);
    let Some(at) = at else { return false };
    let prog = base_name(&words[at]);
    if !interactive.iter().any(|p| p == prog) {
        return false;
    }
    !INTERPRETERS.contains(&prog)
        || words[at + 1..].iter().all(|a| a.starts_with('-') && !RUN_CODE.contains(&a.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::mpsc;

    #[test]
    fn program_names() {
        assert_eq!(program("sudo /usr/bin/vim x"), "vim");
        assert_eq!(program("EDITOR=x nvim"), "nvim");
        assert_eq!(program("ls -la"), "ls");
        assert_eq!(program("\"htop\""), "htop");
    }

    #[test]
    fn the_data_does_not_change_which_program_starts() {
        assert!(same_start("hawk scan \"\"", "hawk scan \"x.org\" --all"));
        assert!(same_start("hawk \"\" --out \"\"", "hawk \"x.org\" --out f.json"));
        assert!(same_start("python -m hawk scan \"\"", "python -m hawk scan 'x'") && same_start("make", "make -j4"));
        assert!(!same_start("python -m hawk scan \"\"", "python -m pytest") && !same_start("hawk scan \"\"", "ls"));
        assert!(!same_start("hawk scan \"\"", "hawk --help") && !same_start("", "ls"));
    }

    #[test]
    fn interpreters_want_the_terminal_only_as_a_repl() {
        let list: Vec<String> = ["vim", "python3", "node", "bash", "htop"].map(String::from).to_vec();
        let t = |cmd: &str| needs_terminal(cmd, &list);
        assert!(t("vim notes.md") && t("sudo htop"));
        assert!(t("python3") && t("python3 -i") && t("bash --norc"), "REPLs do");
        assert!(!t("python3 -m unittest 2>&1 | tail -3"), "a module just prints");
        assert!(!t("python3 script.py") && !t("node -e 'console.log(1)'") && !t("bash deploy.sh"));
        assert!(!t("ls -la") && !t("cat x | python3"), "the first command counts");
    }

    #[test]
    fn output_is_cleaned_and_lines_are_bounded() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let emit: Emit = Arc::new(move |e| tx.lock().unwrap().send(e).is_ok());
        let script = "printf '\\033]0;title\\007ok\\n'; head -c 40000 /dev/zero | tr '\\0' x";
        spawn_captured("/bin/sh", script, Path::new("/"), &[], emit).unwrap();
        let mut lines = Vec::new();
        loop {
            match rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
                ShellEvent::Out { text, .. } => lines.push(text),
                ShellEvent::Done(code) => {
                    assert_eq!(code, 0);
                    break;
                }
            }
        }
        assert_eq!(lines[0], "ok");
        assert!(lines[1..].iter().all(|l| l.len() <= MAX_LINE));
        assert_eq!(lines[1..].iter().map(String::len).sum::<usize>(), 40000);
    }
}
