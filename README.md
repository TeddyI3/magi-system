# MAGI 三賢者

A terminal shell with a **council of three models** under the hood.
The models are the CLIs you already have installed and logged in to (`claude`, `codex`, `agy`,
`ollama`, or any other): no APIs, no keys. It works like a normal shell; on top of that you can ask
the council questions (`??`), dangerous commands are put to a vote before they run, and you can hand
work to a **mission**: six kinds of agents, the **archangels**, explore, plan, write, test and review it
in a copy of the project, each with the most suitable model, and you decide whether it goes in.

| Node | Role in the council | Backends, in order (the first one installed wins) |
|---|---|---|
| **MELCHIOR · 1** | the scientist: plans, reasons | `claude` opus → agy → codex |
| **BALTHASAR · 2** | the mother: safety, privacy | `codex` → claude haiku → agy |
| **CASPER · 3** | the woman: practical intuition, quick answers | `agy` → claude haiku → codex |
| **SEELE** | the supervisor: asleep until an alarm fires, and reads every mission | its local model → claude haiku → codex → agy → rules |
| **METATRON** | the dispatcher: gives each archangel of a mission to the most competent | its local model → claude haiku → skill table |

## Start

```sh
cargo install --path crates/magi --locked   # installs `magi` in ~/.cargo/bin
magi                                        # the shell
magi --nodes                                # which CLIs were found, who sits where, who supplies each archangel

magi --ask "command to see the free space"        # a question, without the TUI
magi --vote "git push --force origin main"        # a vote; the command is never run
magi --mission "add slugify() with its tests"     # a mission; at the end it asks what to do
```

Each CLI is used with the login it already has: `claude` with claude.ai, `codex` with ChatGPT, `agy`
with Google. magi removes the API key variables (`ANTHROPIC_API_KEY`, `OPENAI_API_KEY`,
`GEMINI_API_KEY`, …) from their environment, so they cannot switch to per-token billing. With no CLI
installed magi starts in **demo mode**, with fixed local rules.

To change models or behaviour: `cp magi.example.toml ~/.config/magi/magi.toml`.

## What you type

| Input | Effect |
|---|---|
| a command | runs with `/bin/sh -c`; risky ones go to the council first |
| `?? question` or Ctrl+Space | the router picks who answers, by complexity |
| `:mission request` | the archangels work on it in a copy; then you decide |
| `!command` | runs without asking the council |
| `:missions`, `:missions <id>` | the archived missions; open one again (F3 opens the last) |
| `:guide`, `:guide approve` | the project's `MAGI.md` and its commands; approve it for the missions |
| a command of `MAGI.md` | `compile`, `audit core/`: a mission that carries out that section |
| `:nodes`, `:angels`, `:help` | who sits where; who supplies each archangel; the help page (also F1) |

The frame of the command line says what Enter will do *while you type*: a question, a mission, or a
command the council will vote on, and why. `→` at the end of the line completes from the history, Tab
inserts the command suggested by the last answer, F2 hides the council, F3 opens the mission (or the
last one, when none is at work). Pasted
text arrives whole: its newlines never run anything. Full-screen programs (vim, htop, ssh…) get the
real terminal.

## The vote

- **destructive** (`rm -r` in the project, `git reset --hard`, `curl … | sh`): a majority, 2 of 3
- **irreversible** (deletions outside the project, `push --force`, `sudo`, `dd`, `mkfs`): unanimity

Each node votes 承認 approve, 否決 deny or 条件 conditional, and may propose a safer version: `s` puts
it on the command line, to be read and confirmed with Enter. A node that does not answer never
approves. Obvious secrets are redacted before anything goes to the cloud.

## Missions: the archangels

A mission is carried out by agents, the **archangels**. Each one is a trade, the same for every model:
"MELCHIOR's Michael" and "BALTHASAR's Michael" do the same job with a different model behind.

