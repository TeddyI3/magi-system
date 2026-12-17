# MAGI — piano d'azione

Stato al 16 dicembre 2026: mockup della TUI (4 schermate) e prototipo funzionante in Rust.

## Visione

Una shell che si usa come zsh o fish, ma che ha sotto la scocca un **consiglio** di
modelli, raggiunti tramite le **CLI installate** (claude, codex, agy, ollama…), mai
tramite API: si usano gli accessi e gli abbonamenti che l'utente ha già. Ogni nodo ha un carattere e un
compito. Il consiglio risponde alle domande, sorveglia i comandi pericolosi e, in
seguito, porta avanti **missioni** composte da più passi. Sopra il consiglio c'è
**SEELE**, un modello locale che dorme e si sveglia solo quando scatta un allarme di
sicurezza: può fermare una decisione, mai approvarla. Il ragionamento va ai modelli
di punta, il controllo resta sulla macchina, i dati sensibili non la lasciano mai.

Principi:

1. **Prima di tutto una shell.** Se i modelli sono spenti, magi resta una buona shell.
2. **Il locale vigila.** Il cloud ragiona; il modello locale
   sorveglia, vede i dati senza censure e risponde quando qualcosa non deve uscire.
3. **Il consiglio consiglia, l'utente decide.** Nessun comando suggerito parte da solo;
   un nodo che non risponde non approva mai.
4. **Tutto è spiegabile.** Ogni scelta del router e ogni voto ha una motivazione leggibile.

## Fase 0 — Fondamenta ✅ (fatta)

- [x] Mockup: shell a riposo, deliberazione, missione, nodi e routing
- [x] TUI Ratatui: intestazione, scrollback, pannello con i tre esagoni, registro del router
- [x] Esecuzione dei comandi con cattura dell'output, `cd`/`export`/`clear`, Ctrl+C sul gruppo di processi
- [x] Programmi interattivi (vim, htop, ssh…) col terminale reale
- [x] Router: `??` domande, `!` scavalca il consiglio, classificazione del rischio (2/3 o unanimità)
- [x] Deliberazione parallela a tre nodi, modale con versione sicura, prevaricazione esplicita
- [x] Backend CLI: `claude -p`, `codex exec`, `agy -p`, `ollama run`, comandi personalizzati, mock — tutti in sola lettura, con output JSON vincolato da schema dove la CLI lo supporta
- [x] Verificato con le CLI vere: deliberazione a tre famiglie (Claude, GPT, Gemini) in ~12 s, domanda con suggerimento inserito da Tab
- [x] `magi --ask` e `magi --vote` per usare il consiglio senza TUI (script, hook di git)
- [x] Oscuramento dei segreti prima del cloud; conteggio delle chiamate e quota locale
- [x] **SEELE**, il supervisore: 7 allarmi deterministici (approvazione a rischio, voto diviso,
  fuori dal progetto, suggerimento rischioso, esfiltrazione, iniezione anche nel testo letto,
  segreti), giudizio a senso unico (passa o veto), veto se non risponde, suggerimenti trattenuti
  finché non giudica. Modello locale se c'è, altrimenti Claude Haiku, altrimenti regole fisse
- [x] Workspace di 9 crate (`docs/ARCHITETTURA.md`): strati verificati da un test d'architettura,
  app indipendente dalla libreria grafica (provata con tasti simulati), `engine` condiviso fra TUI
  e CLI, un file per CLI, lexer della shell (89 test)
- [x] Analisi di sicurezza (`docs/SICUREZZA.md`): 15 problemi corretti, fra cui configurazione
  dalla cartella corrente, CLI isolate dal progetto, router non più aggirabile, testo dei modelli
  ripulito e recintato, file temporanei privati
- [x] Verificato con le CLI vere: `rm -rf ./dist` approvato 2/3 → SEELE (Haiku) esamina in ~4 s e
  lascia passare; iniezione in un file letto → suggerimento trattenuto e poi rilasciato; SEELE
  guasto → veto e decisione all'utente, nessuna esecuzione

## Fase 1 — Una shell vera (2–3 settimane)

La decisione architetturale più importante va presa qui:

