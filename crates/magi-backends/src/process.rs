//! Avvio delle CLI dei modelli. Ogni chiamata:
//! - non riceve chiavi API (le CLI restano sull'accesso con abbonamento);
//! - gira in un proprio gruppo di processi, che viene ucciso tutto a fine tempo;
//! - ha l'output limitato, così una CLI impazzita non esaurisce la memoria;
//! - usa una cartella temporanea privata (0700) creata in modo esclusivo;
//! - si può fermare in ogni momento (tasto dell'utente, uscita da magi).

use anyhow::{Context, Result, anyhow, bail};
use magi_text::ids;
use std::io::{Read, Write};
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Oltre questa quantità l'output viene scartato (la CLI continua a girare).
pub const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

/// Chiavi API che le CLI userebbero al posto dell'account: magi non le passa mai.
pub const API_KEY_VARS: [&str; 7] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_AUTH_TOKEN",
    "OPENAI_API_KEY",
    "CODEX_API_KEY",
    "GEMINI_API_KEY",
    "GOOGLE_API_KEY",
    "GOOGLE_GENAI_API_KEY",
];

#[derive(Debug)]
pub struct Output {
    pub stdout: String,
    pub stderr: String,
    pub ok: bool,
}

/// Una CLI da avviare: programma e argomenti, testo per stdin, cartella, tempo
/// massimo, variabili in più e un segnale per fermarla prima.
pub struct Job<'a> {
    pub argv: &'a [String],
    pub stdin: Option<&'a str>,
    pub cwd: &'a Path,
    pub timeout: Duration,
    /// Variabili d'ambiente in più (per esempio una cartella temporanea privata).
    pub env: Vec<(&'static str, String)>,
    /// Se diventa vero, la CLI viene fermata con tutto il suo gruppo di processi.
    pub cancel: Option<&'a AtomicBool>,
}

