# MAGI — action plan

Started on 16 December 2026 with the TUI mockups (4 screens) and a working Rust prototype.

## Vision

A shell used like zsh or fish, but with a **council** of models under the hood, reached through the
**installed CLIs** (claude, codex, agy, ollama…), never through APIs: it uses the logins and
subscriptions the user already has. Every node has a character and a job. The council answers
questions, watches over dangerous commands and carries out **missions** made of several steps, where
the most competent model takes each role. Above the council sits **SEELE**, meant for a local model,
which sleeps and wakes only when a security alarm fires: it can stop a decision, never approve it. The
reasoning goes to the frontier models, control stays on the machine, sensitive data never leaves it.

Principles:

1. **A shell first of all.** With the models off, magi is still a good shell.
2. **The local model keeps watch.** The cloud reasons; the local model supervises, sees the data
   unredacted and answers when something must not leave.
3. **The council advises, the user decides.** No suggested command runs by itself; a node that does not
   answer never approves.
4. **Everything can be explained.** Every choice of the router, of the dispatcher and every vote has a
   readable reason.

## Phase 0 — Foundations ✅ (done)

- [x] Mockups: shell at rest, vote, mission, nodes and routing
- [x] Ratatui TUI: header, transcript, panel with the three hexagons, router log
- [x] Running commands with captured output, `cd`/`export`/`clear`, Ctrl+C on the process group
- [x] Interactive programs (vim, htop, ssh…) with the real terminal
- [x] Router: `??` questions, `!` skips the council, risk classification (2/3 or unanimity)
- [x] Parallel vote of three nodes, safer version, explicit override
- [x] CLI backends: `claude -p`, `codex exec`, `agy -p`, `ollama run`, custom commands, mock; JSON output bound by a schema where the CLI supports it
- [x] Verified with the real CLIs: a vote by three families (Claude, GPT, Gemini) in about 12 s, a question with the suggestion inserted by Tab
- [x] `magi --ask` and `magi --vote` to use the council without the TUI (scripts, git hooks)
- [x] Secrets redacted before the cloud; count of the calls and local share
- [x] **SEELE**, the supervisor: deterministic alarms (risky approval, split vote, outside the project, risky suggestion, exfiltration, injection also in the text that was read, secrets), one-way ruling (pass or veto), veto if it does not answer, suggestions held until it has ruled. Local model if there is one, otherwise Claude Haiku, otherwise fixed rules
- [x] Cargo workspace ([ARCHITECTURE.md](ARCHITECTURE.md)): layers checked by an architecture test, app independent of the graphics library (tested with simulated keys), `engine` shared by TUI and CLI, one file per CLI, shell lexer
- [x] Security analysis ([SECURITY.md](SECURITY.md)): configuration never from the current folder, CLIs isolated from the project, router no longer easy to get around, models' text cleaned and fenced, private temporary files
- [x] Verified with the real CLIs: `rm -rf ./dist` approved 2/3 → SEELE (Haiku) examines it in about 4 s and lets it pass; injection in a file that was read → suggestion held, then released; SEELE broken → veto and the decision to the user, nothing executed

## Phase 1 — A real shell (2–3 weeks)

The most important architectural decision is taken here:

| Option | For | Against |
|---|---|---|
| **A. magi wraps the existing shell** (zsh/fish in a PTY, OSC 133 marks to delimit the commands) | full compatibility from the start: aliases, functions, `.zshrc`, job control | a virtual terminal (`vt100` crate) and the line editor must be handled |
| B. magi is a new shell (its own parser) | total control, no dependencies | years of work to reach decent compatibility |

**Advice: A.** magi owns the line editor and the council panel; execution stays with the real shell.

