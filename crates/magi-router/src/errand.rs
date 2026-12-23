//! Requests that are only an errand for git: commit, push, make the remote. No mission can
//! do them (it works in a copy, without the network and without the user's credentials),
//! so they are recognised before one starts.

/// What is asked of git.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct GitErrand {
    pub commit: bool,
    pub push: bool,
    /// Make the remote repository.
    pub remote: bool,
    /// The user said it may be public.
    pub public: bool,
    /// The remote is said to be somewhere else than on GitHub.
    pub elsewhere: bool,
}

const COMMIT: [&str; 6] = ["commit", "commits", "committa", "committare", "committalo", "committing"];
const PUSH: [&str; 5] = ["push", "pusha", "pushare", "pushalo", "pushing"];
/// They mean a push only with a place to go to.
const UPLOAD: [&str; 6] = ["upload", "publish", "pubblica", "pubblicalo", "carica", "caricalo"];
const REMOTE: [&str; 4] = ["remote", "remoto", "remota", "origin"];
const REPO: [&str; 3] = ["repo", "repository", "repositories"];
const MAKE: [&str; 11] =
    ["create", "creaste", "creates", "make", "add", "new", "crea", "creare", "aggiungi", "nuovo", "nuova"];
const PUBLIC: [&str; 3] = ["public", "pubblico", "pubblica"];
const ELSEWHERE: [&str; 3] = ["gitlab", "codeberg", "bitbucket"];
/// Words that ask for nothing more. Any word that is in no list may ask for real work.
const FILLER: [&str; 76] = [
    "a",
    "an",
    "the",
    "and",
    "then",
    "it",
    "this",
    "that",
    "my",
    "all",
    "everything",
    "with",
    "on",
    "to",
    "in",
    "of",
    "for",
    "do",
    "let",
    "has",
    "please",
    "now",
    "also",
    "can",
    "you",
    "continue",
    "changes",
    "change",
    "file",
    "files",
    "work",
    "project",
    "git",
    "github",
    "private",
    "cred",
    "creds",
    "credentials",
    "un",
    "una",
    "il",
    "lo",
    "la",
    "i",
    "le",
    "gli",
    "e",
    "ed",
    "poi",
    "su",
    "sul",
    "per",
    "di",
    "del",
    "dei",
    "delle",
    "con",
    "mio",
    "mie",
    "miei",
    "tutto",
    "tutte",
    "fai",
    "fare",
    "ora",
    "anche",
    "continua",
    "modifiche",
    "lavoro",
    "progetto",
    "privato",
    "credenziali",
    "melchior",
    "balthasar",
    "casper",
    "favore",
];

/// The errand, if the request asks for nothing else. One word it does not know (`fix the
/// login and push`, `do not push`, `how do I commit?`) and it is not an errand.
pub fn git_errand(request: &str) -> Option<GitErrand> {
    let lower = request.to_lowercase();
    let words: Vec<&str> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let any = |list: &[&str]| words.iter().any(|w| list.contains(w));
    let known: [&[&str]; 9] = [&COMMIT, &PUSH, &UPLOAD, &REMOTE, &REPO, &MAKE, &PUBLIC, &ELSEWHERE, &FILLER];
    if !words.iter().all(|w| known.iter().any(|list| list.contains(w))) {
        return None;
    }
    let elsewhere = any(&ELSEWHERE);
    let online = elsewhere || words.contains(&"github") || any(&REMOTE);
    let errand = GitErrand {
        commit: any(&COMMIT),
        push: any(&PUSH) || (any(&UPLOAD) && online),
        remote: any(&MAKE) && (any(&REMOTE) || (any(&REPO) && online)),
        public: words.iter().any(|w| ["public", "pubblico"].contains(w)),
        elsewhere,
    };
    (errand.commit || errand.push || errand.remote).then_some(errand)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_entirely_for_git_is_an_errand() {
        let asked = |r: &str| git_errand(r).map(|e| (e.commit, e.push, e.remote));
        for (request, expected) in [
            ("commit", (true, false, false)),
            ("commit e push", (true, true, false)),
            ("Fai il commit di tutte le modifiche", (true, false, false)),
            ("fai il commit e il push su GitHub", (true, true, false)),
            ("continue commit and creaste a remote on github", (true, false, true)),
            ("continue commit and creaste a remote  with melchior that has my cred on git", (true, false, true)),
            ("continue commit and creaste a remote on github let balthasar do this", (true, false, true)),
            ("crea un repo privato su github", (false, false, true)),
            ("publish the project on github", (false, true, false)),
        ] {
            assert_eq!(asked(request), Some(expected), "{request}");
        }
        for request in [
            "",
            "fix the login and push",
            "do not push",
            "don't commit",
            "how do I commit and push?",
            "add a commit message linter",
            "create a push notification",
            "add a remote control page",
            "crea un repository pattern per gli utenti",
            "create a repository",
            "commit \"fix login\"",
            "continue",
            "carica i file",
            "force push",
        ] {
            assert_eq!(asked(request), None, "{request}");
        }
        assert!(git_errand("create a public repo on github").unwrap().public);
        assert!(!git_errand("pubblica su github").unwrap().public, "to publish is not to make public");
        assert!(git_errand("push to a new gitlab repo").unwrap().elsewhere);
    }
}
