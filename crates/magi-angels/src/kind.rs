//! What a mission is about. Its id begins with the kind's code (`dev_261218`), so the
//! archive reads like a diary: development, a bug fixed, a trip planned.
//!
//! Every kind belongs to one [`Unit`]. Metatron names the kind together with the unit;
//! without Metatron, or when it names none, [`Kind::guess`] looks for telling words in the request. The kinds cover the
//! work on a project and the errands of daily life alike.

use crate::Unit;
use magi_config::Config;

/// What the web is to a request. Whoever goes there does not see the project, and whoever
/// sees the project does not go: what the first one finds is handed to the others.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Web {
    /// The answer is in the project. Nobody goes out, unless an archangel says that it lacks
    /// something and the user agrees.
    #[default]
    No,
    /// It helps: a Uriel looks things up beside the others, unless the request is small.
    Useful,
    /// The answer is out there: with nobody to look for it, the work does not start.
    Needed,
}

impl Web {
    /// Does the request itself ask to look on the web? The place alone is not enough: an
    /// online shop is not a search.
    pub fn asked(request: &str) -> bool {
        const PLACES: [&str; 8] = [
            "on the web",
            "on the internet",
            "from the internet",
            "from the web",
            "sul web",
            "su internet",
            "in internet",
            "in rete",
        ];
        const LOOKING: [&str; 13] = [
            "search",
            "look",
            "find",
            "browse",
            "research",
            "compar",
            "check",
            "cerc",
            "ricerc",
            "trova",
            "confront",
            "document",
            "controlla",
        ];
        const TOGETHER: [&str; 11] = [
            "search the web",
            "browse the web",
            "web search",
            "web research",
            "ricerca web",
            "search online",
            "look online",
            "look it up",
            "cerca online",
            "ricerca online",
            "cerca su google",
        ];
        let text = request.to_lowercase();
        let looks =
            || text.split(|c: char| !c.is_alphanumeric()).any(|w| LOOKING.iter().any(|stem| w.starts_with(stem)));
        TOGETHER.iter().any(|t| text.contains(t)) || (PLACES.iter().any(|p| text.contains(p)) && looks())
    }
}

/// The kinds, in the order Metatron reads them: software, knowledge, daily life.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    Dev,
    Fix,
    Ref,
    Prf,
    Tst,
    Aud,
    Int,
    Doc,
    Sec,
    Cfg,
    Ops,
    Dat,
    Aut,
    Mag,
    Dsn,
    Res,
    Rnd,
    Lrn,
    Rev,
    Wri,
    Pln,
    Trv,
    Buy,
    Fin,
    Hom,
    Hlt,
    Fod,
    Adm,
    Evt,
    Job,
    Car,
    Crt,
    Org,
    Fun,
}

use Kind::*;

impl Kind {
    pub const ALL: [Kind; 34] = [
        Dev, Fix, Ref, Prf, Tst, Aud, Int, Doc, Sec, Cfg, Ops, Dat, Aut, Mag, Dsn, Res, Rnd, Lrn, Rev, Wri, Pln, Trv,
        Buy, Fin, Hom, Hlt, Fod, Adm, Evt, Job, Car, Crt, Org, Fun,
    ];

