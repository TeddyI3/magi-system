//! What the user wants in the end: something made, something tried, something examined.
//! It decides who is called and whether files may change at all.

/// The three uses of a mission.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Course {
    /// Something is written or changed: an app, a prototype, a fix, a document.
    Create,
    /// Something that exists is tried, to know whether it works. The report is the product.
    Test,
    /// Something that exists is examined for holes and defects, without changing it.
    Audit,
}

/// Verbs that open a request for something to be made, in English and Italian (whole words).
/// Not the ones that say nothing by themselves: `make an audit`, `fammi un test`.
const MAKING: [&str; 74] = [
    "create",
    "write",
    "implement",
    "add",
    "build",
    "generate",
    "develop",
    "fix",
    "repair",
    "refactor",
    "rewrite",
    "change",
    "update",
    "upgrade",
    "remove",
    "delete",
    "replace",
    "rename",
    "move",
    "split",
    "merge",
    "extract",
    "port",
    "migrate",
    "convert",
    "translate",
    "improve",
    "optimize",
    "optimise",
    "simplify",
    "install",
    "configure",
    "integrate",
    "crea",
    "scrivi",
    "implementa",
    "aggiungi",
    "costruisci",
    "genera",
    "sviluppa",
    "realizza",
    "correggi",
    "sistema",
    "ripara",
    "risolvi",
    "rifattorizza",
    "riscrivi",
    "modifica",
    "cambia",
    "aggiorna",
    "rimuovi",
    "togli",
    "elimina",
    "sostituisci",
    "rinomina",
    "sposta",
    "dividi",
    "unisci",
    "estrai",
    "converti",
    "migra",
    "traduci",
    "migliora",
    "ottimizza",
    "semplifica",
    "aggiusta",
    "progetta",
    "prepara",
    "installa",
    "configura",
    "integra",
    "salva",
    "disegna",
    "documenta",
];

/// Verbs that open a request to try something that exists. `check` and `controlla` are not
/// here: they may just as well open an audit.
pub(crate) const TRYING: [&str; 5] = ["test", "try", "testa", "prova", "collauda"];

/// What follows those verbs when they are verbs (`test the login`, `prova l'export`): not
/// a name (`test suite`), nor another verb (`prova ad aggiungere`).
pub(crate) const DEFINITE: [&str; 28] = [
    "the", "this", "that", "these", "those", "if", "whether", "every", "each", "all", "my", "our", "il", "lo", "la",
    "l", "i", "gli", "le", "che", "se", "questo", "questa", "ogni", "tutto", "tutta", "tutti", "tutte",
];

/// Words that come before the verb without meaning anything here.
pub(crate) const POLITE: [&str; 16] = [
    "please", "can", "could", "you", "now", "then", "ora", "adesso", "poi", "per", "favore", "puoi", "potresti", "mi",
    "ok", "allora",
];

impl Course {
    pub const ALL: [Course; 3] = [Course::Create, Course::Test, Course::Audit];

    /// The name in Metatron's JSON and in the archive.
    pub fn key(self) -> &'static str {
        match self {
            Course::Create => "create",
            Course::Test => "test",
            Course::Audit => "audit",
        }
    }

    pub fn from_key(key: &str) -> Option<Course> {
        Course::ALL.into_iter().find(|c| key.trim().eq_ignore_ascii_case(c.key()))
    }

    /// May the project change in the end? (A test may add tests; an audit never writes.)
    pub fn writes(self) -> bool {
        self != Course::Audit
    }

    /// The course the words leave no doubt about, whatever a model makes of them. A request
    /// that opens with a verb of making is made ("fix the holes the audit found"); one that
    /// lets nothing change is an audit or a test; one that opens with "try the…" and makes
    /// nothing is a test. `None`: somebody has to read it.
    pub fn sure(request: &str) -> Option<Course> {
        let text = request.to_lowercase();
        let mut said = words(&text).filter(|w| !POLITE.contains(w));
        let (first, second) = (said.next()?, said.next().unwrap_or_default());
        if MAKING.contains(&first) {
            return Some(Course::Create);
        }
        if nothing_changes(&text) {
            return Some(if tries(&text) { Course::Test } else { Course::Audit });
        }
        let tried = TRYING.contains(&first) && DEFINITE.contains(&second);
        let more = examines(&text) || words(&text).any(|w| MAKING.contains(&w));
        (tried && !more).then_some(Course::Test)
    }

    /// A request that asks to know and not to change: whether something really works (a
    /// test), what one thinks of something once read (an audit). The words suggest it, they
    /// do not prove it (`does melatonin really work?` is not for a tester): they correct a
    /// model that sent the request to whoever changes the project, and nobody else.
    pub fn implied(request: &str) -> Option<Course> {
        let text = request.to_lowercase();
        if words(&text).any(|w| MAKING.contains(&w)) {
            return None;
        }
        if judges(&text) {
            return Some(Course::Audit);
        }
        (doubts(&text) && !examines(&text)).then_some(Course::Test)
    }

    /// Without a model to read the request: [`Course::sure`], then telling words, then
    /// something to make.
    pub fn guess(request: &str) -> Course {
        let text = request.to_lowercase();
        Course::sure(&text).unwrap_or_else(|| {
            if examines(&text) {
                Course::Audit
            } else if tries(&text) || asks(&text) {
                Course::Test
            } else {
                Course::Create
            }
        })
    }
}

