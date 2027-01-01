//! The workbench where magi runs the tests of a mission: in the copy, as the user would, or
//! in a cage with `[security] cage`. The dependencies installed in the
//! project but ignored by git (`node_modules`, `.venv`…) are missing from the copy: they
//! are lent to it for the run.

use crate::trial::Outcome;
use magi_backends::cage::{self, Loan};
use magi_backends::process::Output;
use magi_text as text;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

/// How long a run of the tests may take.
const LIMIT: Duration = Duration::from_secs(600);
/// Folders where dependencies are installed.
const DEPENDENCIES: [&str; 4] = ["node_modules", ".venv", "venv", "vendor"];
/// Folders lent at most (a monorepo has many).
const MAX_LOANS: usize = 24;
/// Lines of output kept: the telling ones, then the last ones.
const TELLING_LINES: usize = 24;
const LAST_LINES: usize = 6;

pub(crate) struct Bench {
    copy: PathBuf,
    loans: Vec<Loan>,
    caged: bool,
    works: bool,
}

impl Bench {
    pub fn new(project: &Path, copy: &Path, caged: bool) -> Bench {
        Bench { copy: copy.to_path_buf(), loans: loans(project, copy), caged, works: !caged || cage::works() }
    }

    /// The names of the folders lent: `node_modules, web/node_modules`.
    pub fn lent(&self) -> String {
        let name = |l: &Loan| l.at.strip_prefix(&self.copy).unwrap_or(&l.at).display().to_string();
        self.loans.iter().map(name).collect::<Vec<_>>().join(", ")
    }

    /// Runs the tests in the copy. What they leave there is for the caller to undo.
    pub fn run(&self, command: &str, cancel: &AtomicBool) -> Outcome {
        if !self.works {
            return Outcome::Impossible("cage = true, and bubblewrap does not work here".into());
        }
        let script = format!("{}{command}", self.prelude());
        match cage::run_in(&self.copy, &[self.copy.join(".git")], &self.loans, self.caged, &script, LIMIT, Some(cancel))
        {
            Ok(o) if o.ok => Outcome::Passed,
            Ok(o) => match cannot_run(&o, &self.copy) {
                Some(why) => Outcome::Impossible(why),
                None => Outcome::Failed { lines: digest(&o), before: false },
            },
            Err(e) if format!("{e}").contains("no reply within") => {
                Outcome::Impossible(format!("they did not finish in {} minutes", LIMIT.as_secs() / 60))
            }
            Err(e) => Outcome::Impossible(text::one_line(&format!("{e:#}"), 200)),
        }
    }

    /// Puts the lent programs in the path, and the copy's own Python code before what the
    /// virtual environment may have installed from the project itself.
    fn prelude(&self) -> String {
        let quoted = |p: PathBuf| format!("'{}'", p.display().to_string().replace('\'', "'\\''"));
        let programs: Vec<String> = self
            .loans
            .iter()
            .flat_map(|l| ["bin", ".bin"].map(|b| (l.from.join(b), l.at.join(b))))
            .filter(|(from, _)| from.is_dir())
            .map(|(_, at)| quoted(at) + ":")
            .collect();
        let mut s = String::new();
        if !programs.is_empty() {
            s.push_str(&format!("export PATH={}\"$PATH\"\n", programs.concat()));
        }
        if self.loans.iter().any(|l| l.from.join("pyvenv.cfg").is_file()) {
            s.push_str(&format!("export PYTHONPATH={}:{}\n", quoted(self.copy.clone()), quoted(self.copy.join("src"))));
        }
        s
    }
}

/// The dependencies the project has and the copy lacks, down to two folders deep.
fn loans(project: &Path, copy: &Path) -> Vec<Loan> {
    let folders = |dir: &Path| -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.path())
            .filter(|p| {
                let name = p.file_name().unwrap_or_default().to_string_lossy();
                !name.starts_with('.') && !DEPENDENCIES.contains(&&*name)
            })
            .collect();
        out.sort();
        out
    };
    let near = folders(copy);
    let deep: Vec<PathBuf> = near.iter().flat_map(|d| folders(d)).collect();
    let mut out = Vec::new();
    for place in [copy.to_path_buf()].into_iter().chain(near).chain(deep) {
        let Ok(rel) = place.strip_prefix(copy) else { continue };
        for name in DEPENDENCIES {
            let (from, at) = (project.join(rel).join(name), place.join(name));
            let real = std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_dir());
            // The cage leaves an empty folder where the loan was.
            let missing = std::fs::read_dir(&at).map_or(!at.exists(), |mut d| d.next().is_none());
            if real && missing && out.len() < MAX_LOANS {
                out.push(Loan { from, at });
            }
        }
    }
    out
}