- [ ] PTY with `portable-pty` and rendering with `vt100`: colours, progress bars, interactive programs *inside* a pane of the TUI
- [ ] OSC 133 integration for zsh/fish: start and end of a command, exit code, cwd
- [ ] Persistent history (`~/.local/share/magi/history`) with Ctrl+R search
- [x] Completion from the session's history (fish style)
- [ ] Completion: paths, commands on `$PATH`, then suggestions from CASPER in grey
- [x] **One letter** for what you ask (`?`, `:m`, `:t`, `:a`, `:b`, `:d`), as in vim; the whole words still work. It takes the place of guessing from a sentence whether it is a question or work: what Enter does stays certain. 26 December 2026
- [x] **A helper**: a colon opens the list of the commands above the line, and each letter shortens it; `:h` for the whole page. 26 December 2026
- [x] **A manual**: `man magi` (`man/magi.1`). A test wants in it every option of `magi --help` and every command of the shell. 26 December 2026
- [ ] Hot reload of `magi.toml`
- [ ] Mode without colours and ASCII hexagons for limited terminals

## Phase 2 — The brain (3–4 weeks)

- [ ] Streaming of the answers in the transcript (`claude --output-format stream-json`, `agy --output-format stream-json`, `codex exec --json`)
- [ ] Persistent sessions instead of one process per request: `agy acp` speaks the Agent Client Protocol; consider the same for the other CLIs (less start-up, context kept between questions)
- [x] **Missions** (`:mission`, F3, `magi --mission`): written in a git copy of the project, reviewed read-only, up to two rounds of fixes, SEELE on the diff, the user decides (apply without a commit, keep, discard). 17 December 2026, tried with the real CLIs
- [x] Roles by competence: the dispatcher, now METATRON (a small local model, Claude Haiku without one), picks planner, writer and reviewer; a plan before the code; editable `[skills]`. 17 December 2026
- [x] **The archangels**: six trades (explore, plan, write, test, review, fix) supplied by any node, several agents at once for reading and one for writing, as many as the size of the request deserves. 17 December 2026
- [x] Application in English and TUI rewritten (full-page views, browsable diff, word wrapping)
- [x] **Every mission is kept**: ids by kind and date (`dev_261218`, 31 kinds for code, research and daily life, named by Metatron), an archive with `report.md` and `diff.patch`, F3 and `:missions` open any of them again, `magi --missions` outside. 18 December 2026
- [x] **The project's guide**: `MAGI.md` (with `@path` imports) read by every archangel once approved (`:guide approve`, bound to its SHA-256); its `Command:` sections are commands typed by name. The copy holds the project as it is (uncommitted and new files, credentials excluded); unchanged moves travel as renames. 18 December 2026, tried on a personal knowledge base
- [x] Missions without git: a local repository with a first commit (credentials left out, no remote, never `/` or the home folder). 20 December 2026
- [x] SEELE stands in when an archangel's CLI fails technically (quota, timeout, unavailable, error): it reads the named files, writes whole-file blocks, runs commands in a cage without network; never for a refusal on content. 20 December 2026, tried with a claude that fails
- [x] agy: a prompt over 96 KiB goes in a file inside its cage (`bwrap: Argument list too long`). 20 December 2026
- [ ] Use the archive to correct `[skills]` with real data instead of guesses (who wrote, verdict, applied or discarded)
- [x] The check against texts that dictate SEELE's ruling sees orders addressed to SEELE, not every text that names it next to "must pass"; in a diff only the added lines. 18 December 2026
- [x] Choose the local model: `gemma4:12b` with reasoning off, compared with `qwen3.5:9b`, `gpt-oss-safeguard:20b` and Claude Haiku on the same cases (`local_trial`, numbers in the README). 17 December 2026
- [x] Two local models, one per role, any backend in either place: SEELE on `gemma4:12b-it-q8_0`, Metatron on `ministral-3:3b` on the processor; SEELE reads every mission (S29). 18 December 2026
- [x] METATRON's **analysis of advantage**, for every activity: its model only reads the request (what for, how large, of which kind), the seats are computed from skills, strengths and what is left of the plans, and the table shows by how much each one wins (`:dispatch`, [SKILLS.md](SKILLS.md)). 22 December 2026
- [x] **Three uses**: to make (`:mission`), to test (`:test`), to audit (`:audit`, each finding checked by another model). A request can name an archived mission and start from what it found. 22 December 2026, tried with the real CLIs
- [x] **SEELE silent**: it speaks only if something is dangerous or goes wrong, whatever it is (`trouble`). 22 December 2026
- [x] **Fewer tokens between agents**: one fact a line (`wire`), only what the next one needs, tests and comparisons done by magi without a model; codex without its web tools on software; tokens shown per agent. 22 December 2026
- [x] magi runs the tests of a mission itself, in its cage, with the project's dependencies lent; old failures told apart from new ones. 22 December 2026
- [x] The text on screen alone, to select and copy (`:copy`, F4). 22 December 2026
- [x] The rewrite of 22 December tried with the real CLIs, the TUI included ([SECURITY.md](SECURITY.md), "Checks done"). The same request with the version before and this one, one run each: the text between agents from 2,646 to 1,670 tokens (−37%), the same six calls −11% in and −20% out, 220 → 178 s
- [x] Requests sorted by **unit**, as on Mother Base (R&D, Base Development, Medical, Combat, Intel, Audit, Support): one choice, from which use and kinds follow. Before, research on tools could be read as an audit (no file written) or as documentation (no web). 23 December 2026
- [x] **METATRON sets the effort**: it reads how hard a request is, apart from how large, and each archangel reasons as long as it deserves. 23 December 2026
- [x] Errands for git (commit, push, a new remote) recognised before a mission starts, with the commands for the user to run: 3 of the first 24 missions had failed on them. 23 December 2026
- [x] **magi improves itself** (`:base`): Base Development takes everything about magi; alone, it corrects one cause of what went wrong in its missions, with a test, and the user decides. Its own guards always wake SEELE. 23 December 2026
- [x] **A plan apart only for a large request**: whoever writes plans the rest too. The two seats usually went to the same model, so Claude handed a plan to Claude and read the same files twice (`[mission] plan` to have it always). 26 December 2026
- [x] **A note for whoever takes over** (`note`: Raphael, the Michael of the next part, the stand-in): where the files changed, what cannot be seen in the code, which lines to open first. magi writes the facts, whoever leaves the rest, in the reply it gives anyway, always in English, whatever language the request is in; the reviewers do not get it. 26 December 2026
- [x] SEELE without refusals: `igorls/gemma-4-12B-it-heretic` Q8_0, measured before it took the place (117 cases: 0 dangers let pass, 0 invalid replies); the old model stays as `magi-seele-stock`. 18 December 2026
- [x] Less memory around the models: llama-server's prompt cache (up to 8 GiB, filled by a dozen rulings) off with `LLAMA_ARG_CACHE_RAM=0`; same rulings, same speed. 18 December 2026
- [x] The router judges what a crontab line will run (S29): the jobs handed to `crontab` or written to cron's files are judged like typed commands. 18 December 2026
- [x] Parallel reading (the Uriels, the Raguels)
- [ ] Several missions at once
- [ ] Several Michaels at once, each in a copy of its own, for parts that do not touch the same files
- [x] **Memory between missions**: linked notes in Markdown, one fact each, in the project and for the user; missions propose them, the user takes them or leaves them out, whichever model comes next reads them. Words choose them, not vectors: no model and no index to keep. Tried with the real CLIs, on a small made-up project: a rule told once, with the first request, was followed in 8 later missions out of 8, and in 6 out of 8 without the notes (VAT rounded the usual way, once by claude and once by codex), at the same cost; a note that was no longer true was taken away; a trap found on the way became a note; none of the 12 later missions proposed a useless one. 28 December 2026
- [ ] Project context: an index of the repository
- [ ] MCP client to connect external tools (GitHub, databases, browser)
- [x] Missions that *write*: only in a worktree outside the project, with `claude -p --restricted` (verified: no reads or writes outside) or `codex --sandbox workspace-write` without `/tmp`; agy excluded because it writes outside too
- [x] A writer that tries its own code with claude too: a shell with the user's permissions, as `claude` has when the user starts it, in its automatic mode; none with `[security] cage`. 28 December 2026

