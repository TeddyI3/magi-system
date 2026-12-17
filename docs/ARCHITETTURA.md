# MAGI — architettura

## Il workspace

MAGI è un workspace Cargo di undici crate. Ognuno ha un solo compito e può dipendere solo da
crate di strati più bassi:

```
7  magi            binario: argomenti, segnali, assemblaggio, --nodes / --ask / --vote / --mission
6  magi-tui        Ratatui e Crossterm: tasti, tema, disegno, ciclo eventi
5  magi-app        stato della shell ed eventi, senza nessuna libreria grafica
4  magi-mission    missioni: copia di lavoro, piano, scrittura, revisione, correzione, SEELE, decisione
3  magi-council    consiglio, casting (chi fa cosa), SEELE, engine (le decisioni condivise)
2  magi-config     schema di magi.toml, caricamento, avvisi
1  magi-backends   CLI dei modelli come processi   ·  magi-shell  comandi dell'utente  ·  magi-git  git e copie di lavoro
0  magi-text       pulizia, recinti, identificatori  ·  magi-router  lexer, rischio, privacy, file che si eseguono da soli
```

`magi-mission` sta sopra il consiglio perché usa i suoi nodi e SEELE, e sotto l'app perché la TUI e
`magi --mission` devono fare la stessa missione nello stesso modo.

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
| `magi-backends` | `process` (`Job`: ambiente senza chiavi, variabili in più, gruppo di processi, tempo massimo, interruzione, output limitato, cartella privata), un file per CLI (`claude`, `codex`, `agy`, `ollama`, `custom`) con `argv()` e `parse()` puri, `Tools` (nessuno, lettura, scrittura nella cartella), `cage` (gabbia bubblewrap per le CLI che non si contengono da sole), `spec` e `probe` | `magi-text` |
| `magi-git` | git senza hook, fsmonitor né diff esterni: `branch`, `status`, `toplevel`, `is_dirty`; `worktree` (copia all'ultimo commit, file cambiati, istantanea con patch esatta, applicazione tutto-o-niente, rimozione) | `magi-text` |
| `magi-shell` | comandi dell'utente (cattura o terminale reale), interruzione | `magi-router`, `magi-text` |
| `magi-config` | `Config` e sezioni, `load()` (mai dalla cartella corrente), `parse()`, avvisi | `magi-backends`, `magi-text` |
| `magi-council` | nodi, voti e quorum; `calls` (prompt recintati), `mock`; `seele` (allarmi su voti, risposte e lavoro delle missioni; giudizio a senso unico); `casting` (smistatore: propone progettista, scrittore e supervisore; `settle` applica le regole); `engine` (assemblaggio, domande, conclusione delle votazioni) | `magi-backends`, `magi-config`, `magi-router`, `magi-text` |
| `magi-mission` | `Team` (nodi, smistatore, SEELE, configurazione), `prepare`, `run` (ruoli, piano, giri di scrittura e revisione, avanzamento dei file, allarmi e SEELE, `Event` per chi mostra), `Report`; `plan` (progetto JSON), `review` (giudizio JSON), `diff` (righe aggiunte per file, estratti, statistiche), `prompts`, `mock` | `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-router`, `magi-text` |
| `magi-app` | `App` e i suoi moduli: `editor`, `input` (con `Key`), `builtins`, `deliberation`, `questions`, `supervision`, `mission`; `view` (righe con inchiostri semantici) | `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-mission`, `magi-router`, `magi-shell`, `magi-text` |
| `magi-tui` | `keys` (Crossterm → `Key`), `theme` (inchiostri → colori), `ui` (viste: `transcript`, `prompt`, `vote`, `mission`, `help`, pannello `council`; `text` per gli a capo, `widgets`), ciclo eventi, uscita in ordine su segnale | `magi-app`, `magi-backends`, `magi-council`, `magi-mission`, `magi-shell` |
| `magi` | `main` (argomenti, segnali, assemblaggio), `cli` (`--nodes`, `--ask`, `--vote`, `--mission`) | tutti |

**Perché l'app non conosce la grafica.** L'app riceve `Key` (non eventi di Crossterm) e descrive
ciò che va mostrato con `view::Row`: segmenti di testo con un *inchiostro* che dice il ruolo
("errore", "SEELE", "chi parla"), non il colore. `magi-tui` traduce gli inchiostri nel tema. Così
l'app si prova con tasti simulati e senza terminale (`magi-app/tests/flows.rs`), e un'altra
interfaccia (web, GUI) potrebbe usarla senza toccarla.

## I flussi

**Un comando.** `magi_app` `input::submit` → `magi_router::classify` → comando interno
(`builtins`, solo se la riga è un comando singolo) oppure, senza rischio,
`magi_shell::spawn_captured` → righe ripulite (`ShellEvent::Out`) → scrollback.

**Una domanda `??`.** `engine::plan_question` sceglie chi risponde (complessità, segreti)
e oscura per il cloud → thread con `engine::answer` → `questions::on_answer` ripulisce, mostra,
estrae il suggerimento (`engine::suggestion`) → `seele::answer_alarms` → se scatta un allarme il
suggerimento resta trattenuto finché `seele::review` non giudica.

**Un comando rischioso.** `deliberation::start_deliberation` → tre thread con
`magi_council::deliberate` (dati recintati, oscurati per il cloud) → `engine::conclude` (esito,
proposta più sicura, allarmi) → se serve, `seele::review` in un thread → `seele::settle` (un guasto
diventa veto) → `engine::runs_automatically` decide se parte; altrimenti decide l'utente.

**Una missione.** `:mission …` → `magi_router::classify` (testo intero, niente lexer) →
`mission::start_mission` → thread con `magi_mission::prepare` (copia all'ultimo commit in
`~/.local/state/magi/missions`) e `magi_mission::run`: `casting::cast` assegna i ruoli, il progettista (se serve) legge la
copia con `Tools::Read` e restituisce un `Plan`; poi, per ogni giro, lo scrittore lavora nella copia
con `Tools::Edit` mentre un secondo thread manda i file cambiati (`Event::Files`); poi
`Worktree::snapshot` e il revisore con `Tools::Read`; se chiede modifiche, un altro giro. Alla fine
`seele::work_alarms` sul diff → se scatta un allarme, `seele::review` con `Subject::Mission`. Gli
`Event` aggiornano pannello e finestra; il `Report` aspetta l'utente: `Worktree::apply` (controllo,
poi solo file, nessun commit), `keep` o `remove`. Annullare (`x x`, o uscire) ferma la CLI con il suo
gruppo di processi e toglie la copia.