/// The usual way to run all the tests of a project, if its files tell.
pub(crate) fn usual(copy: &Path) -> Option<&'static str> {
    let has = |f: &str| copy.join(f).is_file();
    let says = |f: &str, what: &str| std::fs::read_to_string(copy.join(f)).is_ok_and(|t| t.contains(what));
    let target = |line: &str| line.starts_with("test:");
    if has("Cargo.toml") {
        Some("cargo test --offline --quiet")
    } else if says("package.json", "\"test\":") && !says("package.json", "no test specified") {
        Some(match () {
            _ if has("pnpm-lock.yaml") => "pnpm test",
            _ if has("yarn.lock") => "yarn test",
            _ if has("bun.lock") || has("bun.lockb") => "bun run test",
            _ => "npm test",
        })
    } else if ["pytest.ini", "conftest.py", "tests/conftest.py"].iter().any(|f| has(f))
        || says("pyproject.toml", "pytest")
    {
        Some("python3 -m pytest -q")
    } else if has("go.mod") {
        Some("go test ./...")
    } else if std::fs::read_to_string(copy.join("Makefile")).is_ok_and(|t| t.lines().any(target)) {
        Some("make test")
    } else {
        python(copy)
    }
}

/// Python's own way, for a project that has tests and says nowhere how it runs them. The
/// tests say it: those that need pytest import it.
fn python(copy: &Path) -> Option<&'static str> {
    let tests = |dir: &Path| -> Vec<PathBuf> {
        let named = |p: &PathBuf| {
            let name = p.file_name().unwrap_or_default().to_string_lossy().into_owned();
            name.starts_with("test") && name.ends_with(".py") && p.is_file()
        };
        std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(named).collect()
    };
    let (inside, beside) = (tests(&copy.join("tests")), tests(copy));
    let uses_pytest = |p: &PathBuf| std::fs::read_to_string(p).is_ok_and(|t| t.contains("import pytest"));
    if inside.iter().chain(&beside).any(uses_pytest) {
        return Some("python3 -m pytest -q");
    }
    if !inside.is_empty() {
        // Tests that import each other are a package, and are found from outside it.
        let package = copy.join("tests/__init__.py").is_file();
        return Some(if package {
            "python3 -B -m unittest discover -s tests -t ."
        } else {
            "python3 -B -m unittest discover -s tests"
        });
    }
    (!beside.is_empty()).then_some("python3 -B -m unittest discover")
}

/// Does `command` already run everything that `usual` does? Same program and same words,
/// whatever the switches; none of those that pick some tests or leave some out.
pub(crate) fn runs_all(command: &str, usual: &str) -> bool {
    const PICKS: [&str; 16] = [
        "-k",
        "-m",
        "-p",
        "-t",
        "-run",
        "-short",
        "--lib",
        "--bin",
        "--bins",
        "--test",
        "--doc",
        "--example",
        "--lf",
        "--last-failed",
        "--ignore",
        "--package",
    ];
    // `python3 -m pytest` and `pytest`, `npm run test` and `npm test` are the same.
    let plain = |s: &str| s.replace("python3 ", "").replace("python ", "").replace("-m pytest", "pytest");
    let plain = |s: &str| plain(s).replace("-m unittest", "unittest").replace(" run test", " test");
    let (command, usual) = (plain(command), plain(usual));
    let words = |s: &str| -> Vec<String> {
        s.split_whitespace().filter(|w| !w.starts_with('-') && !w.contains('=')).map(String::from).collect()
    };
    let known: Vec<&str> = usual.split_whitespace().collect();
    let picks = command
        .split_whitespace()
        .map(|w| w.split('=').next().unwrap_or(w))
        .any(|w| !known.contains(&w) && (PICKS.contains(&w) || w.starts_with("--deselect") || w.starts_with("--skip")));
    !picks && words(&command) == words(&usual)
}

/// The output as clean lines, without the empty ones.
fn lines(o: &Output) -> Vec<String> {
    let all = text::clean(&format!("{}\n{}", o.stdout, o.stderr));
    all.lines().map(|l| text::one_line(l, 180)).filter(|l| !l.is_empty()).collect()
}

