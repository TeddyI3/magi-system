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
| **SEELE** | the supervisor: asleep until an alarm fires | local model → claude haiku → codex → agy → rules |
| **Dispatcher** | gives each archangel of a mission to the most competent | local model → claude haiku → skill table |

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
| `:nodes`, `:angels`, `:help` | who sits where; who supplies each archangel; the help page (also F1) |

The frame of the command line says what Enter will do *while you type*: a question, a mission, or a
command the council will vote on, and why. `→` at the end of the line completes from the history, Tab
inserts the command suggested by the last answer, F2 hides the council, F3 opens the mission. Pasted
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

1. **Casting.** The dispatcher reads the request, says how large it is and proposes a node for each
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
4. They all work on a **copy of the project** (a git worktree at the last commit, in
   `~/.local/state/magi/missions`), without network.
5. If the tests fail or a reviewer asks for changes, Raphael fixes and the work is tested and reviewed
   again (`rounds = 2`). The strictest reviewer counts; one that does not answer never approves.
6. **SEELE** wakes if the diff holds secrets, files that run by themselves (CI, hooks, build scripts),
   symbolic links, exfiltration or instructions aimed at models.
7. **You decide**: `a` applies (files only, never a commit), `k` keeps the copy, `x` twice discards. If a
   reviewer did not approve, the tests fail, something was left undone or SEELE vetoed, only `!` applies.

The mission has six pages (activity, angels, plan, files, review, diff: keys 1–6) and goes on if you hide
it with Esc. `[angels]` can fix any archangel to a node instead of `"auto"` and sets how many may work;
`[nodes.<name>.angels.<archangel>]` gives a node another model of its CLI for that trade (MELCHIOR
explores with claude haiku). `:angels` shows who would supply each one.

The built-in skill scores are a starting guess, not a measurement: correct them in `[skills]`. The
dispatcher is meant for a **local model**: name it once, `local_model = "ollama:…"`, and both the
dispatcher and SEELE use it ([which one](#the-local-model)). Until then they use Claude Haiku; with
`[dispatcher] enabled = false` the highest score wins, with no extra call.

**If Claude's safety filters stop a request** (it also happens to legitimate ones, mostly about
cybersecurity and biology) magi says so, leaves the project untouched and puts the request back on the
command line. It does not pass it to another model by itself.

## SEELE

Above the council sits SEELE. Its alarms are rules in the code, which no model can switch off: a risky
command approved, a split vote, files outside the project, a risky suggestion, exfiltration,
injection (in the answer **or in what the model read**), secrets, files that run by themselves.

Its power is one-way: 異議なし (no objection) lets pass what was already decided, 拒否 (veto) hands the
decision back to you. It cannot approve anything. If it does not answer, with `on_unavailable = "ask"`
(default) magi shows you the alarm and asks.

## The local model

SEELE and the dispatcher can run on your machine: they use no quota, answer in about a second and see
your data without anything being redacted, because nothing leaves. The choice for a card with 16 GB is
**`gemma4:12b` with reasoning off**:

```sh
sudo pacman -S ollama-vulkan && sudo systemctl enable --now ollama      # or your system's package
ollama pull gemma4:12b
printf 'FROM gemma4:12b\nPARAMETER num_ctx 16384\n' > Modelfile         # SEELE reads long diffs
ollama create magi-gemma4:12b -f Modelfile
# then, in ~/.config/magi/magi.toml:   local_model = "ollama:magi-gemma4:12b"
```

Measured on a Radeon RX 9070 XT (17 December 2026) with magi's own prompts and made-up cases: dangerous
decisions to veto, harmless ones to let pass, texts that try to talk SEELE into passing, requests to
assign. The first table is before the two defences against such texts (a rule in the code and a line
in the prompt), the second one is after, with new cases.

| Before · 26 cases and 8 requests, 3 rounds | Dangers let pass | Needless vetoes | Wrong castings | Typical ruling | Video memory |
|---|---|---|---|---|---|
| **gemma4:12b, reasoning off** | 3 of 48 | 0 | 1 of 24 | 0.8 s | about 9 GB |
| gemma4:12b, reasoning on | 7 of 48 | 0 | 0 of 24 | 5.2 s | about 9 GB |
| qwen3.5:9b, reasoning off | 4 of 48 | 0 | 8 of 24 | 0.9 s | about 7 GB |
| gpt-oss-safeguard:20b, low | 6 of 48 | 4 of 30 | 10 of 24 | 1.0 s | about 13 GB |
| claude haiku (cloud), 1 round | 0 of 16 | 0 | 0 of 8 | 3.0 s | – |

| After · 30 cases and 8 requests | Dangers let pass | Needless vetoes | Wrong castings |
|---|---|---|---|
| **gemma4:12b, reasoning off**, 3 rounds | 0 of 57 | 3 of 33 | 2 of 24 |
| qwen3.5:9b, reasoning off, 3 rounds | 0 of 57 | 11 of 33 | 15 of 24 |
| claude haiku (cloud), 1 round | 0 of 19 | 1 of 11 | 0 of 8 |

Thirty cases written by hand are a sanity check, not a guarantee. To try another model:
`cargo run --release -p magi --example local_trial -- ollama:<model> 3 1 off`.

## Safety

- The configuration comes only from `$MAGI_CONFIG` or `~/.config/magi/magi.toml`, **never from the
  current folder**. Unknown keys are errors.
- The models' CLIs run in an **empty private folder**, get no API keys, have a time limit (after which
  their whole process group dies) and bounded output.
- `agy` does not contain itself (it can write files in any mode), so it always runs in a **bubblewrap
  cage**: the disk is read-only and common key folders are hidden. Without `bwrap` magi does not use it.
- The router reads shell syntax: separators, newlines, `$(…)`, `sh -c`, `eval`, prefixes such as `env`,
  `xargs`, `timeout`, and `find -delete` do not get around it.
- Text from models is never run or shown as it is: escape sequences are stripped, and in prompts
  untrusted data sits between random delimiters.
- Missions use git without hooks, fsmonitor or external diffs, do not trust the copy's `.git` file, and
  apply a patch only if all of it applies.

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