Le stesse funzioni di `engine` servono `magi --ask` e `magi --vote`, e `magi_mission::run` serve
`magi --mission`: le interfacce non possono decidere in modo diverso.

## Dove si estende

- **Una nuova CLI**: un file in `magi-backends/src/` con `argv()`, `parse()` e `complete()`, una
  voce in `Backend` e in `spec::Spec`. I test di `argv()` e `parse()` non richiedono la CLI.
- **Una nuova regola di rischio**: un ramo in `magi-router/src/risk.rs` (`simple`, `git`, `find`)
  e un caso nei test `known_bypasses_are_caught` o `network_scripts_and_remote_deletes`.
- **Un nuovo allarme di SEELE**: una voce in `magi_config::Trigger` (diventa configurabile, con la
  sua etichetta), il rilevamento in `magi_council::seele` e la regola senza modello in
  `seele::review::rules_only`.
- **Un comando interno**: un ramo in `magi-app/src/builtins.rs`.
- **Una regola sui ruoli**: `casting::settle`, che ha sempre l'ultima parola sulla proposta del modello.
- **Le capacità di un modello**: `default_skill` in `magi-config`, o `[skills]` per l'utente.
- **Una vista della TUI**: un file in `magi-tui/src/ui/` e un ramo in `ui::draw`; il test
  `every_page…`/`…_draws_at_every_size` la prova da 30×8 a 220×60.
- **Un nuovo scrittore per le missioni**: l'opzione per `Tools::Edit` nell'`argv()` della CLI e
  una voce in `Backend::can_edit`, ma solo dopo una prova reale che la CLI non legga né scriva
  fuori dalla cartella (vedi SICUREZZA.md, S16: agy non l'ha passata).
- **Un nuovo allarme sul codice delle missioni**: una voce in `Trigger`, il rilevamento in
  `seele::work_alarms` (i percorsi delicati in `magi-router/src/paths.rs`) e la regola in
  `rules_only` per `Subject::Mission`.
- **Un'altra interfaccia**: un crate nuovo allo strato 6 che usa `magi-app` (tasti → `Key`,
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
| processi | `magi-backends`, `magi-shell` | chiavi tolte, gruppo ucciso (a fine tempo e a richiesta), output limitato, cartella privata, righe pulite |
| git | `magi-git` | copia di lavoro su repository veri: hook mai eseguiti, file `.git` della copia ignorato, applicazione tutto-o-niente, byte non UTF-8, binari e collegamenti |
| missioni | `magi-mission` | missione demo completa (scrive, chiede modifiche, corregge, approva), annullamento senza resti, SEELE sui file che si eseguono da soli, scrittori ammessi |
| flussi | `magi-app/tests/flows.rs` | l'app intera con tasti simulati e consiglio demo: `cd`, deliberazione, `s`, Esc, Tab, missioni (`a`, pagine, doppia `x`, Esc, F3, doppio Ctrl+D), testo incollato, modo della riga |
| viste | `magi-tui` (`TestBackend`) | ogni vista in nove dimensioni di terminale, esito del voto sempre visibile, contrasto dei colori ≥ 4.5:1 |
| binario | `magi/tests/cli.rs` | configurazione nella cartella corrente ignorata, `--vote` che non esegue, escape ripuliti, `--mission` che applica solo se glielo dici |
| architettura | `magi/tests/architecture.rs` | strati e librerie permesse |
| TUI | terminale virtuale (pyte), a mano | tasti, finestre, SEELE, con le CLI vere |
| reale | a mano | una chiamata per CLI dopo ogni modifica agli adattatori; confinamento di ogni scrittore; una missione completa |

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
| crate | 1 | 9 → 11 con le missioni |
| file sorgente | 10 | 43 → 59 (più 3 file di test di integrazione) |
| file più grande | 918 righe (`app.rs`) | circa 640 righe (`magi-mission/src/lib.rs`, un quarto di test) |
| test | 20 | 89 → 156 |
| avvisi di clippy | 0 | 0 (anche sui test) |

**Con le missioni.** git è uscito da `magi-shell` (che ora fa solo i comandi dell'utente) ed è
diventato `magi-git`, perché le copie di lavoro sono un confine di sicurezza e meritano un posto solo.
Le chiamate alle CLI hanno un livello di accesso esplicito (`Tools`) e si possono interrompere; il
flusso della missione vive in un crate suo, sopra il consiglio, condiviso da TUI e `--mission`.