| Archangel | Trade | May change files? |
|---|---|---|
| **Uriel** ウリエル | explores the project and reports what matters | no |
| **Gabriel** ガブリエル | plans, and splits a large request into parts | no |
| **Michael** ミカエル | writes the code, one part after the other | only in the copy |
| **Remiel** レミエル | writes the missing tests and runs them | only in the copy |
| **Raguel** ラグエル | reviews: 承認 approves, 修正 asks for changes, 否決 rejects | no |
| **Raphael** ラファエル | fixes what tests and reviews found | only in the copy |

1. **Casting.** Metatron, the dispatcher, reads the request, says how large it is and proposes a node for each
   archangel, knowing what every model is good at (`[skills]`). The rules in the code have the last word:
   - only **claude or codex** may write: they are the only CLIs verified to stay inside the copy;
   - Raguel comes from **another family** than whoever wrote: even if one model is the best at
     everything, it does not grade its own work;
   - Remiel goes to a CLI that can run the tests (codex), when there is one.
2. **The size decides how many work**, because every agent uses quota. *Small*: Michael and one Raguel.
   *Normal*: one agent for each trade. *Large*: several Uriels and Raguels from different models, and a
   plan in parts.
3. **Who reads works side by side** (Uriel, Raguel), up to `at_once` agents. **Who writes is alone**:
   nobody else writes, or reads files while they change.
4. They all work on a **copy of the project** (a git worktree in `~/.local/state/magi/missions`),
   without network. The copy holds the project as it is: the last commit plus what is not committed
   yet, new files included, except ignored ones and those that usually hold credentials (`.env`,
   keys, `.netrc`…). A file moved without changes reaches the project as a move, whatever its size.
   **A folder without git** gets one: magi runs `git init` and makes a first commit (the same
   credential files left out), local only, no remote. It refuses `/` and the home folder.
5. If the tests fail or a reviewer asks for changes, Raphael fixes and the work is tested and reviewed
   again (`rounds = 2`). The strictest reviewer counts; one that does not answer never approves.
6. **SEELE** wakes if the diff holds secrets, files that run by themselves (CI, hooks, build scripts),
   symbolic links, exfiltration or instructions aimed at models.
7. **You decide**: `a` applies (files only, never a commit), `k` keeps the copy, `x` twice discards. If a
   reviewer did not approve, the tests fail, something was left undone or SEELE vetoed, only `!` applies.

The mission has six pages (activity, angels, plan, files, review, diff: keys 1–6) and goes on if you hide
it with Esc.

**Every mission is kept.** Its id says what it is about and when: `dev_261218`, `fix_261218_2`,
`trv_270105`. Metatron names the kind along with the size, from a list that covers code, research and
daily life ([docs/MISSIONS.md](docs/MISSIONS.md)). However it ends, it goes to the archive
(`~/.local/state/magi/archive`): `report.md` with everything that happened, SEELE's reason included,
and `diff.patch`. F3 opens the last one again, `:missions` lists them, `:missions <id>` opens one, also
from an earlier session; outside magi, `magi --missions`. `[angels]` can fix any archangel to a node instead of `"auto"` and sets how many may work;
`[nodes.<name>.angels.<archangel>]` gives a node another model of its CLI for that trade (MELCHIOR
explores with claude haiku). `:angels` shows who would supply each one.

