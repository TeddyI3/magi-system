//! The words that [`crate::want`] listens for, in the two languages the user speaks to magi
//! in: one list for each thing that a word may say. How they are weighed is not here.

/// Words that say to go on. Alone, or with nothing but [`BACK`] words after them.
pub(crate) const ONWARD: [&str; 18] = [
    "continue",
    "proceed",
    "continua",
    "continuare",
    "continui",
    "riprendi",
    "riprendere",
    "prosegui",
    "proseguire",
    "procedi",
    "retry",
    "riprova",
    "ricomincia",
    "resume",
    "finish",
    "finisci",
    "completa",
    "termina",
];
/// The first of them mean it wherever they are, next to the work itself (`until you cannot
/// continue the mission`); alone, the last ones say too little (`finish`, `termina`).
pub(crate) const MEANT: usize = 13;
pub(crate) const SHORT: [&str; 4] = ["finish", "finisci", "completa", "termina"];

/// Words that point back at the work already begun, or say nothing by themselves.
pub(crate) const BACK: [&str; 61] = [
    "with",
    "the",
    "this",
    "that",
    "what",
    "where",
    "from",
    "you",
    "we",
    "it",
    "your",
    "our",
    "were",
    "was",
    "left",
    "off",
    "started",
    "began",
    "stopped",
    "previous",
    "last",
    "earlier",
    "yesterday",
    "before",
    "again",
    "on",
    "da",
    "dove",
    "eri",
    "eravamo",
    "rimasto",
    "rimasti",
    "la",
    "il",
    "lo",
    "di",
    "del",
    "della",
    "con",
    "quello",
    "che",
    "hai",
    "avevi",
    "iniziato",
    "cominciato",
    "questa",
    "questo",
    "ultima",
    "ultimo",
    "precedente",
    "prima",
    "ieri",
    "pure",
    "così",
    "ti",
    "sei",
    "interrotto",
    "interrotta",
    "fallita",
    "è",
    "failed",
];
pub(crate) const WORK: [&str; 9] =
    ["mission", "missione", "missioni", "task", "work", "job", "lavoro", "compito", "attività"];

/// Verbs that start a program that is there.
pub(crate) const RUNNING: [&str; 7] = ["run", "execute", "launch", "start", "esegui", "lancia", "avvia"];

/// Verbs that send a program to look for something, when it is said that a program does it.
pub(crate) const LOOKING: [&str; 13] = [
    "search",
    "look",
    "find",
    "scan",
    "check",
    "analyze",
    "analyse",
    "cerca",
    "trova",
    "scansiona",
    "controlla",
    "analizza",
    "verifica",
];

/// What is started or tried when it is the program itself, and not one of its parts.
pub(crate) const PROGRAM: [&str; 28] = [
    "program",
    "programs",
    "programma",
    "programmi",
    "tool",
    "app",
    "application",
    "applicazione",
    "strumento",
    "utility",
    "script",
    "scripts",
    "command",
    "commands",
    "comando",
    "comandi",
    "scanner",
    "cli",
    "bot",
    "server",
    "demo",
    "eseguibile",
    "binary",
    "game",
    "gioco",
    "suite",
    "test",
    "tests",
];

/// Something that is to happen every time is a feature, not a run.
pub(crate) const HABIT: [&str; 19] = [
    "automatically",
    "always",
    "default",
    "startup",
    "boot",
    "whenever",
    "daily",
    "nightly",
    "night",
    "day",
    "week",
    "automatico",
    "automaticamente",
    "sempre",
    "ogniqualvolta",
    "notte",
    "giorno",
    "settimana",
    "mattina",
];

/// Data given to a program: `with the username …`, `con il dominio …`.
pub(crate) const DATA: [&str; 24] = [
    "username",
    "user",
    "nickname",
    "nick",
    "name",
    "nome",
    "cognome",
    "email",
    "mail",
    "domain",
    "dominio",
    "url",
    "link",
    "ip",
    "address",
    "indirizzo",
    "phone",
    "telefono",
    "number",
    "numero",
    "file",
    "sito",
    "site",
    "handle",
];

