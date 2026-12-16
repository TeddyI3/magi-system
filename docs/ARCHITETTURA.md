# MAGI — architettura

## Il workspace

MAGI è un workspace Cargo di nove crate. Ognuno ha un solo compito e può dipendere solo da
crate di strati più bassi:

```
6  magi            binario: argomenti, assemblaggio, --nodes / --ask / --vote
5  magi-tui        Ratatui e Crossterm: tasti, tema, disegno, ciclo eventi
4  magi-app        stato della shell ed eventi, senza nessuna libreria grafica
3  magi-council    consiglio, SEELE, engine (le decisioni condivise)
2  magi-config     schema di magi.toml, caricamento, avvisi
1  magi-backends   CLI dei modelli come processi isolati   ·  magi-shell    comandi dell'utente, git
0  magi-text       pulizia, recinti, identificatori        ·  magi-router   lexer, rischio, privacy
```

Le regole, e chi le fa rispettare:

| Regola | Controllo |
|---|---|
| un crate usa solo ciò che dichiara nel suo `Cargo.toml` | il compilatore |
| niente cicli fra crate | Cargo |
| le dipendenze puntano solo verso il basso; ogni crate ha uno strato | `crates/magi/tests/architecture.rs` |
| Ratatui, Crossterm e Chrono solo in `magi-tui` | `crates/magi/tests/architecture.rs` |
| niente codice `unsafe` (una sola eccezione dichiarata, in un test) | `unsafe_code = "deny"` per tutto il workspace |

## Crate per crate

| Crate | Contenuto | Dipende da |
|---|---|---|
| `magi-text` | `clean` (escape e controlli tolti), `fence` (recinti per i dati non fidati), `ids` | — |
| `magi-router` | `lexer` (sintassi della shell), `risk` (distruttivo / irreversibile), `privacy` (oscuramento, esfiltrazione, iniezione), `classify`, `complexity` | — |
| `magi-backends` | `process` (ambiente senza chiavi, gruppo di processi, tempo massimo, output limitato, cartella privata), un file per CLI (`claude`, `codex`, `agy`, `ollama`, `custom`) con `argv()` e `parse()` puri, `spec` e `probe` | `magi-text` |
| `magi-shell` | comandi dell'utente (cattura o terminale reale), interruzione, git senza effetti collaterali | `magi-router`, `magi-text` |
| `magi-config` | `Config` e sezioni, `load()` (mai dalla cartella corrente), `parse()`, avvisi | `magi-backends`, `magi-text` |
| `magi-council` | nodi, voti e quorum; `calls` (prompt recintati), `mock`; `seele` (allarmi, giudizio a senso unico); `engine` (assemblaggio, domande, conclusione delle votazioni) | `magi-backends`, `magi-config`, `magi-router`, `magi-text` |
| `magi-app` | `App` e i suoi moduli: `editor`, `input` (con `Key`), `builtins`, `deliberation`, `questions`, `supervision`; `view` (righe con inchiostri semantici) | `magi-backends`, `magi-config`, `magi-council`, `magi-router`, `magi-shell`, `magi-text` |
| `magi-tui` | `keys` (Crossterm → `Key`), `theme` (inchiostri → colori), `ui` (`terminal`, `panel`, `modal`, `widgets`), ciclo eventi | `magi-app`, `magi-backends`, `magi-council`, `magi-shell` |
| `magi` | `main` (argomenti, assemblaggio), `cli` (`--nodes`, `--ask`, `--vote`) | tutti |

**Perché l'app non conosce la grafica.** L'app riceve `Key` (non eventi di Crossterm) e descrive
ciò che va mostrato con `view::Row`: segmenti di testo con un *inchiostro* che dice il ruolo
("errore", "SEELE", "chi parla"), non il colore. `magi-tui` traduce gli inchiostri nel tema. Così
l'app si prova con tasti simulati e senza terminale (`magi-app/tests/flows.rs`), e un'altra
interfaccia (web, GUI) potrebbe usarla senza toccarla.

## I tre flussi

**Un comando.** `magi_app` `input::submit` → `magi_router::classify` → comando interno
(`builtins`, solo se la riga è un comando singolo) oppure, senza rischio,
`magi_shell::spawn_captured` → righe ripulite (`ShellEvent::Out`) → scrollback.

**Una domanda `??`.** `engine::plan_question` sceglie chi risponde (complessità, segreti, budget)
e oscura per il cloud → thread con `engine::answer` → `questions::on_answer` ripulisce, mostra,
estrae il suggerimento (`engine::suggestion`) → `seele::answer_alarms` → se scatta un allarme il
suggerimento resta trattenuto finché `seele::review` non giudica.

**Un comando rischioso.** `deliberation::start_deliberation` → tre thread con
`magi_council::deliberate` (dati recintati, oscurati per il cloud) → `engine::conclude` (esito,
proposta più sicura, allarmi) → se serve, `seele::review` in un thread → `seele::settle` (un guasto
diventa veto) → `engine::runs_automatically` decide se parte; altrimenti decide l'utente.

