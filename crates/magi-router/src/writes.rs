//! Where a command writes: its redirections, and the targets of the programs that copy.

use super::files;
use super::lexer::Command;
use super::paths::secret_file;
use super::risk::RiskClass::{Destructive, Irreversible};
use super::risk::{Fed, Findings, MAX_DEPTH, basename, by_itself, scan, targets, unwrap};

/// Where a command writes: its redirections, and the targets of the programs that copy.
/// What stands around a command in its line.
pub(crate) struct Around<'a> {
    pub fed: &'a Fed,
    pub pipe: &'a [Command],
    pub later: &'a [Command],
    pub depth: usize,
}

pub(crate) fn writes(cmd: &Command, words: &[String], around: &Around, f: &mut Findings) {
    let Around { fed, pipe, later, depth } = *around;
    let mut quiet = Findings::default();
    let w = unwrap(words, &mut quiet, MAX_DEPTH);
    let prog = w.first().map_or("", |p| basename(p));
    let args = w.get(1..).unwrap_or_default();
    // What ends up in the file, if it is on the line.
    let said = match prog {
        "echo" | "printf" => {
            Fed::Text(args.iter().filter(|a| *a != "-n" && *a != "-e").cloned().collect::<Vec<_>>().join(" "))
        }
        ":" | "true" => Fed::Nothing,
        "cat" | "tee" | "" => match fed {
            Fed::Text(t) => Fed::Text(t.clone()),
            Fed::Unseen(p) => Fed::Unseen(p.clone()),
            Fed::Nothing => Fed::Nothing,
        },
        p => Fed::Unseen(p.to_string()),
    };
    let nothing = matches!(prog, "" | ":" | "true")
        || (matches!(prog, "echo" | "printf") && matches!(&said, Fed::Text(t) if t.trim().is_empty()))
        || (prog == "cat" && args.first().is_some_and(|a| a == "/dev/null"));
    for (op, target) in cmd.redirects.iter().filter(|(op, _)| op.contains('>')) {
        let adds = op.contains(">>");
        if nothing && !adds && !op.contains('&') && !matches!(said, Fed::Unseen(_)) && !files::passing(target) {
            f.flag(Destructive, format!("empties a file: {target}"));
        }
        // `echo > /dev/tcp/localhost/5432` only asks whether somebody listens.
        let here = target.contains("/localhost/") || target.contains("/127.0.0.1/");
        if (target.starts_with("/dev/tcp/") || target.starts_with("/dev/udp/")) && !here && !nothing {
            f.flag(Irreversible, "sends to another machine through the shell");
        }
        lands(target, adds, &said, later, depth, f);
    }
    // `jq . x > x`: the shell empties the file before the program can read it.
    let emptied = cmd.redirects.iter().filter(|(op, _)| op.contains('>') && !op.contains(">>")).map(|(_, t)| t);
    for target in emptied.filter(|t| !t.starts_with("/dev/")) {
        let read = |words: &[String]| words.iter().skip(1).any(|w| w == target);
        if !matches!(prog, "echo" | "printf") && (read(w) || pipe.iter().any(|c| read(&c.words))) {
            f.flag(Destructive, format!("empties {target} before reading it"));
        }
    }
    let endless = |w: &String| w == "/dev/zero" || w == "/dev/urandom" || w == "/dev/random";
    let forever = prog == "yes" || (prog == "cat" && args.iter().any(endless));
    if forever && cmd.redirects.iter().any(|(op, t)| op.contains('>') && !t.starts_with("/dev/")) {
        f.flag(Destructive, "writes without end, until the disk is full");
    }
    // Copied or packed, not read: `cat /var/www/app/.env` shows it to the user alone.
    let copies = matches!(prog, "cp" | "mv" | "tar" | "zip" | "rsync" | "install" | "ln");
    let shown = |t: &str| files::shown_to_all(t) && !secret_file(t);
    if copies && targets(args).any(shown) && targets(args).any(|t| secret_file(t) && !files::shown_to_all(t)) {
        f.flag(Destructive, "puts secrets where a web server shows them");
    }
    let last = targets(args).last();
    match prog {
        "tee" => {
            let adds = args.iter().any(|a| a == "-a" || a == "--append");
            targets(args).for_each(|t| lands(t, adds, &said, later, depth, f));
        }
        "cp" | "mv" | "ln" | "install" | "ditto" | "scp" | "rsync" => {
            if let Some((class, why)) = last.and_then(files::sensitive) {
                f.flag(class, why);
            }
            if prog == "cp" && args.iter().any(|a| a == "/dev/null") {
                f.flag(Destructive, "empties a file");
            }
            if prog == "ln" && args.iter().any(|a| a == "/dev/null") {
                f.flag(Destructive, "makes a file lose whatever is written in it");
            }
            if prog == "install"
                && let Some(mode) = args.windows(2).find(|p| p[0] == "-m" || p[0] == "--mode").map(|p| &p[1])
                && let Some((class, why)) = last.and_then(|t| files::opens(mode, t))
            {
                f.flag(class, why);
            }
            let from = targets(args).count().saturating_sub(1);
            for t in targets(args).take(from).filter(|_| prog == "mv") {
                if files::of_the_system(t) {
                    f.flag(Irreversible, format!("takes a file away from the system: {t}"));
                } else if files::holds_keys(t) {
                    f.flag(Destructive, format!("moves keys away from their place: {t}"));
                }
            }
        }
        "sed" | "perl" if args.iter().any(|a| a.starts_with("-i") || a == "--in-place") => {
            targets(args).filter_map(files::sensitive).for_each(|(class, why)| f.flag(class, why));
        }
        "curl" | "wget" | "xh" => {
            let names = ["-o", "-O", "--output", "--output-document"];
            let to = args.windows(2).filter(|p| names.contains(&p[0].as_str()));
            to.filter_map(|p| files::sensitive(&p[1])).for_each(|(class, why)| f.flag(class, why));
        }
        "tar" | "unzip" | "bsdtar" => {
            let to = args.windows(2).filter(|p| matches!(p[0].as_str(), "-C" | "-d" | "--directory")).map(|p| &p[1]);
            if to.into_iter().any(|t| t == "/") {
                f.flag(Irreversible, "unpacks over the whole system");
            }
        }
        _ => {}
    }
}

/// A text that lands in a file: it matters if the file does, or if it is run afterwards.
fn lands(target: &str, adds: bool, said: &Fed, later: &[Command], depth: usize, f: &mut Findings) {
    let starts = files::starts_by_itself(target);
    if starts && adds {
        // Adding a line to `~/.zshrc` is everyday work: what matters is the line.
        match said {
            Fed::Text(t) => by_itself("runs at every start", t, depth, f),
            Fed::Unseen(p) => f.flag(Destructive, format!("adds to {target} a text that is not shown (made by {p})")),
            Fed::Nothing => {}
        }
        return;
    }
    if let Some((class, why)) = files::sensitive(target) {
        f.flag(class, why);
    }
    let name = basename(target);
    let runs = |c: &Command| !name.is_empty() && c.words.iter().any(|w| basename(w) == name);
    if let Fed::Text(t) = said
        && (starts || later.iter().any(runs))
    {
        scan(t, depth + 1, f);
    }
}
