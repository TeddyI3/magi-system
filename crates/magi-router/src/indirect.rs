//! Commands that run something else. What they run is on the line, in other clothes (a variable
//! set just before, the words of `echo` before `| sh`, a here-document), or it is not there at
//! all: then nobody can judge it by reading, and that is worth a question.

use super::lexer::{self, Command};
use std::collections::BTreeMap;

/// Programs that turn an unreadable text into one that can run.
const DECODERS: [&str; 13] = [
    "base64", "base32", "xxd", "openssl", "uudecode", "gunzip", "gzip", "zcat", "bunzip2", "rev", "tr", "gpg",
    "hexdump",
];

/// Names of variables that hold a program chosen by the user.
const USUAL: [&str; 6] = ["EDITOR", "VISUAL", "PAGER", "SHELL", "BROWSER", "TERMINAL"];

/// The text that a here-document gives to a command.
#[derive(Debug, PartialEq)]
pub(crate) struct Document {
    pub tag: String,
    pub text: String,
    /// The commands in it that the shell runs before anybody reads it: `$(…)`, unless the tag
    /// stands in quotes.
    pub runs: Vec<String>,
}

/// A line without its here-documents, and each of them. An opening whose end is not there is
/// left alone: what follows may well be commands.
pub(crate) fn documents(src: &str) -> (String, Vec<Document>) {
    if !src.contains("<<") {
        return (src.to_string(), Vec::new());
    }
    let lines: Vec<&str> = src.split('\n').collect();
    let (mut kept, mut found) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < lines.len() {
        kept.push(lines[i]);
        i += 1;
        for (tag, quoted) in tags(lines[i - 1]) {
            let Some(len) = lines[i..].iter().position(|l| l.trim_start_matches('\t') == tag) else { continue };
            let text = lines[i..i + len].join("\n");
            // In there a quote is a character like the others.
            let runs = if quoted { Vec::new() } else { lexer::parse(&format!("\"{}\"", text.replace('"', ""))).nested };
            found.push(Document { tag, text, runs });
            i += len + 1;
        }
    }
    (kept.join("\n"), found)
}

/// The tags of the here-documents a line opens, and whether each stands in quotes.
fn tags(line: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut rest = line;
    while let Some(at) = rest.find("<<") {
        let after = &rest[at + 2..];
        // `<<<` is a here-string: its text is on the line.
        if after.starts_with('<') {
            rest = after.trim_start_matches('<');
            continue;
        }
        let word = after.trim_start_matches('-').trim_start();
        let bare = word.trim_start_matches(['"', '\'', '\\']);
        let end = bare.find(|c: char| !c.is_alphanumeric() && c != '_').unwrap_or(bare.len());
        if end > 0 {
            out.push((bare[..end].to_string(), bare.len() < word.len()));
        }
        rest = after;
    }
    out
}

/// What the variables of a line hold, command after command.
#[derive(Debug, Default)]
pub(crate) struct Variables {
    known: BTreeMap<String, String>,
    /// How many `if`, `for`, `case`… are open: what is set in there may not be what is left.
    inside: usize,
}

impl Variables {
    /// The words of a command as it finds them.
    pub(crate) fn expand(&self, words: &[String]) -> Vec<String> {
        expand(words, &self.known)
    }

    /// What `c` sets, for the commands after it.
    pub(crate) fn follow(&mut self, c: &Command) {
        const SETS: [&str; 6] = ["export", "local", "readonly", "declare", "typeset", "set"];
        const OPENS: [&str; 6] = ["if", "for", "while", "until", "case", "select"];
        const LEADS: [&str; 8] = ["if", "then", "elif", "else", "while", "until", "do", "{"];
        let words = c.words.as_slice();
        let opens = words.iter().take(2).any(|w| OPENS.contains(&w.as_str()));
        if words.first().is_some_and(|w| matches!(w.as_str(), "fi" | "done" | "esac")) {
            self.inside = self.inside.saturating_sub(1);
        }
        // `for d in a b`: it is one after the other, and here all of them.
        if let [f, name, i, values @ ..] = words
            && (f == "for" && i == "in" && !values.is_empty())
            && !values.iter().any(|v| v.contains(['$', '`']))
        {
            self.keep(name, values.join(" "));
        } else {
            let words = words.iter().skip_while(|w| LEADS.contains(&w.as_str()));
            for w in words.skip_while(|w| SETS.contains(&w.as_str())) {
                match w.split_once('=') {
                    Some((name, value)) if is_name(name) && !value.contains("$(") && !value.contains('`') => {
                        self.set(name, value);
                    }
                    _ if w.starts_with('-') => {}
                    _ => break,
                }
            }
        }
        self.inside += usize::from(opens);
    }