Le stesse funzioni di `engine` servono `magi --ask` e `magi --vote`: le due interfacce non
possono decidere in modo diverso.

## Dove si estende

- **Una nuova CLI**: un file in `magi-backends/src/` con `argv()`, `parse()` e `complete()`, una
  voce in `Backend` e in `spec::Spec`. I test di `argv()` e `parse()` non richiedono la CLI.
- **Una nuova regola di rischio**: un ramo in `magi-router/src/risk.rs` (`simple`, `git`, `find`)
  e un caso nei test `known_bypasses_are_caught` o `network_scripts_and_remote_deletes`.
- **Un nuovo allarme di SEELE**: una voce in `magi_config::Trigger` (diventa configurabile, con la
  sua etichetta), il rilevamento in `magi_council::seele` e la regola senza modello in
  `seele::review::rules_only`.
- **Un comando interno**: un ramo in `magi-app/src/builtins.rs`.
- **Un'altra interfaccia**: un crate nuovo allo strato 5 che usa `magi-app` (tasti → `Key`,
  `Row` → il proprio disegno), più una riga in `architecture.rs`.
- **Un nuovo crate**: una riga in `LAYERS` di `architecture.rs`, altrimenti il test fallisce.

## Comandi

```sh
cargo test --workspace                  # tutti i test (nessuna chiamata ai modelli)
cargo test -p magi-router               # un crate da solo
cargo clippy --workspace --all-targets  # avvisi, test compresi
cargo run --release                     # la shell
```

## Test

| Livello | Dove | Cosa |
|---|---|---|
| unità | `#[cfg(test)]` in ogni crate | lexer, rischio, oscuramento, quorum, instradamento, adattatori, editor, righe e tasti |
| processi | `magi-backends`, `magi-shell` | chiavi tolte, gruppo ucciso, output limitato, cartella privata, righe pulite |
| flussi | `magi-app/tests/flows.rs` | l'app intera con tasti simulati e consiglio demo: `cd`, deliberazione, `s`, Esc, Tab |
| binario | `magi/tests/cli.rs` | configurazione nella cartella corrente ignorata, `--vote` che non esegue, escape ripuliti |
| architettura | `magi/tests/architecture.rs` | strati e librerie permesse |
| TUI | terminale virtuale (pyte), a mano | tasti, finestre, SEELE, con le CLI vere |
| reale | a mano | una chiamata per CLI dopo ogni modifica agli adattatori |

I test automatici non chiamano mai un modello: usano `mock`, programmi di sistema e
configurazioni scritte apposta.

## Analisi strutturale: com'era e cosa è cambiato

| Problema | Effetto | Correzione |
|---|---|---|
| un solo crate: gli strati erano una convenzione | niente impediva a un modulo basso di usarne uno alto | 9 crate; il compilatore e un test d'architettura fanno rispettare gli strati |
| l'app costruiva righe di Ratatui e leggeva tasti di Crossterm | l'app non si provava senza terminale e non si poteva cambiare interfaccia | `view::Row` con inchiostri semantici e `Key`; la grafica solo in `magi-tui` |
| `app.rs` di 918 righe: editor della riga, comandi interni, votazioni, SEELE, domande, stile | ogni modifica toccava tutto; l'editor non era testabile | sette moduli per responsabilità; `LineEditor` a sé, con test |
| la logica di domande e votazioni era duplicata fra la TUI e `--ask`/`--vote` | le due strade potevano divergere (e lo facevano: `--ask` estraeva il suggerimento in un altro modo) | `engine`: decisioni condivise e testate |
| `shell` (strato basso) dipendeva dai messaggi dell'app | dipendenza circolare fra strati | `ShellEvent` e una funzione `Emit` passata da chi chiama |
| processi, quattro adattatori e parsing in un file | nessun test possibile senza le CLI installate | un file per CLI con `argv()`/`parse()` puri |
| router basato sulla divisione per spazi, con dentro classificazione, privacy e complessità | aggirabile (vedi SICUREZZA.md, S3), difficile da estendere | `magi-router`: `lexer`, `risk`, `privacy` |
| backend come stringhe saltate in silenzio se sbagliate | un refuso faceva cambiare modello senza avviso | `Spec` con `FromStr` e avvisi all'avvio |
| testo esterno mostrato com'era in più punti | escape e controlli fino al terminale | un solo punto: `magi_text::clean` |

| Misura | Prima | Dopo |
|---|---|---|
| crate | 1 | 9 |
| file sorgente | 10 | 43 (più 3 file di test di integrazione) |
| file più grande | 918 righe (`app.rs`) | 517 righe (`magi-router/src/risk.rs`, di cui 96 di test) |
| test | 20 | 89 |
| avvisi di clippy | 0 | 0 (anche sui test) |
