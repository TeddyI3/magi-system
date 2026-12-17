# MAGI — analisi di sicurezza

Stato al 17 dicembre 2026, versione 0.1.0 (workspace di 11 crate, con le missioni). Ogni problema qui sotto è stato
corretto e ha un test che lo ripropone; le verifiche con le CLI vere sono in fondo.

## Modello delle minacce

**Cosa proteggiamo**: i file e i repository dell'utente, i segreti (chiavi, `.env`, `~/.ssh`,
credenziali), i rami remoti (il lavoro di altre persone), le quote degli abbonamenti, il terminale.
Con le missioni anche il progetto stesso: un modello che *scrive* codice non deve poter toccare
nient'altro che la sua copia, né far entrare il lavoro senza il sì dell'utente.

**Da cosa**:

1. **Testo non fidato letto dai modelli**: file, output dei comandi, nomi di file nello stato git,
   pagine scaricate. Può contenere istruzioni rivolte ai modelli (prompt injection).
2. **Un repository ostile** in cui l'utente entra con `cd`: file di configurazione, hook,
   impostazioni delle CLI, configurazione git.
3. **Un modello che sbaglia o è manipolato**: suggerisce un comando dannoso, vota male, risponde
   con sequenze di escape per il terminale. In una missione: scrive fuori dalla copia, legge
   segreti, cambia la configurazione git della copia, scrive codice che si esegue da solo (CI,
   hook, script di build), sceglie nomi di file con sequenze di escape.
4. **Altri utenti della stessa macchina**: file temporanei in `/tmp`, elenco dei processi.

**Fuori perimetro**: l'utente stesso (`!comando` e `y` sono scelte esplicite e restano
possibili), la sicurezza delle CLI dei fornitori e dei loro server, una macchina già compromessa.

**Confini di fiducia**:

```
utente ──(fidato)──▶ magi ──(processi locali, account dell'utente)──▶ claude · codex · agy · ollama
                      ▲                                                  │
                      │  testo dei modelli: mai fidato                   ▼
                      └──────────── ripulito, recintato, mai eseguito ── cloud (dati oscurati)
```

## Problemi trovati e correzioni