/// Why the tests could not even start, if the output shows it: that is a fault of this
/// machine or of the project's setup, not of the work.
fn cannot_run(o: &Output, copy: &Path) -> Option<String> {
    const NO_TESTS: [&str; 5] =
        ["no tests ran", "no test files found", "no tests found", "no test specified", "no tests to run"];
    const OUTSIDE: [&str; 6] = [
        "could not resolve host",
        "name resolution",
        "network is unreachable",
        "--offline was specified",
        "run without the `--offline`",
        "read-only file system",
    ];
    // As they are written: `ModuleNotFoundError` hides one of them.
    const CODES: [&str; 3] = ["EAI_AGAIN", "ENOTFOUND", "EROFS"];
    let lines = lines(o);
    if o.code == Some(127) {
        let why = lines.iter().rev().find(|l| l.contains("not found")).cloned();
        return Some(why.unwrap_or_else(|| "the command does not exist here".into()));
    }
    // `ModuleNotFoundError: No module named 'x'`, `Cannot find module 'x'`: missing here, or
    // a mistake in the work when x belongs to the project.
    let foreign = |l: &str| {
        let after = ["No module named ", "Cannot find module ", "Cannot find package "].iter().find_map(|m| {
            let rest = l.split_once(m)?.1;
            let name = rest.trim_start_matches(['\'', '"']).split(['\'', '"', ' ', ';']).next()?;
            (!name.is_empty()).then(|| name.to_string())
        });
        after.is_some_and(|name| {
            let top = name.split(['.', '/']).next().unwrap_or("");
            let own = |p: &str| copy.join(p).exists() || copy.join(format!("{p}.py")).exists();
            !name.starts_with(['.', '/']) && !own(top) && !own(&format!("src/{top}"))
        })
    };
    lines
        .iter()
        .find(|l| {
            let low = l.to_lowercase();
            NO_TESTS.iter().chain(&OUTSIDE).any(|w| low.contains(w))
                || CODES.iter().any(|c| l.contains(c))
                || foreign(l)
        })
        .cloned()
}

/// The lines of a failed run that say what is wrong: few, because every agent that reads
/// them pays for them.
fn digest(o: &Output) -> Vec<String> {
    const TELLING: [&str; 14] = [
        "error",
        "fail",
        "panicked",
        "assert",
        "expected",
        "received",
        "actual",
        "exception",
        "not ok",
        "left:",
        "right:",
        "✗",
        "✖",
        "×",
    ];
    let lines = lines(o);
    let telling = |l: &String| {
        let low = l.to_lowercase();
        TELLING.iter().any(|w| low.contains(w))
    };
    let mut keep: BTreeSet<usize> =
        lines.iter().enumerate().filter(|(_, l)| telling(l)).map(|(i, _)| i).take(TELLING_LINES).collect();
    keep.extend(lines.len().saturating_sub(LAST_LINES)..lines.len());
    let mut out: Vec<String> = keep.into_iter().map(|i| lines[i].clone()).collect();
    out.dedup();
    out
}

/// Ignore familiar runner timings and source locations. Test names, counts, exit
/// codes and the values in assertions all need their digits.
fn diagnostic(line: &str) -> String {
    let mut out = Vec::new();
    let mut words = line.split_whitespace().peekable();
    while let Some(word) = words.next() {
        if out.last() == Some(&"in") {
            let time = word.trim_end_matches([',', ';', ')']);
            let unit = time.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
            let is_unit = |s: &str| matches!(s, "s" | "ms" | "seconds");
            if unit.len() < time.len()
                && (is_unit(unit) || (unit.is_empty() && words.next_if(|s| is_unit(s)).is_some()))
            {
                out.push("<time>");
                continue;
            }
        }
        if let Some((path, position)) = word.split_once(':')
            && path.rsplit_once('.').is_some_and(|(_, ext)| ext.starts_with(|c: char| c.is_ascii_alphabetic()))
            && position.trim_end_matches(':').split(':').all(|n| n.parse::<u32>().is_ok())
        {
            out.push(path);
        } else {
            out.push(word);
        }
    }
    out.join(" ")
}

