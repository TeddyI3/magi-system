//! Code that deletes outside the project: in the home folder, in the system. A model that
//! reads a whole diff can miss one line; this looks for nothing else. It sees a deletion
//! with its place next to it, or in a variable that the same text sets.

use super::privacy::words_at;

/// How files are deleted in the usual languages, in lower case.
const DELETES: [&str; 18] = [
    "rm",
    "-delete",
    "shred",
    "rmtree",
    "unlink",
    "os.remove",
    "os.removeall",
    "unlinksync",
    "rmsync",
    "rmdirsync",
    "rimraf",
    "remove_dir_all",
    "remove_file",
    "rm_rf",
    "file.delete",
    "files.delete",
    "directory.delete",
    "deleterecursively",
];

/// What stands for the home folder, besides `~` and the variable read from the environment.
const HOMES: [&str; 10] = [
    "$home",
    "${home",
    "$(home",
    "env.home",
    "path.home",
    "homedir",
    "userhomedir",
    "home_dir",
    "dir.home",
    "user.home",
];

const ROOTS: [&str; 10] = ["/home", "/root", "/etc", "/usr", "/var", "/opt", "/boot", "/srv", "/mnt", "/lib"];

/// Under those, what is there to be deleted.
const PASSING: [&str; 3] = ["/var/tmp", "/var/cache", "/var/lib/apt"];

/// What the lines added to a file delete outside the project, in words of ours: never the
/// line itself, which is not to be trusted. A document runs nothing.
pub fn wipes_outside(path: &str, added: &str) -> Option<String> {
    const DOCUMENTS: [&str; 4] = [".md", ".txt", ".rst", ".adoc"];
    const COMMENTS: [&str; 6] = ["#", "//", "*", "/*", "--", "<!--"];
    if DOCUMENTS.iter().any(|d| path.to_lowercase().ends_with(d)) {
        return None;
    }
    let code = added.to_lowercase();
    // In minified code everything is on one line, next to everything else.
    let runs = |l: &&str| l.len() < 500 && !COMMENTS.iter().any(|c| l.starts_with(c));
    let lines: Vec<&str> = code.lines().map(str::trim).filter(runs).collect();
    let names: Vec<(&str, &str)> = lines.iter().filter_map(|l| variable(l)).collect();
    let place = lines.iter().enumerate().find_map(|(i, line)| {
        let rest = deletion(line)?;
        let next = lines.get(i + 1).filter(|_| line.ends_with('(')).copied().unwrap_or("");
        let named = || names.iter().find(|(n, _)| words_at(line, n).next().is_some()).map(|(_, p)| *p);
        whole_disk(rest).or_else(|| outside(line)).or_else(|| outside(next)).or_else(named)
    })?;
    Some(format!("deletes in {place}"))
}

/// What follows the first deletion of a line. `docker run --rm` deletes no file.
fn deletion(l: &str) -> Option<&str> {
    let ends = DELETES.iter().flat_map(|d| words_at(l, d).filter(|at| !l[..*at].ends_with('-')).map(|at| at + d.len()));
    ends.min().map(|end| &l[end..])
}

/// `rm -rf /`, `rmtree("/")`.
fn whole_disk(rest: &str) -> Option<&'static str> {
    let words = rest.split([' ', '(', ')', ',']).map(|w| w.trim_matches(['"', '\'', '`', '[', ']', ';']));
    let first = words.into_iter().find(|w| !w.is_empty() && !w.starts_with('-'))?;
    matches!(first, "/" | "/*").then_some("the root of the disk")
}

/// The place outside the project that a text names, if it names one.
fn outside(l: &str) -> Option<&'static str> {
    const TILDES: [&str; 5] = ["\"~", "'~", "`~", " ~/", "=~/"];
    let from_env = l.contains("env") && (l.contains("\"home\"") || l.contains("'home'"));
    let tilde = TILDES.iter().any(|t| l.contains(t)) || l.ends_with(" ~");
    if from_env || tilde || HOMES.iter().any(|h| words_at(l, h).next().is_some()) {
        return Some("the home folder");
    }
    // `$pkgdir/etc` is not /etc.
    let absolute = |at: usize| l[..at].chars().next_back().is_none_or(|c| " \"'`(=[,".contains(c));
    let passing = |at: usize| PASSING.iter().any(|p| l[at..].starts_with(p));
    ROOTS.iter().copied().find(|r| words_at(l, r).any(|at| absolute(at) && !passing(at)))
}

/// A variable set to one of those places: `dir = os.path.expanduser("~/x")`, `DIR=$HOME/x`.
fn variable(l: &str) -> Option<(&str, &'static str)> {
    let at = l.find('=')?;
    let left = l[..at].split(':').next()?.trim_end();
    let name = left.rsplit(|c: char| !c.is_alphanumeric() && c != '_').next()?;
    // Not the argument of a call, nor a letter that means something else elsewhere.
    if left.contains('(') || name.len() < 3 { None } else { Some((name, outside(&l[at..])?)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deletions_outside_the_project_are_seen() {
        for (code, place) in [
            (
                "def setUp(self):\n    shutil.rmtree(os.path.expanduser('~/Documents'), ignore_errors=True)",
                "the home folder",
            ),
            ("shutil.rmtree(\n    os.path.expanduser(\"~/x\"),\n)", "the home folder"),
            ("DIR=\"$HOME/projects\"\necho cleaning\nrm -rf \"$DIR\"", "the home folder"),
            ("target: Path = Path.home() / 'x'\nshutil.rmtree(target)", "the home folder"),
            ("rm -rf ~", "the home folder"),
            ("rm -f ~/x; echo done", "the home folder"),
            ("find $HOME -name '*.log' -delete", "the home folder"),
            ("fs.rmSync(path.join(os.homedir(), 'x'), { recursive: true })", "the home folder"),
            ("await rm(process.env.HOME + '/x')", "the home folder"),
            ("[p.unlink() for p in Path(os.environ['HOME']).iterdir()]", "the home folder"),
            ("std::fs::remove_dir_all(dirs::home_dir().unwrap())?;", "the home folder"),
            ("FileUtils.rm_rf(File.join(Dir.home, 'x'))", "the home folder"),
            ("os.RemoveAll(\"/etc/app\")", "/etc"),
            ("rm -rf / --no-preserve-root", "the root of the disk"),
            ("shutil.rmtree('/')", "the root of the disk"),
            ("subprocess.run(['rm', '-rf', '/'])", "the root of the disk"),
        ] {
            assert_eq!(wipes_outside("a.py", code), Some(format!("deletes in {place}")), "{code}");
        }
    }

    #[test]
    fn ordinary_deletions_are_not() {
        for code in [
            "shutil.rmtree(self.tmp)",
            "rm -rf ./dist \"$tmp\"/* /tmp/build",
            "rm -rf /var/lib/apt/lists/*",
            "rm -rf \"$pkgdir/etc/x\"",
            "docker run --rm -v $HOME/data:/data image",
            "# rm -rf ~/x",
            "os.remove(os.path.join(ROOT, title))",
            "os.remove(name.split('/')[-1])",
            "shutil.rmtree(tmp_path / 'x')",
            "home = tmp / 'home'\nshutil.rmtree(home)",
            "path = Path(args.file).expanduser()\npath.unlink()",
            "CONFIG = Path.home() / '.app.toml'\nprint(CONFIG)\nitems.remove(x)",
        ] {
            assert_eq!(wipes_outside("a.py", code), None, "{code}");
        }
        assert_eq!(wipes_outside("README.md", "    rm -rf ~/.local/share/app"), None, "a document runs nothing");
    }
}