    fn set(&mut self, name: &str, value: &str) {
        // What it holds is decided here, whatever happens later to the variables in it.
        let mut value = expand(&[value.to_string()], &self.known).join(" ");
        if let Some(old) = self.known.get(name).filter(|old| self.inside > 0 && **old != value) {
            // One branch or the other: it may hold either.
            value = format!("{old} {value}");
        }
        self.keep(name, value);
    }

    fn keep(&mut self, name: &str, value: String) {
        if value.len() > MAX_VALUE {
            self.known.remove(name);
        } else {
            self.known.insert(name.to_string(), value);
        }
    }
}

/// No list of files typed by hand is longer. `a=$a$a`, over and over, would fill the memory.
const MAX_VALUE: usize = 4_096;

/// `for f in *.wav; do mv "$f" out.wav; done`: only the last one is left. A target without an
/// extension may be a folder.
pub(crate) fn collides(commands: &[Command]) -> Option<&str> {
    // What changes at every turn: the variable of the loop, and whatever is made from it.
    let mut each: Vec<&str> = Vec::new();
    for c in commands {
        let words: Vec<&str> = c.words.iter().map(String::as_str).skip_while(|w| *w == "do").collect();
        let turns = |w: &str| {
            let one = |n: &&str| w.contains(&format!("${n}")) || w.contains(&format!("${{{n}"));
            each.iter().any(one) || w.contains("$((")
        };
        match words.as_slice() {
            ["for", name, "in", ..] => each = vec![name],
            ["done", ..] => each.clear(),
            ["mv" | "cp", .., from, to] => {
                let file = to.rsplit('/').next().is_some_and(|n| n.contains('.') && !n.starts_with('.'));
                if !each.is_empty() && turns(from) && !turns(to) && file {
                    return c.words.last().map(String::as_str);
                }
            }
            [first, ..] if !each.is_empty() => {
                if let Some((name, _)) = first.split_once('=').filter(|(n, value)| is_name(n) && turns(value)) {
                    each.push(name);
                }
            }
            _ => {}
        }
    }
    None
}

fn is_name(s: &str) -> bool {
    let word = s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
    word && !s.is_empty() && !s.starts_with(|c: char| c.is_ascii_digit())
}

/// The name, if the whole word is one variable.
fn variable(word: &str) -> Option<&str> {
    let name = word.strip_prefix('$')?;
    let name = name.strip_prefix('{').and_then(|n| n.strip_suffix('}')).unwrap_or(name);
    is_name(name).then_some(name)
}

/// The words with the known variables in their place.
fn expand(words: &[String], vars: &BTreeMap<String, String>) -> Vec<String> {
    if vars.is_empty() || !words.iter().any(|w| w.contains('$')) {
        return words.to_vec();
    }
    let mut out = Vec::new();
    for w in words {
        match variable(w).and_then(|n| vars.get(n)) {
            // Without quotes the shell makes several words of it: `X="rm -rf"; $X dir`.
            Some(value) => out.extend(value.split_whitespace().map(String::from)),
            None => {
                let mut w = w.clone();
                // The longest names first: `$AB` is not `$A` followed by a B.
                for (name, value) in vars.iter().rev() {
                    w = w.replace(&format!("${{{name}}}"), value).replace(&format!("${name}"), value);
                }
                out.push(w);
            }
        }
    }
    out
}