    /// The three lowercase letters that begin the id.
    pub fn code(self) -> &'static str {
        match self {
            Dev => "dev",
            Fix => "fix",
            Ref => "ref",
            Prf => "prf",
            Tst => "tst",
            Aud => "aud",
            Int => "int",
            Doc => "doc",
            Sec => "sec",
            Cfg => "cfg",
            Ops => "ops",
            Dat => "dat",
            Aut => "aut",
            Mag => "mag",
            Dsn => "dsn",
            Res => "res",
            Rnd => "rnd",
            Lrn => "lrn",
            Rev => "rev",
            Wri => "wri",
            Pln => "pln",
            Trv => "trv",
            Buy => "buy",
            Fin => "fin",
            Hom => "hom",
            Hlt => "hlt",
            Fod => "fod",
            Adm => "adm",
            Evt => "evt",
            Job => "job",
            Car => "car",
            Crt => "crt",
            Org => "org",
            Fun => "fun",
        }
    }

    /// What the kind covers, as Metatron and the reference read it.
    pub fn about(self) -> &'static str {
        match self {
            Dev => "development: new features, new code",
            Fix => "bug fixing",
            Ref => "refactoring: same behaviour, better code",
            Prf => "performance: profiling, speed-ups",
            Tst => "tests only",
            Aud => "audit: a project gone over, its defects reported",
            Int => "security test: a way in is looked for, nothing is changed",
            Doc => "documentation of the project",
            Sec => "security: holes closed, hardening",
            Cfg => "configuration, build, packaging, CI",
            Ops => "operations: servers, deploys, system upkeep",
            Dat => "data: analysis, cleaning, conversion, spreadsheets",
            Aut => "automation: scripts for repetitive chores",
            Mag => "magi itself: its development, its improvement",
            Dsn => "design: UI, UX, mockups, visuals",
            Res => "research only: study, compare, investigate",
            Rnd => "research and development: investigate, then build",
            Lrn => "learning: explanations, study plans, exercises",
            Rev => "review of something that exists: code, text, a contract",
            Wri => "writing: emails, letters, posts",
            Pln => "planning: agendas, schedules, goals",
            Trv => "travel: trips, weekends away, itineraries, bookings",
            Buy => "shopping: comparisons, purchases, prices",
            Fin => "money: budget, bills, taxes",
            Hom => "home: repairs, furniture, appliances",
            Hlt => "health and fitness: training, diet, appointments",
            Fod => "food: recipes, meal plans",
            Adm => "paperwork: forms, bureaucracy",
            Evt => "events: parties, gifts, celebrations",
            Job => "work and career: CV, job search, meetings",
            Car => "vehicles: car, bike, maintenance",
            Crt => "creative: music, video, photography, art",
            Org => "tidying up files, photos, folders (not trips or events)",
            Fun => "leisure: games, books, films",
        }
    }

    /// The unit it belongs to.
    pub fn unit(self) -> Unit {
        match self {
            Dev | Dsn | Res | Rnd | Lrn => Unit::Rnd,
            Ref | Prf | Doc | Cfg | Ops | Dat | Aut | Mag => Unit::Base,
            Fix | Sec => Unit::Medical,
            Tst => Unit::Combat,
            Int => Unit::Intel,
            Aud | Rev => Unit::Audit,
            Wri | Pln | Trv | Buy | Fin | Hom | Hlt | Fod | Adm | Evt | Job | Car | Crt | Org | Fun => Unit::Support,
        }
    }

    /// Is the answer outside the project? Work on software is not, and neither is what the
    /// user writes out of their own head: a letter, an agenda, a recipe.
    pub fn web(self) -> Web {
        match self {
            Res | Trv | Buy => Web::Needed,
            Rnd | Lrn | Fin | Hom | Hlt | Adm | Car | Fun => Web::Useful,
            _ => Web::No,
        }
    }

    pub fn from_code(code: &str) -> Option<Kind> {
        let code = code.trim().to_ascii_lowercase();
        Kind::ALL.into_iter().find(|k| k.code() == code)
    }

    /// Research, when the request opens by asking for it (`confronta…`, `solo ricerca:…`),
    /// whatever a model makes of what is compared. So is looking into how something works;
    /// why it does not is a fault. Looking for holes is not research.
    pub fn sure(request: &str) -> Option<Kind> {
        const BEFORE: [&str; 8] = ["please", "only", "just", "solo", "una", "a", "fai", "fammi"];
        const STUDYING: [&str; 6] = ["compare", "study", "confronta", "confrontami", "studia", "studiami"];
        const SEARCHING: [&str; 2] = ["research", "ricerca"];
        const PROBING: [&str; 4] = ["indaga", "investigate", "approfondisci", "explore"];
        let text = request.to_lowercase();
        let words: Vec<&str> = text.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
        let first = *words.iter().find(|w| !BEFORE.contains(w))?;
        let after = |word: &str| words.iter().position(|w| *w == word).map_or(&words[..0], |i| &words[i + 1..]);
        let how = after("come").first().is_some_and(|w| w.starts_with("funzion"))
            || after("how").iter().any(|w| ["work", "works"].contains(w));
        let kind = Kind::guess(&text);
        let holes = KEYWORDS[..2]
            .iter()
            .any(|(_, stems)| text.split(|c: char| !c.is_alphanumeric()).any(|w| stems.iter().any(|s| matches(w, s))));
        let said =
            STUDYING.contains(&first) || (PROBING.contains(&first) && how) || (SEARCHING.contains(&first) && !holes);
        (said && matches!(kind, Res | Rnd)).then_some(kind)
    }

    /// The kind that the words of a request suggest; development when nothing does.
    /// Stems in English and Italian, matched at the start of a word. Research that also
    /// builds is research and development.
    pub fn guess(request: &str) -> Kind {
        let words: Vec<String> = request
            .to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .map(String::from)
            .collect();
        let has = |stems: &[&str]| words.iter().any(|w| stems.iter().any(|s| matches(w, s)));
        let research = has(&[
            "research",
            "investigat",
            "compar",
            "study",
            "analy",
            "evaluat",
            "explor",
            "ricerc",
            "indag",
            "confront",
            "studi",
            "analizz",
            "valut",
            "esplor",
            "approfond",
        ]);
        let builds = has(&[
            "build",
            "implement",
            "creat",
            "develop",
            "prototyp",
            "add=",
            "added",
            "write",
            "costru",
            "crea",
            "svilupp",
            "prototip",
            "aggiung",
            "scriv",
        ]);
        if research {
            return if builds { Rnd } else { Res };
        }
        KEYWORDS.iter().find(|(_, stems)| has(stems)).map_or(Dev, |(kind, _)| *kind)
    }
}

