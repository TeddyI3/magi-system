# MAGI 三賢者

Una shell da terminale con un **consiglio di tre modelli** sotto la scocca.
I modelli sono le CLI che hai già installato e con cui hai già fatto l'accesso
(`claude`, `codex`, `agy`, `ollama`, o qualsiasi altra): niente API, niente chiavi.
Si usa come una shell normale; in più puoi fare domande al consiglio (`??`)
e i comandi pericolosi vengono messi ai voti prima di partire.

| Nodo | Ruolo | Ordine dei backend (il primo installato vince) |
|---|---|---|
| **MELCHIOR · 1** | lo scienziato: pianifica, ragiona | `claude -p` opus → agy → codex |
| **BALTHASAR · 2** | la madre: sicurezza, privacy, revisione | `codex exec` → claude haiku → agy |
| **CASPER · 3** | la donna: intuito pratico, risposte rapide | `agy -p` → claude haiku → codex |
| **SEELE** | il supervisore: dorme, si sveglia sugli allarmi | ollama qwen3:14b → claude haiku → codex → agy → regole |

Su questa macchina oggi: MELCHIOR = Claude, BALTHASAR = Codex, CASPER = Gemini (agy),
SEELE = Claude Haiku finché non installi Ollama. Tre famiglie diverse nel consiglio,
quindi voti più indipendenti.

## Avvio

```sh
cargo run --release          # oppure: cargo build --release && ./target/release/magi
./target/release/magi --nodes   # mostra quali backend sono stati rilevati
```

Ogni CLI va usata con l'accesso che ha già: `claude` con l'account claude.ai,
`codex` con l'account ChatGPT, `agy` con l'account Google. Nessun abbonamento API:
magi toglie dall'ambiente delle CLI le variabili delle chiavi API (`ANTHROPIC_API_KEY`,
`OPENAI_API_KEY`, `GEMINI_API_KEY`, …), così non possono passare alla fatturazione a
token nemmeno se una chiave è impostata. La "stima" in alto è il prezzo di listino che
`claude -p` riporta per ogni chiamata: con l'abbonamento non la paghi, consumi la quota.
Se nessuna CLI è installata, magi parte in **modalità demo**: la shell e le
deliberazioni funzionano con regole locali deterministiche.

```sh
magi --ask "comando per vedere lo spazio libero"     # domanda senza TUI
magi --vote "git push --force origin main"           # fa votare, non esegue
cp magi.example.toml ~/.config/magi/magi.toml        # per cambiare nodi e ordine
```

Come vengono invocate le CLI (sempre in sola lettura):

| CLI | Invocazione |
|---|---|
| claude | `claude -p --output-format json --tools "" --system-prompt … --json-schema …` |
| codex | `codex exec --sandbox read-only --ephemeral --output-schema … -o <file> -` |
| agy | `agy --output-format json --mode plan --json-schema … -p …` |
| ollama | `ollama run <modello> [--format json]` |
| altre | `[commands.<nome>]` in magi.toml, con segnaposto `{prompt}` / `{system}` |

## Uso

| Input | Effetto |
|---|---|
| `comando` | eseguito con `/bin/sh -c`, output nella scrollback |
| `?? domanda` / Ctrl+Spazio | il router sceglie il nodo in base alla complessità |
| `!comando` | esegue senza deliberazione |
| Tab | inserisce il comando suggerito dall'ultima risposta |
| `:nodi`, `:aiuto` | stato dei nodi, aiuto |
| F2 | mostra/nasconde il pannello del consiglio |
| PagSu / PagGiù | scorre l'output |
| Ctrl+C / Ctrl+D | interrompe il comando / esce |

I programmi a schermo intero (vim, htop, ssh, …) ricevono il terminale reale
e al ritorno la TUI si ridisegna.

## Deliberazione

Il router classifica i comandi rischiosi:

- **distruttivo** (`rm -r` nel progetto, `git reset --hard`, `curl … | sh`): basta la maggioranza, 2 su 3
- **irreversibile** (cancellazioni fuori dal progetto, `push --force`, `sudo`, `dd`, `mkfs`): serve l'unanimità

Ogni nodo vota 承認 approva, 否決 nega o 条件 condizionato, e può proporre una
versione più sicura. Un nodo che non risponde non approva mai. Con `s` la versione sicura va
nella riga di comando: la rileggi e la confermi con Invio.