## Phase 3 — A real council (2–3 weeks)

- [x] Cross-review of the diffs: the reviewer comes from another family than the writer whenever there is one; otherwise magi says so
- [ ] Routing rules in `magi.toml` (the table of the "Nodes" mockup becomes configuration)
- [ ] Dry run in the sandbox (bubblewrap or podman) before destructive commands are really run
- [ ] Risk analysis with a complete parser (tree-sitter-bash) instead of the internal lexer: aliases, functions, heredocs
- [ ] Append-only audit log (`~/.local/state/magi/audit.jsonl`): votes, SEELE's rulings, overrides
- [ ] SEELE with a local model: preloading at startup, `OLLAMA_KEEP_ALIVE`, measuring false vetoes and missed ones
- [ ] SEELE on the output of commands too (not only on answers): logs or downloaded web pages with hidden instructions
- [ ] Calibration of confidence: past votes compared with real outcomes

## Phase 4 — Scalability (4+ weeks)

- [ ] `magid` daemon + TUI client: several sessions, missions that go on with the terminal closed
- [ ] A variable number of nodes: 3 by default, an odd N for larger councils
- [ ] Remote nodes: another PC with a GPU as an Ollama backend, discovered on the LAN
- [ ] GPU scheduler: one large resident model, the others loaded on request (16 GB of VRAM do not hold two 12–14B models together)
- [ ] Plugins: nodes and tools as external processes (JSON-RPC/MCP), without recompiling magi
- [ ] Presets for other CLIs (gemini, qwen-code, opencode, llama.cpp) besides `[commands.*]`