| Opzione | Pro | Contro |
|---|---|---|
| **A. magi avvolge la shell esistente** (zsh/fish in un PTY, marcatori OSC 133 per delimitare i comandi) | compatibilità totale da subito: alias, funzioni, `.zshrc`, job control | bisogna gestire un terminale virtuale (crate `vt100`) e l'editor di riga |
| B. magi è una shell nuova (parser proprio) | controllo totale, niente dipendenze | anni di lavoro per arrivare a una compatibilità decente |

**Consiglio: A.** magi possiede l'editor di riga e il pannello del consiglio;
l'esecuzione resta alla shell reale.

- [ ] PTY con `portable-pty` e rendering con `vt100`: colori, barre di avanzamento, programmi interattivi *dentro* un riquadro della TUI
- [ ] Integrazione OSC 133 per zsh/fish: inizio e fine comando, codice d'uscita, cwd
- [ ] Storia persistente (`~/.local/share/magi/history`) con ricerca Ctrl+R
- [ ] Completamento: percorsi, comandi da `$PATH`, poi suggerimenti di CASPER in grigio (stile fish)
- [ ] Rilevamento del linguaggio naturale: se il primo token non è un comando e la riga "sembra" una frase, proporre `??`
- [ ] Ricarica a caldo di `magi.toml`
- [ ] Modalità senza colori ed esagoni ASCII per terminali limitati

## Fase 2 — Il cervello (3–4 settimane)

- [ ] Streaming delle risposte nella scrollback (`claude --output-format stream-json`, `agy --output-format stream-json`, `codex exec --json`)
- [ ] Sessioni persistenti invece di un processo per richiesta: `agy acp` parla Agent Client Protocol; valutare lo stesso per le altre CLI (meno avvio, contesto conservato fra domande)
- [ ] Agenti con strumenti: `read_file`, `grep`, `run_in_sandbox`, `apply_patch`, delegati alle CLI nelle loro sandbox (codex, agy e claude hanno già i loro strumenti)
- [x] **Missioni, prima versione** (`:missione`, F3, `magi --missione`): MELCHIOR scrive in una copia git del progetto, BALTHASAR rivede in sola lettura, fino a due giri di correzione, SEELE sul diff, decide l'utente (applica senza commit, diff, tieni, scarta). Fatto il 17 dicembre 2026, provato con le CLI vere
- [x] Ruoli per competenza: lo smistatore (modello locale quando ci sarà, oggi Claude Haiku) sceglie progettista, scrittore e supervisore; piano prima di scrivere; `[skills]` modificabili. Fatto il 17 dicembre 2026
- [x] Applicazione in inglese e TUI riscritta (viste a tutta area, diff navigabile, a capo per parole)
- [ ] Registro degli esiti delle missioni (chi ha scritto, verdetto, applicata o scartata) per correggere `[skills]` con dati veri invece che con stime
- [ ] Scegliere il modello locale: provare 2–3 candidati da 16 GB sulle stesse richieste e misurare JSON valido, ruoli sensati e latenza
- [ ] Letture parallele di CASPER, più missioni insieme
- [ ] Contesto di progetto: indice del repository e memoria vettoriale locale (embedding via Ollama)
- [ ] Client MCP per collegare strumenti esterni (GitHub, database, browser)
- [x] Missioni che *scrivono*: solo in un worktree fuori dal progetto, con `claude -p --restricted` (verificato: niente letture né scritture fuori) o `codex --sandbox workspace-write` senza `/tmp`; agy escluso perché in accept-edits scrive anche fuori
- [ ] Scrittore che prova il proprio codice anche con claude: Bash solo dentro una sandbox (bubblewrap, già installato) senza rete, confinata alla copia

## Fase 3 — Un consiglio vero (2–3 settimane)

- [x] Revisione incrociata dei diff: il revisore è di serie di un'altra famiglia (claude scrive, codex rivede); se la configurazione li rende uguali, magi lo dice
- [ ] Regole di routing in `magi.toml` (la tabella della schermata «Nodi» diventa configurazione)
- [ ] Prova a secco nella sandbox (bubblewrap o podman) prima dell'esecuzione reale dei comandi distruttivi
- [ ] Analisi del rischio con un parser completo (tree-sitter-bash) al posto del lexer interno: alias, funzioni, heredoc
- [ ] Registro di audit append-only (`~/.local/state/magi/audit.jsonl`): voti, giudizi di SEELE, prevaricazioni
- [ ] SEELE con un modello locale: precaricamento all'avvio, `OLLAMA_KEEP_ALIVE`, misura di falsi veti e veti mancati
- [ ] SEELE anche sull'output dei comandi (non solo sulle risposte): log o pagine web scaricate con istruzioni nascoste
- [ ] Taratura della fiducia: confronto fra voti passati ed esiti reali