/// The kinds that no mission can have, among the strengths in `[skills]`: a typo there would
/// weigh nothing, in silence.
pub fn warnings(cfg: &Config) -> Vec<String> {
    let mut out = Vec::new();
    for (model, skill) in &cfg.skills {
        for code in skill.kinds.iter().filter(|c| Kind::from_code(c).is_none()) {
            let known = Kind::ALL.map(Kind::code).join(", ");
            out.push(format!("[skills] {model}: no kind is called \"{code}\" (the kinds are {known})"));
        }
    }
    out
}

/// Telling stems for each kind, most specific first: the first kind with a match wins.
/// A stem ending in `=` is a whole word (`post=` is not `postgres`), plurals included.
const KEYWORDS: [(Kind, &[&str]); 32] = [
    (Aud, &["audit"]),
    (Int, &["pentest", "exploit", "vulnerab", "secur", "sicurezz", "falle=", "falla=", "holes"]),
    (Sec, &["harden", "blinda"]),
    (
        Fix,
        &[
            "fix=",
            "fixed",
            "bug=",
            "crash",
            "broken",
            "error",
            "regression",
            "wrong",
            "sbagliat",
            "corregg",
            "ripar",
            "risolv",
            "rotto",
        ],
    ),
    (Ref, &["refactor", "restructur", "cleanup", "rifattor", "ristruttur", "riorganizza"]),
    (Prf, &["perform", "faster", "speed", "optimi", "latenc", "slow=", "prestazion", "velocizz", "ottimizz", "lento"]),
    (Tst, &["test=", "testing", "unittest", "coverage", "copertur"]),
    (Doc, &["documentation", "readme", "docs=", "changelog", "documentaz"]),
    (Cfg, &["config", "pipeline", "packag", "dependenc", "dipendenz", "pacchett", "workflow"]),
    (Ops, &["server", "deploy", "docker", "systemd", "backup", "install", "upgrade"]),
    (Dat, &["data=", "csv=", "spreadsheet", "excel", "dataset", "sql=", "dati=", "foglio"]),
    (Aut, &["automat", "script", "cron=", "schedul", "automatizz"]),
    (Dsn, &["design", "mockup", "ui=", "ux=", "layout", "interfacc", "grafica"]),
    (Lrn, &["learn", "explain", "teach", "course", "tutorial", "impar", "spiega", "insegn", "corso", "lezion"]),
    (Rev, &["review", "proofread", "contract", "rivedi", "revision", "contratt"]),
    // An email or a letter is writing, whatever it is about.
    (Wri, &["email", "mail=", "letter", "lettera"]),
    (Trv, &["travel", "trip=", "flight", "hotel", "booking", "itinerar", "vacation", "viagg", "volo=", "vacanz"]),
    (Buy, &["buy=", "purchas", "shopping", "price", "wishlist", "compra", "acquist", "prezz", "spesa=", "negozi"]),
    (Fin, &["budget", "bill=", "tax=", "money", "invoice", "bank=", "bollett", "tasse", "soldi", "fattur", "banca"]),
    (Hlt, &["health", "fitness", "workout", "gym=", "diet=", "doctor", "salute", "allenament", "palestra", "dieta"]),
    (Fod, &["recipe", "cooking", "cook=", "meal=", "food=", "ricett", "cucin", "pasto", "pasti", "cibo"]),
    (Hom, &["home=", "house", "repair", "furnitur", "applianc", "casa=", "riparaz", "mobili=", "elettrodomestic"]),
    (Car, &["car=", "bike", "vehicle", "tyre", "tire=", "auto=", "macchina", "moto=", "bici", "veicol", "gomme"]),
    (Adm, &["form=", "paperwork", "bureaucra", "permit=", "modulo", "moduli", "burocra", "pratica", "pratiche"]),
    (Evt, &["party", "gift=", "birthday", "wedding", "celebrat", "festa", "regalo", "regali", "compleann", "matrimon"]),
    (Job, &["career", "cv=", "resume", "interview", "meeting", "curriculum", "carriera", "colloqui", "riunion"]),
    (Crt, &["music", "video", "photo", "art=", "drawing", "paint", "musica", "foto", "arte=", "disegn", "dipint"]),
    (Org, &["organiz", "tidy", "declutter", "organizz", "riordin"]),
    (Fun, &["game", "book=", "film", "movie", "series", "gioc", "libro", "libri", "serie="]),
    (Dev, &["feature", "function", "command", "endpoint", "funzion", "comando"]),
    (Wri, &["post=", "message", "messaggi", "scrivi"]),
    (Pln, &["plan=", "planning", "agenda", "goal", "calendar", "pianifica", "obiettiv", "calendari"]),
];

