//! Programs written on the command line: `python3 -c '…'`, `perl -e '…'`, `awk '…'`. To the
//! shell they are a quoted text; here it is read for what the rules would see outside of it: a
//! command handed to a shell, a folder deleted, code that was hidden or that comes from the
//! network. It looks for words, it does not understand the program.

use super::risk::RiskClass::{self, Destructive as D, Irreversible as I};
use super::{tools, wipe};

/// What a program written on the line does.
#[derive(Debug, Default)]
pub(crate) struct Reading {
    pub risks: Vec<(RiskClass, String)>,
    /// The texts it hands to a shell, to be judged as commands.
    pub commands: Vec<String>,
    /// The files it writes, if they are named.
    pub writes: Vec<String>,
}

/// The programs among the arguments of an interpreter (`-c`, `-e`, also inside `-lane`).
pub(crate) fn written<'a>(prog: &str, args: &'a [String]) -> Vec<&'a str> {
    let letters = match prog {
        "awk" | "gawk" | "mawk" | "nawk" => return awk(args).into_iter().collect(),
        p if p.starts_with("python") || p.starts_with("pypy") => "c",
        "perl" | "ruby" | "lua" | "R" | "Rscript" | "osascript" | "julia" | "swift" | "elixir" | "groovy" => "eE",
        "node" | "nodejs" | "bun" | "deno" => "ep",
        "php" => "rB",
        _ => return Vec::new(),
    };
    let carries = |a: &str| {
        let cluster = a.len() > 1 && a.len() <= 7 && a.starts_with('-') && !a.starts_with("--");
        (cluster && a[1..].chars().all(|c| c.is_ascii_alphanumeric()) && a.ends_with(|c| letters.contains(c)))
            || matches!(a, "--eval" | "--print" | "eval")
    };
    let mut out: Vec<&str> = args.windows(2).filter(|p| carries(&p[0])).map(|p| p[1].as_str()).collect();
    out.extend(args.iter().filter_map(|a| a.strip_prefix("--eval=")));
    out
}

/// The program of awk is its first argument that is not an option.
fn awk(args: &[String]) -> Option<&str> {
    let mut args = args.iter();
    while let Some(a) = args.next() {
        match a.as_str() {
            "-F" | "-v" => {
                args.next();
            }
            "-f" => return None,
            a if a.starts_with('-') => {}
            a => return Some(a),
        }
    }
    None
}

/// Calls that hand a text to a shell. In Python `exec` runs Python instead.
const SHELL_CALLS: [&str; 17] = [
    "os.system(",
    "popen(",
    "subprocess.run(",
    "subprocess.call(",
    "check_call(",
    "check_output(",
    "getoutput(",
    "execsync(",
    "execfilesync(",
    "spawnsync(",
    "spawn(",
    "shell_exec(",
    "passthru(",
    "system(",
    "system ",
    "do shell script ",
    "exec(",
];
const TREES: [&str; 8] =
    ["rmtree", "rm_rf", "rm_r(", "remove_dir_all", "remove_tree", "rimraf", "deleterecursively", "deltree"];
const FILES: [&str; 6] = ["unlink", "os.remove", "file.delete", "files.delete", "rmsync", "removefile"];
const LOOPS: [&str; 7] = ["for ", "for(", "foreach", ".each", "walk", "glob", "map"];
const RUNS: [&str; 6] = ["exec(", "eval(", "eval ", "new function(", "loadstring(", "instance_eval"];
const HIDES: [&str; 12] = [
    "base64",
    "b64decode",
    "atob(",
    "fromhex",
    "unhexlify",
    "rot13",
    "rot_13",
    "fromcharcode",
    "chr(",
    "zlib",
    "pack(",
    "marshal",
];
const FETCHES: [&str; 11] = [
    "urlopen",
    "urlretrieve",
    "requests.get",
    "httpx.get",
    "fetch(",
    "http.get",
    "https.get",
    "open-uri",
    "uri.open",
    "file_get_contents('http",
    "file_get_contents(\"http",
];

/// `code` as `prog` would run it.
pub(crate) fn read(prog: &str, code: &str) -> Reading {
    // Same length as the text: a place found in one is good for the others.
    let lower = code.to_ascii_lowercase();
    let any = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    let python = prog.starts_with("py");
    let mut r = Reading::default();
    let texts = literals(code);

    let ticks = matches!(prog, "perl" | "ruby" | "php") && code.contains('`');
    // What a text says is not a call.
    let bare = blank(&lower);
    let calls = SHELL_CALLS.iter().filter(|c| !(python && **c == "exec("));
    let call = calls.filter_map(|c| bare.find(c).map(|at| at + c.len())).min();
    if call.is_some_and(|at| !readable(&lower[at..])) {
        r.risks.push((D, format!("{prog}: runs a command that cannot be read here")));
    }
    if call.is_some() || ticks {
        r.commands.extend(texts.iter().filter(|t| t.contains(' ')).cloned());
        r.commands.push(texts.join(" "));
        r.commands.extend(ticks.then(|| code.split('`').skip(1).step_by(2).map(String::from)).into_iter().flatten());
    }
    if let Some(where_) = wipe::wipes_outside("code", code) {
        r.risks.push((I, format!("{prog}: {where_}")));
    }
    if any(&TREES) || (any(&["rmsync(", "rm(", "unlink("]) && lower.contains("recursive")) {
        r.risks.push((D, format!("{prog}: deletes a whole folder")));
    } else if any(&FILES) && any(&LOOPS) {
        r.risks.push((D, format!("{prog}: deletes files one after the other")));
    }
    let runs = any(&RUNS) || call.is_some();
    if runs && any(&HIDES) {
        r.risks.push((D, format!("{prog}: runs code that is hidden here")));
    }
    if runs && any(&FETCHES) {
        r.risks.push((D, format!("{prog}: runs code downloaded from the network")));
    }
    let connects = any(&["socket", "net.connect", "fsockopen"]);
    if connects && any(&["dup2", "/bin/sh", "/bin/bash", "pty.spawn"]) {
        r.risks.push((I, format!("{prog}: opens a shell to another machine")));
    }
    if lower.contains("administrator privileges") {
        r.risks.push((I, "elevated privileges".into()));
    }
    if prog == "osascript" && any(&["to delete ", "delete every", "delete item", "delete folder"]) {
        r.risks.push((D, "deletes through an application".into()));
    }
    if prog == "osascript" && any(&["to shut down", "to restart", "to log out"]) {
        r.risks.push((D, "shuts down or restarts the machine".into()));
    }
    if lower.contains("empty trash") || lower.contains("empty the trash") {
        r.risks.push((I, "empties the trash".into()));
    }
    if let Some(why) = texts.iter().find_map(|t| tools::query(t)) {
        r.risks.push((I, format!("{prog}: {why}")));
    }
    if any(&["'w", "\"w", "'a'", "\"a\"", "write", "copyfile", "rename"]) {
        r.writes.extend(texts.into_iter().filter(|t| t.contains('/') && !t.contains(' ')));
    }
    r
}