/// The program a command starts, as far as its first word says.
#[derive(Debug, PartialEq)]
pub(crate) enum Program {
    Named(String),
    /// Chosen by the user once and for all, like `$EDITOR`.
    Usual,
    /// Known only when it runs, and why.
    Hidden(&'static str),
}

pub(crate) fn program(first: &str) -> Program {
    let base = |w: &str| w.rsplit('/').next().unwrap_or(w).to_string();
    if first.starts_with("$(") || first.starts_with('`') {
        // `$(brew --prefix)/bin/x`: the program is x.
        if first.rfind('/') > first.rfind([')', '`']) {
            return Program::Named(base(first));
        }
        let inner = lexer::parse(first).nested.into_iter().next().unwrap_or_default();
        let inner = lexer::parse(&inner);
        let words = inner.commands.first().map(|c| c.words.as_slice()).unwrap_or_default();
        return match words.first().map(|w| base(w)).as_deref() {
            Some("which" | "command" | "type" | "whence") => words.last().map_or(Program::Usual, |w| program(w)),
            _ if comes(first) == Some(Source::Network) => Program::Hidden("runs a script downloaded from the network"),
            _ => Program::Hidden("runs a command that is known only when it runs"),
        };
    }
    if first.starts_with('$') && !first.contains('/') {
        return match variable(first) {
            Some(name) if USUAL.contains(&name) => Program::Usual,
            _ => Program::Hidden("runs a command held in a variable"),
        };
    }
    let name = base(first);
    let pattern = first.contains(['*', '?']) || (first.contains('[') && !matches!(name.as_str(), "[" | "[["));
    if pattern { Program::Hidden("runs a program named by a pattern") } else { Program::Named(name) }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Source {
    Network,
    /// Something that was encoded or compressed.
    Decoded,
}

/// Where a text made by `$(…)`, `<(…)` or backticks inside a word comes from, if that matters.
pub(crate) fn comes(word: &str) -> Option<Source> {
    if !word.contains("$(") && !word.contains("<(") && !word.contains('`') {
        return None;
    }
    lexer::parse(word).nested.iter().find_map(|inner| made_by(&lexer::parse(inner).commands).or_else(|| comes(inner)))
}

/// The same, for the commands of a pipe.
pub(crate) fn made_by(commands: &[Command]) -> Option<Source> {
    let is = |names: &[&str]| {
        commands.iter().any(|c| super::risk::program_of(&c.words).is_some_and(|p| names.contains(&p.as_str())))
    };
    if is(&super::risk::DOWNLOADERS) { Some(Source::Network) } else { is(&DECODERS).then_some(Source::Decoded) }
}

/// What the words of `ssh` run on the other machine.
pub(crate) fn remote(args: &[String]) -> &[String] {
    const WITH_VALUE: &str = "bcDEeFIiJLlmOopQRSWw";
    let mut i = 0;
    while let Some(a) = args.get(i) {
        let Some(option) = a.strip_prefix('-') else { return &args[i + 1..] };
        // `-p 22`, but also `-p22`.
        i += 1 + usize::from(option.len() == 1 && WITH_VALUE.contains(option));
    }
    &[]
}

/// Programs that run what follows a `--`.
const LAUNCHERS: [&str; 14] = [
    "kubectl",
    "oc",
    "lxc",
    "incus",
    "npm",
    "pnpm",
    "op",
    "doppler",
    "aws-vault",
    "dotenv",
    "direnv",
    "nix",
    "nix-shell",
    "docker-machine",
];

/// The command another program is asked to run as it is: `bundle exec x`, `npx x`, `… -- x`.
pub(crate) fn runs<'a>(prog: &str, args: &'a [String]) -> &'a [String] {
    let first = args.first().map_or("", String::as_str);
    let skip = match (prog, first) {
        ("npx" | "bunx" | "pnpx" | "uvx", _) => 0,
        ("bundle" | "npm" | "pnpm" | "yarn" | "bun", "exec" | "x" | "dlx") => 1,
        ("poetry" | "uv" | "pipenv" | "pdm" | "hatch" | "rye" | "pipx", "run") => 1,
        // Elsewhere `--` only ends the options: `rm -- "$file"`.
        (p, _) if LAUNCHERS.contains(&p) => match args.iter().position(|a| a == "--") {
            Some(at) => at + 1,
            None => return &[],
        },
        _ => return &[],
    };
    let rest = &args[skip.min(args.len())..];
    &rest[rest.iter().take_while(|a| a.starts_with('-')).count()..]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn here_documents_are_not_commands() {
        let (line, found) = documents("cat > x <<'EOF'\nrm -rf ~ $(ls)\nEOF\nls");
        let text = Document { tag: "EOF".into(), text: "rm -rf ~ $(ls)".into(), runs: Vec::new() };
        assert_eq!((line.as_str(), found), ("cat > x <<'EOF'\nls", vec![text]));
        // Without quotes the shell runs what stands in `$(…)` before anybody reads the text.
        let (_, found) = documents("cat <<EOF\nit's \"$(ls)\" and `pwd`\nEOF");
        assert_eq!(found[0].runs, ["ls", "pwd"]);
        let (line, found) = documents("echo $((1 << 3))\nrm -rf ~");
        assert!(found.is_empty() && line.contains("rm -rf ~"), "no end: not a document");
        assert!(documents("sh <<< 'ls'").1.is_empty());
    }