Le domande per i modelli non locali passano prima da un filtro che oscura i
segreti evidenti (chiavi API, token, password).

## SEELE

Sopra il consiglio c'è SEELE, pensato per un modello locale. Dorme finché non
scatta un allarme. Gli allarmi sono regole nel codice, che nessun modello può spegnere:

| Allarme | Quando |
|---|---|
| `approved_risky` | il consiglio approva un comando rischioso: l'esecuzione aspetta SEELE |
| `split_vote` | un nodo approva e un altro nega |
| `outside_project` | il comando tocca file fuori dal progetto o usa `sudo` |
| `risky_suggestion` | una risposta di `??` suggerisce un comando rischioso: Tab resta bloccato |
| `exfiltration` | chiavi ssh, `.env` o credenziali insieme a uno strumento di rete |
| `injection` | istruzioni rivolte ai modelli, nella risposta **o nel testo che il modello ha letto** |
| `secrets` | la domanda contiene segreti: se SEELE è locale risponde lui e nulla lascia la macchina |

Il suo potere è a senso unico: 異議なし (nessuna obiezione) lascia passare ciò che il
consiglio ha già deciso, 拒否 (veto) riporta la decisione a te. Non può approvare né
sbloccare niente: se il modello risponde "approve" o qualcosa di illeggibile, conta
come guasto. Se SEELE non risponde, con `on_unavailable = "ask"` (predefinito) magi
ti mostra l'allarme e chiede a te; non lascia mai passare in silenzio.

Se Ollama non c'è, SEELE usa il primo modello predefinito disponibile (Claude Haiku
qui). Funziona, ma i dati gli arrivano oscurati e l'allarme `secrets` ripiega
sull'oscuramento.

## Sicurezza

- La configurazione viene solo da `$MAGI_CONFIG` o `~/.config/magi/magi.toml`, **mai dalla
  cartella corrente**: un `magi.toml` dentro un repository scaricato non viene letto. Le chiavi
  sconosciute sono un errore; backend e comandi non validi diventano avvisi all'avvio.
- Le CLI dei modelli girano in una **cartella privata vuota** (`[security] isolate_cli`): non
  leggono hook, `CLAUDE.md` o `AGENTS.md` del progetto. Non ricevono chiavi API, hanno un tempo
  massimo (scaduto il quale muore tutto il loro gruppo di processi) e un output limitato.
- Il router legge la sintassi della shell: separatori, a capo, `$(…)`, `sh -c`, `eval`, prefissi
  come `env`, `xargs`, `timeout`, `find -delete` non lo aggirano.
- Il testo dei modelli non è mai eseguito né mostrato così com'è: viene ripulito dalle sequenze di
  escape, e nei prompt i dati non fidati sono chiusi fra delimitatori casuali. Anche la "versione
  sicura" (`s` nella deliberazione) va nella riga di comando, da rileggere e confermare.

L'analisi completa, con i problemi trovati e i rischi che restano, è in
[docs/SICUREZZA.md](docs/SICUREZZA.md).

## Struttura

Un workspace Cargo di nove crate, ognuno con un solo compito; le dipendenze vanno solo verso il
basso e un test lo verifica.

```
crates/magi            binario: argomenti, --nodes, --ask, --vote
crates/magi-tui        Ratatui e Crossterm: tasti, tema, disegno, ciclo eventi
crates/magi-app        stato della shell ed eventi, senza libreria grafica
crates/magi-council    consiglio, SEELE, engine (decisioni condivise fra TUI e CLI)
crates/magi-config     schema di magi.toml, caricamento, avvisi
crates/magi-backends   le CLI dei modelli (claude, codex, agy, ollama, custom) come processi isolati
crates/magi-shell      comandi dell'utente, interruzione, git
crates/magi-router     lexer della shell, rischio, privacy
crates/magi-text       pulizia del testo esterno, recinti per i prompt, identificatori
```

```sh
cargo test --workspace                  # 89 test, nessuna chiamata ai modelli
cargo test -p magi-router               # un crate da solo
cargo clippy --workspace --all-targets
```

L'architettura (strati, flussi, punti di estensione, test) è in
[docs/ARCHITETTURA.md](docs/ARCHITETTURA.md); il piano di sviluppo in [docs/PIANO.md](docs/PIANO.md).