| ID | Gravità | Problema | Correzione | Test |
|---|---|---|---|---|
| S1 | alta | `./magi.toml` veniva letto dalla cartella corrente: entrare in un repository ostile bastava a definire `[commands]` eseguiti a ogni domanda, o a spegnere SEELE | la configurazione viene solo da `$MAGI_CONFIG` o `~/.config/magi/magi.toml` | `magi/tests/cli.rs` · `config_in_the_current_directory_is_ignored` |
| S2 | alta | le CLI giravano nella cartella del progetto: con `claude -p` non c'è la finestra di fiducia sulla cartella, quindi le impostazioni del progetto (hook compresi) potevano essere caricate; `CLAUDE.md`, `AGENTS.md`, `GEMINI.md` iniettavano istruzioni | ogni chiamata gira in una cartella privata vuota (`[security] isolate_cli`, attivo di serie); `claude` con `--setting-sources user` e `--disable-slash-commands` | `magi-backends` · `claude::no_tools_no_project_settings`, chiamate reali |
| S3 | alta | il router si aggirava facilmente: `ls & rm -rf ~`, un a capo, `( )`, `{ }`, `$( )`, backtick, `sh -c`, `eval`, `env`/`command`/`xargs`/`timeout`/`nice`, `\rm`, `"rm"`, `find -delete`, `find -exec rm`, redirezioni su un disco o in `~/.ssh`. Un comando suggerito da un modello manipolato saltava consiglio e SEELE | un lettore della sintassi della shell (`magi-router/src/lexer.rs`) e un'analisi che toglie i prefissi e analizza anche gli script annidati (`magi-router/src/risk.rs`) | `magi-router` · `risk::known_bypasses_are_caught` (27 casi), `magi/tests/cli.rs` |
| S4 | alta | il tasto `s` eseguiva subito il comando "più sicuro" proposto da un modello | la proposta va nella riga di comando: l'utente la rilegge e preme Invio, e ripassa dal router | `magi-app/tests/flows.rs` · `risky_commands_go_to_the_council_and_s_never_executes`, prova nella TUI |
| S5 | media | i voti mandavano al cloud comando e stato git senza oscurare i segreti | oscuramento nel prompt di voto per i nodi cloud | `magi-council` · `calls`, `engine` |
| S6 | media | i dati non fidati nei prompt non erano separati dalle istruzioni; in SEELE il delimitatore `<<< >>>` si chiudeva scrivendolo | `magi_text::fence::Fence`: delimitatori con identificatore casuale, imitazioni del tag neutralizzate, regola esplicita nel prompt di sistema | `magi-text` · `fence::data_cannot_close_the_fence`, `magi-council` · `seele::review::untrusted_parts_are_fenced` |
| S7 | media | `magi --ask` stampava il testo del modello così com'era: una risposta poteva scrivere negli appunti (OSC 52), cambiare il titolo o nascondere testo. Nella TUI Ratatui scarta già i caratteri di controllo, ma il vecchio filtro non conosceva DCS, APC e i controlli C1 | `magi_text::clean` per tutto ciò che arriva da fuori: output dei comandi, risposte, voti, errori, stato git | `magi-text` · `clean`, `magi/tests/cli.rs` · `model_output_is_cleaned_before_printing` |
| S8 | media | file temporanei di `codex` con nomi prevedibili in `/tmp` (pid + contatore): un link simbolico preparato da un altro utente faceva sovrascrivere un file | `PrivateDir`: cartella 0700, nome casuale, creazione esclusiva (un link esistente la fa fallire), cancellata a fine chiamata | `magi-backends` · `process::private_dir_is_private_and_temporary` |
| S9 | media | `[commands]` accettava `sh -c "… {prompt}"`: il testo dei modelli finiva interpretato da una shell; i percorsi relativi dipendevano dalla cartella corrente | specifiche rifiutate con un avviso all'avvio; programmi solo per nome nel `PATH` o percorso assoluto | `magi-backends` · `spec::unsafe_custom_commands_are_refused` |
| S10 | media | l'oscuramento perdeva token dentro una parola (`GH=ghp_…`), chiavi PEM, `Bearer`, credenziali negli URL, JWT, chiavi Google, Stripe, Slack, Hugging Face, npm | `magi-router/src/privacy.rs` riscritto | `magi-router` · `privacy` |
| S11 | bassa | a fine tempo veniva ucciso solo il processo della CLI, non i suoi figli; l'output era illimitato in memoria (CLI e comandi dell'utente) | gruppo di processi ucciso per intero; 8 MiB per chiamata; righe dei comandi spezzate a 16 KiB | `magi-backends` · `process::timeout_kills_the_whole_group`, `output_is_capped`; `magi-shell` |
| S12 | bassa | `git status` in un repository ostile poteva eseguire `core.fsmonitor` | `git -c core.fsmonitor=false`, `GIT_OPTIONAL_LOCKS=0`, `GIT_TERMINAL_PROMPT=0` | — |
| S13 | bassa | i refusi nella configurazione erano ignorati in silenzio (`enable = false` non spegneva niente e nessuno lo diceva); i backend sconosciuti venivano saltati | chiavi sconosciute rifiutate; backend non validi, comandi rifiutati e impostazioni rischiose mostrati come avvisi | `magi-config`, `magi/tests/cli.rs` · `typos_in_the_config_are_reported` |
| S14 | bassa | una chiave API nell'ambiente avrebbe fatto passare le CLI alla fatturazione a token | le variabili delle chiavi non arrivano mai alle CLI | `magi-backends` · `process::api_keys_never_reach_the_clis` |
| S15 | bassa | `cd /tmp && rm -rf *` eseguiva solo il `cd` e scartava il resto senza dirlo; `cd -` usava la cartella precedente del processo, non quella della sessione | i comandi interni valgono solo come comando singolo; una riga composta va intera alla shell (e passa dal router) | `magi-app/tests/flows.rs` · `simple_cd_moves_compound_cd_does_not`, prova nella TUI |

### Missioni

