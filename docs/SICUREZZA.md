# MAGI — analisi di sicurezza

Stato al 16 dicembre 2026, versione 0.1.0 (workspace di 9 crate). Ogni problema qui sotto è stato corretto e ha un test
che lo ripropone; le verifiche con le CLI vere sono in fondo.

## Modello delle minacce

**Cosa proteggiamo**: i file e i repository dell'utente, i segreti (chiavi, `.env`, `~/.ssh`,
credenziali), i rami remoti (il lavoro di altre persone), le quote degli abbonamenti, il terminale.

**Da cosa**:

1. **Testo non fidato letto dai modelli**: file, output dei comandi, nomi di file nello stato git,
   pagine scaricate. Può contenere istruzioni rivolte ai modelli (prompt injection).
2. **Un repository ostile** in cui l'utente entra con `cd`: file di configurazione, hook,
   impostazioni delle CLI, configurazione git.
3. **Un modello che sbaglia o è manipolato**: suggerisce un comando dannoso, vota male, risponde
   con sequenze di escape per il terminale.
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

## Verifiche fatte

- `cargo test --workspace`: 89 test in 9 crate (unità, flussi dell'app senza terminale, binario vero,
  architettura), nessuna chiamata ai modelli.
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