/// Does a word of the request match a stem?
fn matches(word: &str, stem: &str) -> bool {
    match stem.strip_suffix('=') {
        Some(whole) => [whole.to_string(), format!("{whole}s"), format!("{whole}es")].iter().any(|w| w == word),
        None => word.starts_with(stem),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_three_lowercase_letters_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for k in Kind::ALL {
            assert!(k.code().len() == 3 && k.code().chars().all(|c| c.is_ascii_lowercase()), "{k:?}");
            assert!(seen.insert(k.code()), "{} twice", k.code());
            assert_eq!(Kind::from_code(k.code()), Some(k));
            assert!(!k.about().is_empty());
        }
        assert_eq!(Kind::from_code(" DEV "), Some(Dev));
        assert_eq!(Kind::from_code("r&d"), None);
    }

    #[test]
    fn a_strength_that_does_not_exist_is_reported() {
        assert!(warnings(&Config::default()).is_empty(), "the default skills name real kinds");
        let mut cfg = Config::default();
        cfg.skills.insert(
            "codex".into(),
            magi_config::Skill { kinds: vec!["dev".into(), "bug".into()], ..Default::default() },
        );
        let w = warnings(&cfg);
        assert!(w.len() == 1 && w[0].contains("codex") && w[0].contains("\"bug\""), "{w:?}");
    }

    #[test]
    fn the_web_is_for_what_is_outside() {
        assert_eq!((Res.web(), Rnd.web(), Dev.web(), Wri.web()), (Web::Needed, Web::Useful, Web::No, Web::No));
        for request in [
            "ricerca sul web: confronta tre programmi",
            "cerca in rete le alternative senza chiave API",
            "search the web for the current limits",
            "find on the web who else does this",
            "trova su internet la documentazione del protocollo",
        ] {
            assert!(Web::asked(request), "{request}");
        }
        for request in [
            "a small web app to track my plants",
            "build an online shop with search",
            "metti il server in rete",
            "pubblica il sito sul web",
            "publish the page on the web",
        ] {
            assert!(!Web::asked(request), "{request}");
        }
    }

    #[test]
    fn a_request_that_opens_with_research_is_research() {
        for (request, kind) in [
            ("ricerca sul web: confronta tre programmi", Some(Res)),
            ("solo ricerca, niente codice: confronta e scrivi docs/features.md", Some(Rnd)),
            ("study how others store the vault, then propose a design", Some(Res)),
            ("compare three vulnerability scanners", Some(Res)),
            ("ricerca vulnerabilità nel login", None),
            ("add a command that compares two files", None),
            ("indaga perché il login è lento", None),
            ("indaga come mai il login è lento", None),
            ("indaga come funzionano gli exploit kit e scrivi docs/kits.md", Some(Rnd)),
            ("investigate how passkeys work", Some(Res)),
            ("investigate how the login fails", None),
        ] {
            assert_eq!(Kind::sure(request), kind, "{request}");
        }
    }

    #[test]
    fn the_words_of_a_request_suggest_a_kind() {
        for (request, kind) in [
            ("add a slugify function to utils", Dev),
            ("the parser crashes on empty input", Fix),
            ("correggi il bug del login", Fix),
            ("compare three local models for SEELE", Res),
            ("studia le alternative e poi implementa la migliore", Rnd),
            ("write the missing tests for the router", Tst),
            ("aggiorna il README con la nuova sezione", Doc),
            ("organizza un viaggio a Lisbona a maggio", Trv),
            ("plan my meals for the week", Fod),
            ("prepara il budget di gennaio", Fin),
            ("check the security of the sandbox", Int),
            ("rifattorizza il modulo casting", Ref),
            ("vorrei che seele sia un modello locale obliterato", Dev),
            ("scrivi una funzione che legge il CSV", Dat),
            ("scrivi una email al padrone di casa", Wri),
            ("move the jobs table to postgres", Dev),
            ("il testo della homepage è sbagliato", Fix),
            ("format the code with rustfmt", Dev),
        ] {
            assert_eq!(Kind::guess(request), kind, "{request}");
        }
    }
}