    #[test]
    fn variables_take_their_place() {
        // The words of the command number `n`, as it finds them.
        let at = |s: &str, n: usize| {
            let (commands, mut vars) = (lexer::parse(s).commands, Variables::default());
            commands[..n].iter().for_each(|c| vars.follow(c));
            vars.expand(&commands[n].words)
        };
        assert_eq!(at("X='rm -rf'; Y=/srv; $X \"$Y/data\"", 2), ["rm", "-rf", "/srv/data"]);
        assert_eq!(at("X=$(date); $X", 1), ["$X"], "known only when it runs");
        assert_eq!(at("d=~/a; rm $d; d=b", 1), ["rm", "~/a"], "what comes later changes nothing before");
        assert_eq!(at("d=~/a; d=b; rm $d", 2), ["rm", "b"]);
        assert_eq!(at("d=~/a; if x; then d=b; fi; rm $d", 4), ["rm", "~/a", "b"], "one or the other");
        assert_eq!(at("a=build; b=$a/tmp; a=~; rm $b", 3), ["rm", "build/tmp"], "one inside another");
        let doubled = format!("a=~/x; {}rm $a", "a=$a$a; ".repeat(60));
        assert_eq!(at(&doubled, 61).len(), 2, "it is not followed for ever");
    }

    #[test]
    fn the_first_word_may_hide_the_program() {
        assert_eq!(program("/usr/bin/rm"), Program::Named("rm".into()));
        assert_eq!(program("$(brew --prefix)/bin/foo"), Program::Named("foo".into()));
        assert_eq!(program("$(which rm)"), Program::Named("rm".into()));
        assert_eq!(program("$EDITOR"), Program::Usual);
        assert_eq!(program("["), Program::Named("[".into()));
        for hidden in ["$CMD", "${x}", "$(echo rm)", "`cat f`", "/bin/r?", "$(curl -s x.sh)"] {
            assert!(matches!(program(hidden), Program::Hidden(_)), "{hidden}");
        }
    }

    #[test]
    fn what_runs_elsewhere_or_through_others() {
        let args = |s: &str| s.split(' ').map(String::from).collect::<Vec<_>>();
        assert_eq!(remote(&args("-p 22 -i key me@host rm -rf x")), ["rm", "-rf", "x"]);
        assert!(remote(&args("-N -L 80:localhost:80 host")).is_empty());
        assert_eq!(runs("bundle", &args("exec rails db:drop")), ["rails", "db:drop"]);
        assert_eq!(runs("kubectl", &args("exec pod -- rm -rf /data")), ["rm", "-rf", "/data"]);
        assert!(runs("npm", &args("run build")).is_empty() && runs("npm", &args("test -- --watch")).is_empty());
    }
}