## Fase 4 — Scalabilità (4+ settimane)

- [ ] Demone `magid` + client TUI: più sessioni, missioni che continuano a terminale chiuso
- [ ] Nodi a numero variabile: 3 di default, N dispari per i consigli allargati
- [ ] Nodi remoti: un altro PC con GPU come backend Ollama, scoperto in LAN
- [ ] Scheduler della GPU: un modello grande residente, gli altri caricati a richiesta (16 GB di VRAM non bastano per qwen3:14b e gemma3:12b insieme)
- [ ] Plugin: nodi e strumenti come processi esterni (JSON-RPC/MCP), senza ricompilare magi
- [ ] Preset per altre CLI (gemini, qwen-code, opencode, llama.cpp) oltre a `[commands.*]`

## Fase 5 — Rifinitura e rilascio

- [ ] Sequenza di avvio animata, temi (ambra, verde fosforo, monocromatico)
- [ ] Pacchetto AUR (CachyOS) e binari per altre distro
- [ ] Documentazione e video dimostrativo
- [ ] Test end-to-end della TUI in un terminale virtuale (lo stesso metodo usato per verificare il prototipo)

## Rischi e accorgimenti

- **Prompt injection dall'output dei comandi.** Un file o un log può contenere istruzioni.
  Per questo i modelli non eseguono mai nulla da soli: suggeriscono, e l'utente conferma
  con Tab + Invio. SEELE si sveglia se il testo letto dal modello contiene istruzioni
  rivolte ai modelli e trattiene il suggerimento. Le missioni con strumenti girano in sandbox.
- **Un supervisore più debole dei supervisionati.** Un modello da 14B ragiona peggio dei tre
  modelli di punta: per questo il suo potere è solo di fermare. Gli allarmi sono regole
  nel codice, così un testo malevolo non può convincere SEELE a non svegliarsi.
- **Quote degli abbonamenti.** Con le CLI non si paga a token ma si consumano quote: mostrare
  l'uso (`agy usage`) e passare ai nodi locali quando
  una quota si avvicina al limite.
- **Tempi di avvio.** Ogni chiamata avvia un processo (1–4 s per CLI): per questo le deliberazioni
  sono parallele e la Fase 2 punta a sessioni persistenti.
- **Effetti collaterali delle CLI.** agy salva una conversazione per chiamata (`agy conversations clean`);
  claude e codex sono avviati senza persistenza di sessione.
- **Latenza.** I completamenti devono restare sotto i 200 ms: modello piccolo dedicato e sempre residente.
- **Proprietà intellettuale.** Se pubblichi il progetto, tieni l'estetica *ispirata*: niente
  loghi, nomi di organizzazioni o grafiche originali della serie. Melchior, Balthasar e
  Casper sono i nomi tradizionali dei Re Magi e sono di pubblico dominio; **SEELE** e il
  monolite «SOUND ONLY» invece vengono dalla serie: vanno bene per uso personale, ma
  prima di pubblicare conviene rinominarli.
- **Hardware.** La RX 9070 XT (16 GB) regge bene un modello da 12–14B quantizzato a 4 bit;
  verifica il supporto di Ollama per la tua GPU (ROCm o Vulkan) prima della Fase 2.

## Prossimi tre passi concreti

1. Usare le missioni su lavori veri e misurare: bug trovati dal revisore, giri di correzione,
   tempo e quota, contro la stessa richiesta fatta a claude da solo.
2. Installare Ollama (`ollama-rocm`) e scaricare `qwen3:14b`: SEELE diventa locale da solo
   (è il primo nel suo ordine dei backend), vede i dati senza oscuramento e risponde lui
   alle domande che contengono segreti. Un solo modello: sta nei 16 GB.
3. Prendere la decisione A/B della Fase 1 e partire dal PTY.