pub(crate) fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty())
}

/// Is it one of the [`MAKING`] verbs, as it is (`write`), with its pronoun (`correggilo`,
/// `creami`) or to be done (`aggiungere`)?
pub(crate) fn makes(word: &str) -> bool {
    const PRONOUNS: [&str; 14] =
        ["melo", "mela", "meli", "mele", "celo", "cela", "lo", "la", "li", "le", "ne", "mi", "ci", "gli"];
    let bare = PRONOUNS.iter().filter_map(|p| word.strip_suffix(p));
    let to_do = ["are", "ere", "ire"].iter().filter_map(|e| word.strip_suffix(e)).filter(|stem| stem.len() > 2);
    MAKING.contains(&word)
        || bare.into_iter().any(|verb| MAKING.contains(&verb))
        || to_do.into_iter().any(|stem| MAKING.iter().any(|v| v[..v.len() - 1] == *stem))
}

/// Does it speak of looking for holes?
pub(crate) fn examines(text: &str) -> bool {
    const STEMS: [&str; 6] = ["audit", "vulnerab", "secur", "sicurezz", "exploit", "pentest"];
    const WORDS: [&str; 5] = ["review", "revisione", "revisiona", "falle", "falla"];
    words(text).any(|w| WORDS.contains(&w) || STEMS.iter().any(|s| w.starts_with(s)))
}

/// Does it ask, at its beginning, to try something?
pub(crate) fn tries(text: &str) -> bool {
    const MORE: [&str; 10] = [
        "testare",
        "provare",
        "verify",
        "verifica",
        "verificare",
        "check",
        "controlla",
        "controllare",
        "esegui",
        "run",
    ];
    words(text).filter(|w| !POLITE.contains(w)).take(3).any(|w| TRYING.contains(&w) || MORE.contains(&w))
}

/// Does it ask whether something does what it should (`does it really…?`, `funziona
/// ancora…?`)? Not how or why.
pub(crate) fn doubts(text: &str) -> bool {
    const OPEN: [&str; 16] = [
        "how", "why", "what", "which", "who", "where", "when", "come", "perché", "perche", "cosa", "quale", "quali",
        "chi", "dove", "quando",
    ];
    const DOUBT: [&str; 14] = [
        "really",
        "actually",
        "still",
        "correctly",
        "properly",
        "work",
        "works",
        "davvero",
        "ancora",
        "correttamente",
        "funziona",
        "funzionano",
        "regge",
        "reggono",
    ];
    let first = words(text).find(|w| !POLITE.contains(w)).unwrap_or_default();
    asks(text) && !OPEN.contains(&first) && words(text).any(|w| DOUBT.contains(&w))
}

/// Does it ask to read something and say what one thinks of it?
pub(crate) fn judges(text: &str) -> bool {
    const READING: [&str; 10] =
        ["read", "look", "leggi", "leggere", "guarda", "guardare", "esamina", "examine", "valuta", "dai"];
    const OPINION: [&str; 9] =
        ["opinion", "judgement", "judgment", "verdict", "feedback", "giudizio", "parere", "opinione", "pensi"];
    let first = words(text).find(|w| !POLITE.contains(w)).unwrap_or_default();
    let thought = text.contains("what you think") || text.contains("what do you think");
    READING.contains(&first) && (thought || words(text).any(|w| OPINION.contains(&w)))
}

/// How a request is put as a question.
pub(crate) const REQUESTS: [&str; 6] = ["can you", "could you", "would you", "puoi", "potresti", "riesci"];

/// A question about something that exists, not a polite request (`can you…?`, `puoi…?`).
pub(crate) fn asks(text: &str) -> bool {
    text.trim_end().ends_with('?') && !REQUESTS.iter().any(|r| text.trim_start().starts_with(r))
}