/// Do the tests fail now only as they already did? Times and line numbers aside. A failure
/// that says nothing is the same only as another one that said nothing.
pub(crate) fn same_failure(now: &Outcome, before: &Outcome) -> bool {
    let (Outcome::Failed { lines: now, .. }, Outcome::Failed { lines: before, .. }) = (now, before) else {
        return false;
    };
    let before: BTreeSet<String> = before.iter().map(|l| diagnostic(l)).collect();
    now.is_empty() == before.is_empty() && now.iter().all(|l| before.contains(&diagnostic(l)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::TempDir;

    fn output(stdout: &str, code: i32) -> Output {
        Output { stdout: stdout.into(), stderr: String::new(), ok: code == 0, code: Some(code) }
    }

    #[test]
    fn dependencies_are_lent_for_the_run() {
        let (project, copy) = (TempDir::new(), TempDir::new());
        for d in ["node_modules/.bin", "web/node_modules", ".venv/bin"] {
            std::fs::create_dir_all(project.0.join(d)).unwrap();
        }
        std::fs::write(project.0.join("node_modules/dep.js"), "dep").unwrap();
        std::fs::write(project.0.join(".venv/pyvenv.cfg"), "").unwrap();
        std::fs::create_dir(copy.0.join("web")).unwrap();
        let bench = Bench::new(&project.0, &copy.0, false);
        assert_eq!(bench.lent(), "node_modules, .venv, web/node_modules");
        assert!(bench.prelude().contains("/.venv/bin'") && bench.prelude().contains("PYTHONPATH="));
        if !bench.works {
            return;
        }
        let stop = AtomicBool::new(false);
        let test = "grep -q dep node_modules/dep.js && echo x > node_modules/dep.js && \
                    echo x > node_modules/made && echo x > left.log";
        assert_eq!(bench.run(test, &stop), Outcome::Passed);
        assert!(
            copy.0.join("left.log").exists() && !copy.0.join("node_modules").exists(),
            "the loan ends with the run"
        );
        assert_eq!(std::fs::read_to_string(project.0.join("node_modules/dep.js")).unwrap(), "dep");
        assert!(!project.0.join("node_modules/made").exists());
        assert_eq!(Bench::new(&project.0, &copy.0, false).loans.len(), 3);
        let failed = bench.run("echo 'expected 2'; echo 'fine'; exit 1", &stop);
        assert_eq!(failed, Outcome::Failed { lines: vec!["expected 2".into(), "fine".into()], before: false });
        let missing = bench.run("no-such-runner-magi --all", &stop);
        assert!(matches!(&missing, Outcome::Impossible(why) if why.contains("no-such-runner-magi")), "{missing:?}");
    }

    #[test]
    fn a_missing_dependency_is_not_a_fault_of_the_work() {
        let copy = TempDir::new();
        std::fs::create_dir(copy.0.join("shop")).unwrap();
        let why = |text: &str| cannot_run(&output(text, 1), &copy.0);
        assert!(why("ModuleNotFoundError: No module named 'requests'").is_some());
        assert!(why("ModuleNotFoundError: No module named 'shop.cart'").is_none(), "its own code: a real mistake");
        assert!(why("Error: Cannot find module 'express'").is_some());
        assert!(why("Error: Cannot find module './cart'").is_none());
        assert!(why("no tests ran in 0.01s").is_some());
        assert!(why("Error: getaddrinfo ENOTFOUND api.example.net").is_some());
        assert!(why("AssertionError: 1 != 2").is_none());
    }

    #[test]
    fn only_the_telling_lines_are_kept() {
        let noise = "compiling part\n".repeat(200);
        let o = output(&format!("{noise}test a ... FAILED\n  left: 1\n right: 2\n{noise}1 passed; 1 failed"), 101);
        let kept = digest(&o);
        assert!(kept.len() <= TELLING_LINES + LAST_LINES && kept[0] == "test a ... FAILED", "{kept:?}");
        assert_eq!((kept[1].as_str(), kept.last().map(String::as_str)), ("left: 1", Some("1 passed; 1 failed")));
        let was = |text: &str| Outcome::Failed { lines: vec![text.into()], before: false };
        assert!(same_failure(&was("test a FAILED in 3 s"), &was("test a FAILED in 12 s")));
        assert!(!same_failure(&was("test b FAILED"), &was("test a FAILED")));
        assert!(!same_failure(&was("x"), &Outcome::Passed));
        let silent = Outcome::Failed { lines: Vec::new(), before: false };
        assert!(!same_failure(&silent, &was("no such file")) && same_failure(&silent, &silent));
    }

    #[test]
    fn new_failures_stay_new_when_only_digits_differ() {
        let failed = |line: &str| Outcome::Failed { lines: vec![line.into()], before: false };
        let old = failed("test_1 FAILED src/lib2.rs:12:8: expected 2 got 3 in 0.75s");
        let now = "test_1 FAILED src/lib2.rs:23:1: expected 2 got 3 in 128ms";
        assert!(same_failure(&failed(now), &old));
        for (from, to) in
            [("test_1", "test_2"), ("lib2.rs", "lib3.rs"), ("expected 2", "expected 9"), ("got 3", "got 5")]
        {
            assert!(!same_failure(&failed(&now.replace(from, to)), &old), "{to}");
        }
        assert!(!same_failure(&failed("2 failed"), &failed("1 failed")));
        assert!(!same_failure(&failed("exit 101"), &failed("exit 1")));
    }

    #[test]
    fn the_usual_command_comes_from_the_files() {
        let copy = TempDir::new();
        assert_eq!(usual(&copy.0), None);
        for (makefile, command) in [
            ("test:\n\ttrue\n", Some("make test")),
            ("all:\n\ttrue\n\ntest: all\n\ttrue\n", Some("make test")),
            ("latest:\n\ttrue\n", None),
        ] {
            std::fs::write(copy.0.join("Makefile"), makefile).unwrap();
            assert_eq!(usual(&copy.0), command, "{makefile}");
        }
        std::fs::write(copy.0.join("package.json"), r#"{"scripts":{"test":"echo \"Error: no test specified\""}}"#)
            .unwrap();
        assert_eq!(usual(&copy.0), None, "npm's placeholder is not a test");
        std::fs::write(copy.0.join("package.json"), r#"{"scripts":{"test":"vitest run"}}"#).unwrap();
        assert_eq!(usual(&copy.0), Some("npm test"));
        std::fs::write(copy.0.join("Cargo.toml"), "").unwrap();
        assert!(usual(&copy.0).is_some_and(|c| c.starts_with("cargo test")));
    }

    #[test]
    fn a_python_project_says_it_with_its_tests() {
        let copy = TempDir::new();
        let write = |f: &str, text: &str| std::fs::write(copy.0.join(f), text).unwrap();
        std::fs::create_dir(copy.0.join("tests")).unwrap();
        write("tests/support.py", "import pytest");
        assert_eq!(usual(&copy.0), None, "a folder without tests in it");
        write("test_utils.py", "import unittest");
        assert_eq!(usual(&copy.0), Some("python3 -B -m unittest discover"));
        write("tests/test_cli.py", "import unittest");
        assert_eq!(usual(&copy.0), Some("python3 -B -m unittest discover -s tests"));
        write("tests/__init__.py", "");
        assert_eq!(usual(&copy.0), Some("python3 -B -m unittest discover -s tests -t ."));
        write("tests/test_api.py", "import pytest");
        assert_eq!(usual(&copy.0), Some("python3 -m pytest -q"));
    }

    #[test]
    fn a_command_that_picks_its_tests_does_not_run_them_all() {
        let unittest = "python3 -B -m unittest discover -s tests";
        let cargo = "cargo test --offline --quiet";
        for (command, usual) in [
            ("python3 -m unittest discover -s tests -v", unittest),
            ("cargo test --workspace", cargo),
            ("pytest", "python3 -m pytest -q"),
            ("npm run test", "npm test"),
            ("go test -v ./...", "go test ./..."),
        ] {
            assert!(runs_all(command, usual), "{command}");
        }
        for (command, usual) in [
            ("python3 -m unittest tests.test_cli", unittest),
            ("python3 -B -m unittest discover -s tests -k test_menu", unittest),
            ("python3 -B -m unittest discover -s tests -p 'test_c*.py'", unittest),
            ("cargo test --offline -p magi-text", cargo),
            ("cargo test --lib", cargo),
            ("cargo test parser", cargo),
            ("pytest -q -k 'not slow'", "python3 -m pytest -q"),
            ("pytest --deselect=tests/a.py::b", "python3 -m pytest -q"),
            ("pytest tests/test_a.py", "python3 -m pytest -q"),
            ("cd web && npm test", "npm test"),
            ("test -s MISSION.md", "npm test"),
        ] {
            assert!(!runs_all(command, usual), "{command}");
        }
    }
}