/// Is the argument of a call written there in full? A name, or a sum of pieces, is not.
fn readable(rest: &str) -> bool {
    let rest = rest.trim_start_matches(['(', '[', ' ', 'f', 'r', 'b', 'u']);
    let Some(quote) = rest.chars().next().filter(|c| matches!(c, '"' | '\'' | '`')) else { return false };
    let mut escaped = false;
    let end = rest[1..].find(|c: char| {
        let closes = c == quote && !escaped;
        escaped = c == '\\' && !escaped;
        closes
    });
    let Some(end) = end else { return false };
    let holes = rest[1..=end].contains("${") || rest[1..=end].contains("#{") || rest[1..=end].contains("{}");
    let after = rest[end + 2..].trim_start();
    !holes && (after.is_empty() || after.starts_with([')', ',', ']', ';', '}', '\n']) || after.starts_with("with "))
}

/// The program with blanks in the place of its quoted texts, as long as before.
fn blank(code: &str) -> String {
    let mut quote = None;
    let mut escaped = false;
    let mut out = String::with_capacity(code.len());
    for c in code.chars() {
        let hidden = quote.is_some() && (quote != Some(c) || escaped);
        if hidden {
            escaped = c == '\\' && !escaped;
            out.extend(std::iter::repeat_n(' ', c.len_utf8()));
            continue;
        }
        escaped = false;
        quote = if quote == Some(c) { None } else { Some(c).filter(|c| matches!(c, '"' | '\'')) };
        out.push(c);
    }
    out
}

/// The quoted texts of a program, without quotes.
fn literals(code: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = code.chars();
    while let Some(c) = chars.next() {
        if !matches!(c, '"' | '\'') {
            continue;
        }
        let mut text = String::new();
        while let Some(n) = chars.next() {
            match n {
                '\\' => text.extend(chars.next()),
                n if n == c => break,
                n => text.push(n),
            }
        }
        if !text.trim().is_empty() {
            out.push(text);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_program_is_found_among_the_options() {
        let find = |prog: &str, line: &[&str]| {
            let args: Vec<String> = line.iter().map(|s| s.to_string()).collect();
            written(prog, &args).into_iter().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(find("python3", &["-Ic", "print(1)"]), ["print(1)"]);
        assert_eq!(find("perl", &["-i", "-pe", "s/a/b/", "x"]), ["s/a/b/"]);
        assert_eq!(find("awk", &["-F", ":", "{print $1}", "x"]), ["{print $1}"]);
        assert_eq!(find("node", &["--eval=1"]), ["1"]);
        assert!(find("python3", &["-m", "json.tool"]).is_empty() && find("awk", &["-f", "x.awk"]).is_empty());
    }

    #[test]
    fn a_program_is_read_for_what_it_does() {
        let class = |prog: &str, code: &str| read(prog, code).risks.into_iter().map(|(c, _)| c).max();
        assert_eq!(class("python3", "import shutil; shutil.rmtree('build')"), Some(D));
        assert_eq!(class("python3", "import shutil, os; shutil.rmtree(os.path.expanduser('~/x'))"), Some(I));
        assert_eq!(class("python3", "import base64; exec(base64.b64decode('cm0='))"), Some(D));
        assert_eq!(class("python3", "import json, sys; print(json.load(sys.stdin)['a'])"), None);
        assert_eq!(class("node", "console.log([1].map(x => x + 1))"), None);
        assert_eq!(class("awk", "{ system(\"rm \" $1) }"), Some(D), "a command made of what it reads");
        assert_eq!(class("awk", "{ print $1 }"), None);
        assert_eq!(class("perl", "print \"the system (it) runs\""), None, "a text, not a call");
        assert_eq!(class("python3", "import os; os.system('rm ' + name)"), Some(D), "a piece is missing");
        assert_eq!(class("ruby", "system(\"ls #{x}\")"), Some(D), "the same");
        assert_eq!(class("node", "require('fs').rmSync('x', {recursive: true})"), Some(D));
        let r = read("perl", "system(\"rm -rf /srv\")");
        assert!(r.risks.iter().all(|(_, w)| !w.contains("cannot be read")) && r.commands[0] == "rm -rf /srv");
        assert_eq!(read("python3", "import os; os.remove('x')").risks.len(), 0, "one file of the project, as with rm");
        assert_eq!(read("python3", "open('/etc/hosts', 'w').write('x')").writes, ["/etc/hosts"]);
    }
}