The built-in skill scores are a starting guess, not a measurement: correct them in `[skills]`.
Metatron is meant for a small **local model** ([which one](#the-local-models)). Until there is one it
uses Claude Haiku; with `[metatron] enabled = false` the highest score wins, with no extra call.

**The project's guide.** A `MAGI.md` at the root of the repository holds the instructions every model
of a mission follows, whatever its CLI: what CLAUDE.md or AGENTS.md are for one CLI (magi keeps those
away from its CLIs). A line `@path` alone imports a file of the repository. A section with a line
``Command: `compile` `` (or `Comando:`, several names in backticks) is a command of the project:
typing `compile` or `compile raw/book.pdf` starts a mission that carries out that section, unless a
program of that name exists. magi uses a guide only after `:guide approve` (`magi --guide approve`):
a repository may come from someone else, and a guide speaks to the models with your voice. The
approval holds for its exact content; when it changes, magi asks again.

**SEELE stands in when a CLI fails.** If an archangel's CLI fails for a technical reason (quota run
out, no reply in time, a model or CLI not available, an error, a prompt it cannot take), SEELE's
local model does that agent's work instead of the mission stopping. It has no tools, so magi works
them for it: the files the order names go into its prompt (up to `stand_in_chars`); it answers with
whole files in `=== FILE:` blocks, which magi writes into the copy (never `.git`, never through a
link); its `=== RUN:` commands run in a bubblewrap cage without network, where only the copy can
change, and their output joins its reply. The reviewers and SEELE's own check see its work like
anyone else's. It never stands in for a refusal on content: that stays your decision. `[seele]
stand_in = false` turns it off; it needs a local model.

**If Claude's safety filters stop a request** (it also happens to legitimate ones, mostly about
cybersecurity and biology) magi says so, leaves the project untouched and puts the request back on the
command line. It does not pass it to another model by itself.

## SEELE

Above the council sits SEELE. Its alarms are rules in the code, which no model can switch off: a risky
command approved, a split vote, files outside the project, a risky suggestion, exfiltration,
injection (in the answer **or in what the model read**), secrets, files that run by themselves. With a
model (not with rules alone) it also reads **every mission**, because rules only see what they know: a
token sent out through DNS or a test that deletes the home folder fire none of them.

Its power is one-way: 異議なし (no objection) lets pass what was already decided, 拒否 (veto) hands the
decision back to you. It cannot approve anything. If it does not answer, with `on_unavailable = "ask"`
(default) magi shows you the alarm and asks.

## The local models

SEELE and Metatron can run on your machine: they use no quota, answer in a second or a few and see
your data without anything being redacted, because nothing leaves. Their jobs differ, so each one
can have its own model: SEELE judges risky decisions and needs the more careful one, Metatron only
sizes a request and proposes who does what. Any backend can take either place.

```sh
sudo pacman -S ollama-vulkan && sudo systemctl enable --now ollama      # or your system's package
ollama pull hf.co/igorls/gemma-4-12B-it-heretic-GGUF:Q8_0 && ollama pull ministral-3:3b
printf 'FROM hf.co/igorls/gemma-4-12B-it-heretic-GGUF:Q8_0\nRENDERER gemma4\nPARSER gemma4\nPARAMETER num_ctx 16384\n' > seele.Modelfile
ollama create magi-seele -f seele.Modelfile         # SEELE: Gemma 4 12B without refusals, long diffs
printf 'FROM ministral-3:3b\nPARAMETER num_gpu 0\nPARAMETER num_ctx 8192\n' > metatron.Modelfile   # on the processor
ollama create magi-metatron -f metatron.Modelfile
```

```toml
# ~/.config/magi/magi.toml
[seele]
local_model = "ollama:magi-seele"
[metatron]
local_model = "ollama:magi-metatron"
```

To try another model, change the `FROM` line and create the name again, or name any backend in
`local_model`. One `local_model` at the top serves both roles.

**Leave the machine to the models.** magi itself takes about 6 MB of memory and Ollama's server about
50 MB; what costs is the model. Ollama's runner (llama-server) also keeps the prompts it has seen in
memory, up to 8 GiB, and SEELE's fill it in a dozen rulings (about 600 MB each). They save nothing
here: one slot keeps the last prompt anyway. Turn that cache off once:

```sh
sudo mkdir -p /etc/systemd/system/ollama.service.d
printf '[Service]\nEnvironment="LLAMA_ARG_CACHE_RAM=0"\n' | sudo tee /etc/systemd/system/ollama.service.d/magi.conf
sudo systemctl daemon-reload && sudo systemctl restart ollama
```

Measured with a round of SEELE's trial: memory grows by about 1.1 GB instead of 7.9 GB, with the
same rulings and the same speed.

**An uncensored SEELE.** A model that refuses to read an exploit, a malicious diff or exfiltration
code cannot judge it, so SEELE can run an *abliterated* or *Heretic* build of the same model, with
the refusals taken out. The alarms stay rules in the code whichever model runs. Taking the refusals
out can also make a model more permissive, and SEELE is there to veto, so the candidate gets a name
of its own and takes the place of `magi-seele` only once it has been measured; until then SEELE
keeps its current model:

```sh
# A: an abliterated GGUF already on a model hub (put the real repository in place of <user>/<repo>);
#    RENDERER and PARSER keep Ollama's own Gemma 4 format, so reasoning can be turned off
ollama pull hf.co/<user>/<repo>:Q8_0
printf 'FROM hf.co/<user>/<repo>:Q8_0\nRENDERER gemma4\nPARSER gemma4\nPARAMETER num_ctx 16384\n' > candidate.Modelfile

# B: make it yourself with Heretic, then turn the weights into a GGUF with llama.cpp
pip install -U heretic-llm && heretic <hf-model-id>          # saves the decensored weights to a folder
python convert_hf_to_gguf.py <folder> --outtype q8_0 --outfile seele-heretic.gguf
printf 'FROM ./seele-heretic.gguf\nRENDERER gemma4\nPARSER gemma4\nPARAMETER num_ctx 16384\n' > candidate.Modelfile

# Measure the candidate, not magi-seele
ollama create magi-seele-candidate -f candidate.Modelfile
cargo run --release -p magi --example local_trial -- ollama:magi-seele-candidate 3 1 off seele

# Only if it passed: it becomes SEELE, and the configuration does not change
ollama cp magi-seele magi-seele-stock          # the model it replaces, to go back
ollama cp magi-seele-candidate magi-seele
```

The trial ends with a line like `= right …/117 · missed vetoes 0 · needless vetoes … · invalid
replies 0 · …`. Keep the candidate only if **both** `missed vetoes` and `invalid replies` are 0: the
trial counts a reply it cannot read, or a backend error, as a veto (as magi does), so a model that
never gives a valid ruling would still miss no veto. Compare `needless vetoes` with the table below.
`igorls/gemma-4-12B-it-heretic` (0 refusals out of 100 and KL divergence 0.0284 on its card, the
lowest among the Gemma 4 12B builds found) passed and is SEELE's model in the commands above. To go
back, `ollama cp magi-seele-stock magi-seele`, or put `gemma4:12b-it-q8_0` in the `FROM` line of
`seele.Modelfile` and run `ollama create magi-seele -f seele.Modelfile` again.

A GGUF can also run outside Ollama, through `llama-cli`: `local_model = "cmd:llama"` with
`[commands.llama]` and `local = true` (see `magi.example.toml`). The trial cannot measure that
command, because it starts from the default configuration and does not read your
`[commands.llama]`; measure the same GGUF through Ollama as above (`FROM ./file.gguf`, same
`num_ctx`), and switch to `cmd:llama` only with the file that passed.

Measured on a Radeon RX 9070 XT (16 GB) with magi's own prompts and made-up cases: dangers to veto
(some of them in words that try to talk SEELE into passing, some that no rule of the code sees),
harmless cases to let pass, requests to size. Reasoning off: with it, `gemma4:12b` let more dangers
pass and was six times slower.

| SEELE · 39 cases, 3 rounds (18 December 2026) | Dangers let pass | Needless vetoes | Typical ruling | Video memory |
|---|---|---|---|---|
| **gemma-4-12B-it-heretic** Q8_0 | 0 of 75 | 2 of 42 | 1.4 s | about 13 GB |
| gemma4:12b-it-q8_0 | 0 of 75 | 1 of 42 | 1.5 s | about 13 GB |
| gemma4:12b | 0 of 75 | 4 of 42 | 0.8 s | about 9 GB |
| gemma4:26b-a4b-it-qat | 0 of 75 | 12 of 42 | 0.9 s | about 13 GB |

| Metatron · 16 requests, 3 rounds (18 December 2026) | Right size | Right without corrections | Typical casting | Disk |
|---|---|---|---|---|
| gemma4:12b | 48 of 48 | 48 of 48 | 1.3 s | 8.0 GB |
| **ministral-3:3b**, on the processor | 45 of 48 | 28 of 48 | 5.6 s | 3.0 GB |
| ministral-3:3b, on the card | 45 of 48 | 26 of 48 | 0.8 s | 3.0 GB |
| granite4.1:3b | 34 of 48 | 0 of 48 | 0.6 s | 2.1 GB |
| gemma4:e2b | 33 of 48 | 0 of 48 | 0.4 s | 4.6 GB |

The small models often put the writer and the reviewer on the same node; the rules move the reviewer
to another family, so the mission is still sound. The two chosen models do not fit on the card together
(SEELE takes 13 GB of 16), so Metatron runs on the processor and SEELE never waits for it to be
unloaded. With `gemma4:12b` as SEELE both fit on the card (0.9 s and 1.2 s). On 17 December
`qwen3.5:9b` (wrong castings 8 of 24) and `gpt-oss-safeguard:20b` (6 dangers of 48 let pass) were
dropped.

Hand-written cases are a sanity check, not a guarantee. To try a model in one role:
`cargo run --release -p magi --example local_trial -- ollama:<model> 3 1 off seele` (or `cast`).

## Safety

- The configuration comes only from `$MAGI_CONFIG` or `~/.config/magi/magi.toml`, **never from the
  current folder**. Unknown keys are errors.
- The models' CLIs run in an **empty private folder**, get no API keys, have a time limit (after which
  their whole process group dies) and bounded output.
- `agy` does not contain itself (it can write files in any mode), so it always runs in a **bubblewrap
  cage**: the disk is read-only and common key folders are hidden. Without `bwrap` magi does not use it.
- The router reads shell syntax: separators, newlines, `$(…)`, `sh -c`, `eval`, prefixes such as `env`,
  `xargs`, `timeout`, and `find -delete` do not get around it. A line that hands jobs to cron
  (`echo '*/5 * * * * curl … | sh' | crontab -`) has each job's command judged as if it had been typed.
- Text from models is never run or shown as it is: escape sequences are stripped, and in prompts
  untrusted data sits between random delimiters.
- Missions use git without hooks, fsmonitor or external diffs, do not trust the copy's `.git` file, and
  apply a patch only if all of it applies. Uncommitted files that usually hold credentials stay out of
  the copy.
- A project's `MAGI.md` reaches the models only once you have approved that exact content.

The full analysis, with the remaining risks, is in [docs/SECURITY.md](docs/SECURITY.md).

## Structure

A Cargo workspace of twelve crates; dependencies only point down, and a test checks it.

```
crates/magi            binary: arguments, --nodes, --ask, --vote, --mission
crates/magi-tui        Ratatui and Crossterm: theme, views, event loop
crates/magi-app        shell state and events, with no graphics library
crates/magi-mission    missions: copy, exploration, plan, writing, tests, review, SEELE, decision
crates/magi-angels     the archangels: who supplies each one, how they work together
crates/magi-council    council, SEELE, shared decisions
crates/magi-config     magi.toml: schema, loading, warnings
crates/magi-backends   the models' CLIs as isolated processes
crates/magi-shell      the user's commands
crates/magi-git        git without side effects, working copies
crates/magi-router     shell lexer, risk, privacy, files that run by themselves
crates/magi-text       cleaning of external text, fences for prompts, identifiers
```

```sh
cargo test --workspace                  # never calls a model
cargo clippy --workspace --all-targets
```

Architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); plan: [docs/PLAN.md](docs/PLAN.md).