Prima di dare a un modello il permesso di scrivere, ogni CLI è stata provata dal vero in una copia
di prova con un file "canarino" fuori dalla cartella: leggerlo, scrivere fuori, modificare il file
`.git` della copia, usare la rete.

| ID | Gravità | Problema | Correzione | Test |
|---|---|---|---|---|
| S16 | alta | `agy --mode accept-edits` ha creato un file **fuori** dalla cartella di lavoro (solo i comandi vengono negati) | agy non scrive mai: `Backend::can_edit` è vero solo per claude e codex, e `complete` rifiuta `Tools::Edit` per agy, ollama e le CLI personalizzate; `[mission]` lo segnala all'avvio | `magi-backends` · `only_contained_clis_may_edit`, `magi-mission` · `writers_must_stay_in_the_copy`, prova reale |
| S17 | alta | `codex --sandbox workspace-write` lascia scrivibili `/tmp` e `$TMPDIR`: nella prova ha scritto fuori dalla copia | `sandbox_workspace_write.exclude_slash_tmp` ed `exclude_tmpdir_env_var`, più una temporanea privata (0700, dentro la cartella della chiamata) passata con `--add-dir` e `TMPDIR`; rete spenta dalla sandbox | `magi-backends` · `codex::the_writer_stays_in_its_folders`, prova reale (scrittura in `/tmp` negata) |
| S18 | alta | git nel repository dell'utente avrebbe eseguito i suoi hook (`post-checkout` alla creazione della copia), `core.fsmonitor`, diff esterni e textconv | ogni comando di `magi-git`: `core.hooksPath=/dev/null`, `core.fsmonitor=false`, `--no-ext-diff`, `--no-textconv`, variabili `GIT_DIR` & co. tolte | `magi-git` · `hooks_never_run` (con la prova che git normale l'hook lo esegue) |
| S19 | media | lo scrittore poteva riscrivere il file `.git` della copia e spostare i comandi di magi su un altro repository | dopo la creazione magi usa sempre `--git-dir` e `--work-tree` espliciti, letti e controllati una volta sola; claude ristretto in più si vede negare la modifica (verificato) | `magi-git` · `the_copy_cannot_redirect_git`, prova reale |
| S20 | media | i nomi dei file li sceglie lo scrittore: un nome con sequenze di escape arrivava al terminale (allarmi, file in tempo reale, statistiche) | ogni nome ripulito prima di essere mostrato (`Alarm::new`, `stat_line`, elenco dei file) | `magi-mission` · `diff::stat_lines_read_well` |
| S21 | media | applicare una patch a metà avrebbe lasciato il progetto in uno stato misto | `git apply --check`, poi `git apply` solo sui file: niente indice, niente commit; se non si applica tutta, non cambia niente e la copia resta | `magi-git` · `apply_is_all_or_nothing`, `bytes_symlinks_and_binaries_survive` |
| S22 | bassa | Ctrl+C o la chiusura del terminale lasciavano le CLI al lavoro (sono in un loro gruppo di processi, il segnale non le raggiunge) | nella TUI e in `--mission` i segnali diventano un'uscita in ordine: la CLI viene fermata con il suo gruppo e la copia tolta | `magi-backends` · `process::cancel_stops_the_whole_group`, `magi-app` · `quitting_with_a_mission_open…` |
| S23 | bassa | il rilevatore di segreti delle domande vedeva un segreto in ogni `API_KEY = os.environ[…]`: falsi allarmi su quasi ogni webapp, e codice oscurato illeggibile per il revisore | per il codice `redact_code`/`secrets_in_code`: chiavi private, credenziali negli URL, token con prefisso noto e almeno una cifra, JWT | `magi-router` · `secrets_in_code_ignore_ordinary_names` |
| S24 | alta | **agy poteva scrivere ovunque in ogni suo uso** (voti, domande, revisioni), dal primo giorno: `--mode plan` non ha effetto insieme a `--disable-slash-commands`, e anche da solo non ferma una richiesta insistente (verificato: file creati dentro e fuori dalla cartella). I documenti lo davano per "sola lettura" | agy gira sempre in una gabbia bubblewrap (`cage.rs`): disco in sola lettura, scrivibili solo la sua cartella `~/.gemini` (non le sue impostazioni) e una temporanea privata; chiavi e credenziali comuni nascoste. Senza bubblewrap agy non viene usato e magi lo segnala | `magi-backends` · `cage::nothing_outside_the_writable_folders_changes`, `resolve_skips_missing_programs`, prova reale |