/// What the user wants to read in the end: written about a run, it is not a change.
pub(crate) const ACCOUNTS: [&str; 16] = [
    "report",
    "rapporto",
    "resoconto",
    "summary",
    "riassunto",
    "sintesi",
    "recap",
    "riepilogo",
    "relazione",
    "table",
    "result",
    "results",
    "risultato",
    "risultati",
    "output",
    "esito",
];

/// Words that open a question.
pub(crate) const ASKING: [&str; 25] = [
    "what", "how", "why", "which", "who", "whose", "where", "when", "cosa", "cos", "come", "com", "perché", "perche",
    "quale", "quali", "qual", "quanto", "quanta", "quanti", "quante", "chi", "dove", "dov", "quando",
];

/// Verbs that ask to be told, as long as it is not in a file.
pub(crate) const EXPLAINING: [&str; 7] =
    ["explain", "spiega", "spiegami", "spieghi", "describe", "descrivi", "descrivimi"];
/// Others, that may be about a program too (`show me what it finds`).
pub(crate) const TELLING: [&str; 18] = [
    "tell",
    "show",
    "list",
    "summarize",
    "summarise",
    "remind",
    "count",
    "find",
    "dimmi",
    "mostrami",
    "elenca",
    "elencami",
    "riassumi",
    "riassumimi",
    "ricordami",
    "dammi",
    "conta",
    "trova",
];
/// What somebody wants when they want to know.
pub(crate) const KNOWING: [&str; 13] = [
    "know",
    "understand",
    "understood",
    "learn",
    "see",
    "sapere",
    "capire",
    "capito",
    "capisco",
    "vedere",
    "conoscere",
    "imparare",
    "sapessi",
];
/// Things that are told, not made: `mi serve un consiglio`.
pub(crate) const TOLD: [&str; 35] = [
    "explanation",
    "spiegazione",
    "idea",
    "ideas",
    "idee",
    "advice",
    "consiglio",
    "consigli",
    "opinion",
    "parere",
    "opinione",
    "hand",
    "mano",
    "help",
    "aiuto",
    "list",
    "lista",
    "elenco",
    "summary",
    "riassunto",
    "sintesi",
    "recap",
    "riepilogo",
    "example",
    "esempio",
    "command",
    "comando",
    "answer",
    "risposta",
    "link",
    "information",
    "informazione",
    "informazioni",
    "info",
    "conferma",
];

/// Words that open a question to be answered yes or no, about how things are. `Can you…?` is
/// a request, and does not begin like this once the polite words are gone.
pub(crate) const YES_OR_NO: [&str; 27] = [
    "is", "are", "was", "were", "does", "do", "did", "has", "have", "will", "should", "posso", "possiamo", "devo", "c",
    "ci", "esiste", "esistono", "serve", "servono", "è", "sono", "si", "ha", "hanno", "basta", "conviene",
];

/// Words between a question and a second request in the same sentence.
pub(crate) const AND: [&str; 7] = ["and", "then", "e", "ed", "poi", "plus", "quindi"];

/// A wish for something that is not there.
pub(crate) const NEEDS: [&str; 15] = [
    "want",
    "need",
    "needs",
    "missing",
    "voglio",
    "vogliamo",
    "vorrei",
    "vorremmo",
    "vorrebbe",
    "serve",
    "servirebbe",
    "servono",
    "bisogno",
    "manca",
    "mancano",
];
/// How something ought to be, and is not.
pub(crate) const OUGHT: [&str; 7] = ["should", "must", "bisogna", "deve", "devono", "dovrebbe", "dovrebbero"];

pub(crate) const ARTICLES: [&str; 9] = ["a", "an", "the", "un", "una", "uno", "di", "of", "some"];