## Phase 5 — Polish and release

- [ ] Animated start-up sequence, themes (amber, green phosphor, monochrome)
- [ ] AUR package (CachyOS) and binaries for other distributions
- [ ] Documentation and demo video
- [ ] End-to-end tests of the TUI in a virtual terminal (the method used so far by hand)

## Risks and precautions

- **Prompt injection from the output of commands.** A file or a log can contain instructions. That is
  why models never run anything by themselves: they suggest, and the user confirms with Tab + Enter.
  SEELE wakes if the text the model read contains instructions aimed at models, and holds the
  suggestion. Missions with tools run in a sandbox.
- **A supervisor weaker than the supervised.** A 14B model reasons worse than the three frontier ones:
  that is why its power is only to stop things. The alarms are rules in the code, so a malicious text
  cannot talk SEELE out of waking up.
- **Subscription quotas.** The CLIs are not paid per token but use up quotas: show the usage
  (`agy usage`) and switch to local nodes when a quota nears its limit.
- **Start-up times.** Every call starts a process (1–4 s per CLI): that is why votes are parallel, and
  Phase 2 aims at persistent sessions.
- **Side effects of the CLIs.** agy saves a conversation per call (`agy conversations clean`); claude
  and codex are started without session persistence.
- **Latency.** Completions must stay under 200 ms: a small dedicated model, always resident.
- **Intellectual property.** If the project is published, keep the look *inspired*: no logos,
  organisation names or original artwork from the series. Melchior, Balthasar and Casper are the
  traditional names of the Magi and are in the public domain; **SEELE** comes from the series: fine for
  personal use, better renamed before publishing.
- **Hardware.** The RX 9070 XT (16 GB) handles a 12–14B model quantised to 4 bits well; check Ollama's
  support for the GPU (ROCm or Vulkan).

## Next three concrete steps

1. Use missions on real work and measure: bugs found by the reviewer, rounds of fixes, time and quota,
   against the same request given to claude alone.
2. Live with the local SEELE for a while and note its needless vetoes: every real one is a new case for
   `local_trial`.
3. Take the A/B decision of Phase 1 and start from the PTY.