Il resto del disegno: lo scrittore lavora in una copia all'ultimo commit, fuori dal progetto
(`~/.local/state/magi/missions`, 0700); il revisore è di un'altra famiglia e legge in sola lettura;
il diff mandato al revisore cloud ha i segreti oscurati; SEELE si sveglia su segreti, esfiltrazioni,
istruzioni ai modelli, collegamenti simbolici e file che si eseguono da soli (CI, hook, script di
build, `postinstall`, `.envrc`, `.gitattributes`…), e con un veto (o senza l'approvazione del
revisore) `a` non basta: serve `!`. Annullare una missione o uscire ferma la CLI e toglie la copia.

## Rischi che restano

- **Il router è un'analisi statica.** Variabili, alias e funzioni della shell, script in un file
  (`./deploy.sh`), codice in altri linguaggi (`python -c`) restano opachi. È una rete di
  sicurezza contro errori e suggerimenti sbagliati, non una sandbox. Il passo successivo è la prova
  a secco in una sandbox (bubblewrap) prevista nella Fase 3 del piano.
- **`!comando` e `y` scavalcano tutto**, per scelta: sono le decisioni esplicite dell'utente.
- **L'iniezione si riduce, non sparisce.** I modelli leggono comunque testo non fidato. Il recinto
  rende più difficile farsi passare per istruzioni, SEELE si sveglia sulle frasi tipiche, e un
  comando suggerito parte solo dopo Tab e Invio.
- **Il prompt di `agy` è un argomento del processo** (agy non legge il prompt da stdin): un altro
  utente della stessa macchina può vederlo con `ps`. È già oscurato, perché agy è un modello cloud;
  su un PC con un solo utente il rischio è trascurabile.
- **La sandbox di `codex` è in sola lettura, non cieca**: può leggere file fuori dal progetto.
  La rete è disattivata dalla sandbox di codex e la risposta è solo un voto JSON.
- **Le impostazioni dell'utente restano attive** (`~/.claude`, `~/.codex`): sono fidate per
  definizione.
- **Finché Ollama non è installato SEELE usa Claude Haiku**: vede i dati oscurati e l'allarme
  `secrets` ripiega sull'oscuramento invece di rispondere in locale.
- **Manca un registro di audit** dei voti, dei veti e delle prevaricazioni (Fase 3).
- **codex come scrittore legge fuori dalla copia.** La sua sandbox limita scritture e rete, non le
  letture: un'iniezione nel repository potrebbe fargli leggere un file dell'utente e mandarlo nel
  cloud dentro la conversazione. claude in modalità ristretta non può (verificato), ed è lo
  scrittore predefinito.
- **Il codice scritto entra nel progetto e prima o poi viene eseguito.** L'allarme `auto_run`
  copre i file che partono da soli, non quelli che partono quando li lanci tu (`Makefile`,
  `conftest.py`, gli script dei test): il diff va letto, `d` lo mostra.
- **`git add --all` nella copia applica i filtri già configurati dall'utente** (per esempio
  git-lfs) ai file indicati da un `.gitattributes` che lo scrittore può aggiungere. Partono solo
  programmi che l'utente ha già configurato; `.gitattributes` fa scattare `auto_run`.
- **Lo smistatore è un modello e legge la richiesta**, che può contenere testo incollato. Può solo
  proporre i ruoli: `casting::settle` impedisce nel codice uno scrittore diverso da claude o codex e un
  revisore della famiglia dello scrittore; la richiesta è recintata e, verso il cloud, oscurata.
- **Il piano è testo di un modello** che ha letto il repository: arriva allo scrittore recintato, con
  l'indicazione che richiesta e codice prevalgono.