/// Does it say that nothing at all may change (`without changing anything`, `senza
/// modificarlo`)? Not when something may: `without changing what it does`, `non toccare
/// nient'altro` ask for a change that leaves the rest alone.
fn nothing_changes(text: &str) -> bool {
    const NOT: [&str; 6] = ["without", "not", "t", "never", "senza", "non"];
    const CHANGING: [&str; 7] = ["chang", "modif", "touch", "edit", "alter", "cambi", "tocc"];
    const NOTHING: [&str; 4] = ["anything", "nothing", "nulla", "niente"];
    const OTHER: [&str; 3] = ["else", "more", "altro"];
    let w: Vec<&str> = words(text).collect();
    let at = |i: usize| w.get(i).copied().unwrap_or_default();
    (1..w.len()).any(|i| {
        let verb = w[i];
        let said = NOT.contains(&w[i - 1]) && CHANGING.iter().any(|s| verb.starts_with(s));
        // `modificarlo`, `toccarli`: the pronoun is what was to be examined.
        let itself = ["arlo", "arla", "arli", "arle"].iter().any(|s| verb.ends_with(s));
        said && (itself || (NOTHING.contains(&at(i + 1)) && !OTHER.contains(&at(i + 2))))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn some_words_leave_no_doubt() {
        let (create, test, audit) = (Some(Course::Create), Some(Course::Test), Some(Course::Audit));
        for (request, course) in [
            ("sistema le vulnerabilità trovate nell'audit di ieri", create),
            ("aggiungi i test mancanti al router", create),
            ("Please fix the holes the audit found", create),
            ("crea un prototipo di app per le note", create),
            // Something changes, and the rest stays as it is.
            ("split the 2,000-line server.py into one module per feature, without changing what it does", create),
            ("fix the typo but do not change anything else", create),
            ("rendi il parser più veloce senza cambiare il comportamento", None),
            ("make the login faster without changing the API", None),
            ("il parser è lento: velocizzalo e non toccare nient'altro", None),
            // Nothing may change.
            ("fai una review di src/api senza modificarlo", audit),
            ("fammi un controllo generale, non modificare nulla", audit),
            ("test the parser, do not change anything", test),
            ("run the app, don't touch anything", test),
            // Something is tried.
            ("prova l'export in CSV e dimmi se regge file grandi", test),
            ("testa il modulo dei pagamenti", test),
            ("Test every endpoint of the API and tell me what breaks", test),
            // Somebody has to read these.
            ("prova ad aggiungere un indice", None),
            ("prova un layout diverso", None),
            ("test the parser and fix what breaks", None),
            ("test the security of the login", None),
            ("test suite is slow", None),
            ("controlla il codice e dimmi cosa non va", None),
            ("fammi un audit di sicurezza", None),
            ("puoi scrivere? no: scrivi la documentazione", None),
        ] {
            assert_eq!(Course::sure(request), course, "{request}");
        }
    }

    #[test]
    fn asking_to_know_is_not_asking_to_change() {
        let (test, audit) = (Some(Course::Test), Some(Course::Audit));
        for (request, course) in [
            ("does the backup command really restore everything?", test),
            ("il comando di ripristino recupera davvero tutti i file?", test),
            ("leggi il codice del parser e dammi un giudizio", audit),
            ("read the scheduler module and tell me what you think", audit),
            // How and why are not a test; a repair or an addition is not a question.
            ("why does the export still fail?", None),
            ("come funziona il router?", None),
            ("can you make the export work?", None),
            ("does the export still work? if not, fix it", None),
            ("leggi il README, dammi un parere e correggi gli errori", None),
            ("read the config from a file", None),
            ("does the login really have no vulnerabilities?", None),
        ] {
            assert_eq!(Course::implied(request), course, "{request}");
        }
    }

    #[test]
    fn telling_words_are_enough_without_a_model() {
        for (request, course) in [
            ("fai un audit di sicurezza del progetto", Course::Audit),
            ("fammi un audit", Course::Audit),
            ("check the repo for vulnerabilities", Course::Audit),
            ("cerca falle nell'autenticazione", Course::Audit),
            ("verifica che l'export CSV funzioni", Course::Test),
            ("fai un test dell'export", Course::Test),
            ("does the login still work after yesterday's changes?", Course::Test),
            ("un gioco dello snake nel terminale", Course::Create),
            ("app completa per gestire le spese", Course::Create),
            // Words that only look like a test.
            ("un editor di testo con i test", Course::Create),
            ("a checkout page for the shop", Course::Create),
            ("puoi farmi un'app per le note?", Course::Create),
        ] {
            assert_eq!(Course::guess(request), course, "{request}");
        }
        assert_eq!(Course::from_key(" AUDIT "), Some(Course::Audit));
        assert!(!Course::Audit.writes() && Course::Test.writes());
    }
}
