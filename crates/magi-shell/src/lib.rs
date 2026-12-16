//! I comandi dell'utente: in cattura (output nella scrollback della TUI) o in
//! modalità diretta, col terminale reale, per i programmi interattivi. Più le
//! informazioni git mostrate nel prompt e passate al consiglio.
//!
//! Non conosce la TUI: gli eventi escono da una funzione `emit` fornita da chi chiama.

use magi_router::lexer;
use magi_text as text;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Arc;

/// Una riga più lunga di così viene spezzata (un flusso binario senza a capo non esaurisce la memoria).
const MAX_LINE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq)]
pub enum ShellEvent {
    Out { text: String, is_err: bool },
    Done(i32),
}

/// Riceve gli eventi; restituisce `false` se nessuno ascolta più.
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

/// Avvia il comando nel suo gruppo di processi e inoltra stdout/stderr riga per riga.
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

/// Interrompe l'intero gruppo di processi del comando in corso.
pub fn interrupt(pid: u32) {
    let _ = Command::new("kill")
        .args(["-s", "INT", "--", &format!("-{pid}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Esegue un comando col terminale reale (vim, htop, ssh, …).
pub fn run_direct(shell: &str, cmd: &str, cwd: &Path, env: &[(String, String)]) -> i32 {
    base(shell, cmd, cwd, env)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
        .map(|s| s.code().unwrap_or(130))
        .unwrap_or(127)
}

/// Il programma principale di una riga (dopo sudo, env e assegnazioni), per
/// decidere se ha bisogno del terminale reale.
pub fn program(cmd: &str) -> String {
    let parsed = lexer::parse(cmd);
    let words = parsed.commands.first().map(|c| c.words.as_slice()).unwrap_or_default();
    let first = words
        .iter()
        .find(|w| !matches!(w.as_str(), "sudo" | "doas" | "env" | "exec" | "command" | "nohup") && !w.contains('='))
        .map(String::as_str)
        .unwrap_or("");
    first.rsplit('/').next().unwrap_or(first).to_string()
}

/// `git` senza effetti collaterali: niente fsmonitor (in un repository ostile
/// può eseguire un programma), niente lock, niente richieste di credenziali.
fn git(cwd: &Path) -> Command {
    let mut c = Command::new("git");
    c.args(["-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false"])
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null());
    c
}

pub fn git_branch(cwd: &Path) -> Option<String> {
    let out = git(cwd).args(["rev-parse", "--abbrev-ref", "HEAD"]).output().ok()?;
    out.status.success().then(|| text::one_line(&String::from_utf8_lossy(&out.stdout), 80))
}

pub fn git_status(cwd: &Path) -> String {
    git(cwd)
        .args(["status", "-sb", "--ahead-behind"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| text::clean(&String::from_utf8_lossy(&o.stdout)).lines().take(25).collect::<Vec<_>>().join("\n"))
        .unwrap_or_default()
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
    fn output_is_cleaned_and_lines_are_bounded() {
        let (tx, rx) = mpsc::channel();
        let tx = Mutex::new(tx);
        let emit: Emit = Arc::new(move |e| tx.lock().unwrap().send(e).is_ok());
        let script = "printf '\\033]0;titolo\\007ok\\n'; head -c 40000 /dev/zero | tr '\\0' x";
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