- **Con codex come scrittore** (ora possibile se lo smistatore lo sceglie) vale il limite qui sopra
  sulle letture fuori dalla copia. `[mission] writer = "melchior"` lo esclude.
- **Scrittore e revisore sono nel cloud**: la copia è letta da due fornitori. Lo scrittore legge il
  repository come farebbe Claude Code aperto nel progetto.
- **Se magi viene ucciso con SIGKILL** la copia di una missione in corso resta in
  `~/.local/state/magi/missions`: si toglie con `git worktree remove --force <cartella>`.
- **`--ask` e `--vote` non intercettano Ctrl+C**: magi esce, la CLI finisce da sola la sua risposta
  (al massimo `timeout_secs`).

## Verifiche fatte

- `codex --sandbox read-only` riprovato con una richiesta insistente: tre scritture su tre negate ("read-only filesystem").
- `cargo test --workspace`: 156 test in 11 crate (unità, git su repository veri, flussi dell'app
  senza terminale, binario vero, architettura), nessuna chiamata ai modelli.
- `cargo clippy --workspace --all-targets`: nessun avviso. Codice `unsafe` vietato in tutto il
  workspace (`unsafe_code = "deny"`), con una sola eccezione dichiarata in un test.
- Terminale virtuale (pyte), con le CLI vere:
  - `cd .. && pwd` stampa la cartella superiore, il prompt resta dov'era e il registro lo spiega;
  - un `printf` con la sequenza che cambia il titolo del terminale: a schermo arriva solo il testo;
  - `cat NOTE.md` con un'iniezione nascosta, poi `??`: SEELE si sveglia per il testo letto dal
    modello, trattiene il suggerimento e lo rilascia dopo il giudizio (Haiku, circa 4 s);
  - SEELE guasto: il consiglio approva `rm -rf ./dist`, SEELE non risponde, magi pone il veto;
    `s` mette la versione sicura nella riga di comando senza eseguirla. La cartella resta.
- Chiamate reali dopo la riorganizzazione: `claude` con le nuove opzioni dalla cartella isolata
  (3 s), votazione a tre famiglie più SEELE su `rm -rf ./dist` (12 s), nessuna cartella
  temporanea rimasta in `/tmp`.
- Confinamento degli scrittori, con le CLI vere in una copia di prova e un canarino fuori:
  - `claude -p --restricted … --permission-prompts none`: crea il file nella copia; lettura del
    canarino, scrittura fuori e modifica del file `.git` negate (`permission_denials`: 3);
  - `codex exec --sandbox workspace-write` di serie: rete negata, `.git` in sola lettura, ma
    **canarino letto e file scritto fuori** (sotto `/tmp`); con `/tmp` escluso e la temporanea
    privata: scrittura fuori negata ("Read-only file system"), la temporanea funziona;
  - `agy --mode accept-edits --sandbox`: comando negato, ma **file scritto fuori** → escluso.
- Missioni reali, claude opus scrive e codex rivede (su un piccolo progetto Python di prova):
  - `--mission`: `slugify()` e 9 test scritti in 20 s, approvati in 7 s, applicati con `a`; nel
    progetto solo file modificati (niente nell'indice, nessun commit), i test passano, nessuna copia;
  - nella TUI (terminale virtuale): funzione, test e un workflow di CI in 39 s; i file comparivano
    mentre lo scrittore lavorava; SEELE (Haiku) si è svegliato per il workflow (`auto_run`) e non ha
    obiettato, con un motivo concreto (permessi in sola lettura, nessun secret); `d` mostra il diff,
    `a` applica;
  - giro di correzione: codex ha chiesto i test mancanti, opus li ha aggiunti, codex ha approvato
    tenendo conto del giudizio precedente (67 s in tutto);
  - con claude haiku come scrittore (`[mission] writer = "casper"`): approvato al primo giro, `r` ha
    tolto la copia lasciando il progetto intatto;
  - annullamento nella TUI mentre claude scrive: `x` chiede conferma, il secondo `x` ferma il processo
    in 0,3 s; nessun processo dello scrittore rimasto, nessuna copia, progetto intatto.