impl<'a> Job<'a> {
    pub fn new(argv: &'a [String], cwd: &'a Path, timeout: Duration) -> Job<'a> {
        Job { argv, stdin: None, cwd, timeout, env: Vec::new(), cancel: None }
    }

    pub fn stdin(mut self, text: &'a str) -> Job<'a> {
        self.stdin = Some(text);
        self
    }

    pub fn env(mut self, key: &'static str, value: impl Into<String>) -> Job<'a> {
        self.env.push((key, value.into()));
        self
    }

    pub fn cancel(mut self, flag: Option<&'a AtomicBool>) -> Job<'a> {
        self.cancel = flag;
        self
    }
}

pub fn run(job: &Job) -> Result<Output> {
    let (prog, args) = job.argv.split_first().ok_or_else(|| anyhow!("comando vuoto"))?;
    let mut cmd = Command::new(prog);
    for var in API_KEY_VARS {
        cmd.env_remove(var);
    }
    cmd.args(args)
        .current_dir(job.cwd)
        // Le CLI non devono credersi annidate nella sessione che ha lanciato magi.
        .env_remove("CLAUDECODE")
        .env_remove("CLAUDE_CODE_ENTRYPOINT")
        .env("NO_COLOR", "1")
        .envs(job.env.iter().map(|(k, v)| (*k, v.as_str())))
        .stdin(if job.stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .process_group(0);
    let mut child = cmd.spawn().with_context(|| format!("avvio di {prog}"))?;
    let group = child.id();

    if let (Some(text), Some(mut pipe)) = (job.stdin, child.stdin.take()) {
        let text = text.to_string();
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        });
    }
    let out = child.stdout.take().map(capped_reader);
    let err = child.stderr.take().map(capped_reader);

    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        let cancelled = job.cancel.is_some_and(|c| c.load(Ordering::Relaxed));
        if cancelled || start.elapsed() > job.timeout {
            kill_group(group);
            let _ = child.kill();
            let _ = child.wait();
            if cancelled {
                bail!("{prog}: interrotto");
            }
            bail!("{prog}: nessuna risposta in {} s", job.timeout.as_secs());
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    // Eventuali figli rimasti con le pipe aperte bloccherebbero la lettura.
    kill_group(group);
    let join = |h: Option<std::thread::JoinHandle<String>>| h.and_then(|h| h.join().ok()).unwrap_or_default();
    Ok(Output { stdout: join(out), stderr: join(err), ok: status.success() })
}

fn capped_reader<R: Read + Send + 'static>(pipe: R) -> std::thread::JoinHandle<String> {
    std::thread::spawn(move || {
        let mut buf = Vec::new();
        let mut limited = pipe.take(MAX_OUTPUT);
        let _ = limited.read_to_end(&mut buf);
        // Il resto viene consumato e scartato, così la CLI non si blocca sulla pipe piena.
        let _ = std::io::copy(&mut limited.into_inner(), &mut std::io::sink());
        String::from_utf8_lossy(&buf).into_owned()
    })
}

/// Uccide l'intero gruppo di processi (la CLI e tutto ciò che ha avviato).
pub fn kill_group(group: u32) {
    let _ = Command::new("kill")
        .args(["-s", "KILL", "--", &format!("-{group}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Cartella temporanea privata: creata in modo esclusivo (un link simbolico
/// preparato da altri fa fallire la creazione), permessi 0700, cancellata alla fine.
pub struct PrivateDir {
    path: PathBuf,
}

impl PrivateDir {
    pub fn new() -> Result<PrivateDir> {
        for _ in 0..8 {
            let path = std::env::temp_dir().join(format!("magi-{}", ids::random_hex()));
            match std::fs::DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => return Ok(PrivateDir { path }),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e).context("cartella temporanea privata"),
            }
        }
        bail!("impossibile creare una cartella temporanea privata")
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn file(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for PrivateDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn sh(script: &str) -> Vec<String> {
        vec!["sh".into(), "-c".into(), script.into()]
    }

    #[test]
    #[allow(unsafe_code)] // l'unica eccezione del workspace: serve a simulare chiavi nell'ambiente
    fn api_keys_never_reach_the_clis() {
        // SAFETY: le variabili vengono solo aggiunte; nessun altro test le legge.
        unsafe {
            std::env::set_var("ANTHROPIC_API_KEY", "sk-ant-prova");
            std::env::set_var("OPENAI_API_KEY", "sk-prova");
            std::env::set_var("GEMINI_API_KEY", "prova");
        }
        let script = "echo ${ANTHROPIC_API_KEY:-nessuna}${OPENAI_API_KEY}${GEMINI_API_KEY}";
        let out = run(&Job::new(&sh(script), Path::new("/"), Duration::from_secs(5))).unwrap();
        assert_eq!(out.stdout.trim(), "nessuna");
    }

    #[test]
    fn timeout_kills_the_whole_group() {
        let dir = PrivateDir::new().unwrap();
        let marker = dir.file("vivo");
        // Un nipote che sopravvivrebbe al solo kill del figlio.
        let script = format!("(sleep 2; touch {}) & sleep 30", marker.display());
        let start = Instant::now();
        assert!(run(&Job::new(&sh(&script), dir.path(), Duration::from_millis(300))).is_err());
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!marker.exists(), "il processo nipote è sopravvissuto");
    }

    #[test]
    fn cancel_stops_the_whole_group() {
        let dir = PrivateDir::new().unwrap();
        let marker = dir.file("vivo");
        let argv = sh(&format!("(sleep 2; touch {}) & sleep 30", marker.display()));
        let flag = AtomicBool::new(false);
        let start = Instant::now();
        std::thread::scope(|s| {
            s.spawn(|| {
                std::thread::sleep(Duration::from_millis(200));
                flag.store(true, Ordering::Relaxed);
            });
            let err = run(&Job::new(&argv, dir.path(), Duration::from_secs(30)).cancel(Some(&flag))).unwrap_err();
            assert!(err.to_string().contains("interrotto"));
        });
        assert!(start.elapsed() < Duration::from_secs(5));
        std::thread::sleep(Duration::from_millis(2500));
        assert!(!marker.exists(), "il processo nipote è sopravvissuto");
    }

    #[test]
    fn extra_variables_reach_the_cli() {
        let argv = sh("echo $TMPDIR");
        let out = run(&Job::new(&argv, Path::new("/"), Duration::from_secs(5)).env("TMPDIR", "/privata")).unwrap();
        assert_eq!(out.stdout.trim(), "/privata");
    }

    #[test]
    fn output_is_capped() {
        let argv = sh("head -c 20000000 /dev/zero | tr '\\0' a");
        let out = run(&Job::new(&argv, Path::new("/"), Duration::from_secs(20))).unwrap();
        assert_eq!(out.stdout.len() as u64, MAX_OUTPUT);
        assert!(out.ok);
    }

    #[test]
    fn private_dir_is_private_and_temporary() {
        let dir = PrivateDir::new().unwrap();
        let path = dir.path().to_path_buf();
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o700);
        drop(dir);
        assert!(!path.exists());
    }
}
