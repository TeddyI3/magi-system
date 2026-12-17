# MAGI 三賢者

A terminal shell with a **council of three models** under the hood.
The models are the CLIs you already have installed and logged in to (`claude`, `codex`, `agy`,
`ollama`, or any other): no APIs, no keys. It works like a normal shell; on top of that you can ask
the council questions (`??`), dangerous commands are put to a vote before they run, and you can hand
work to a **mission**: the best planner designs it, the best coder writes it in a copy of the
project, another one supervises, and you decide whether it goes in.

| Node | Role in the council | Backends, in order (the first one installed wins) |
|---|---|---|
| **MELCHIOR · 1** | the scientist: plans, reasons | `claude` opus → agy → codex |
| **BALTHASAR · 2** | the mother: safety, privacy | `codex` → claude haiku → agy |
| **CASPER · 3** | the woman: practical intuition, quick answers | `agy` → claude haiku → codex |
| **SEELE** | the supervisor: asleep until an alarm fires | local model → claude haiku → codex → agy → rules |
| **Dispatcher** | gives each role of a mission to the most competent | local model → claude haiku → skill table |

## Start

```sh
cargo install --path crates/magi --locked   # installs `magi` in ~/.cargo/bin
magi                                        # the shell
magi --nodes                                # which CLIs were found, who sits where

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
| `:mission request` | planned, written in a copy, reviewed; then you decide |
| `!command` | runs without asking the council |
| `:nodes`, `:help` | who sits where; the help page (also F1) |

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

## Missions: the right model for each role

1. **Roles.** The dispatcher reads the request, knows what each model is good at (`[skills]`) and
   proposes a **planner**, a **writer** and a **reviewer**. The rules in the code have the last word:
   - only **claude or codex** may write: they are the only CLIs verified to stay inside the copy;
   - the reviewer comes from **another family** than the writer, so even if one model is the best at
     everything, it does not grade its own work;
   - a small, obvious change can skip the plan.
2. **Plan.** The planner reads a copy of the project (a git worktree at the last commit, in
   `~/.local/state/magi/missions`) and designs the solution: steps, files, risks.
3. **Write.** The writer works only in the copy, without network.
4. **Review.** The reviewer reads the diff: 承認 approves, 修正 asks for changes, 否決 rejects. If it
   asks for changes the writer fixes them (`rounds = 2`).
5. **SEELE** wakes if the diff holds secrets, files that run by themselves (CI, hooks, build scripts),
   symbolic links, exfiltration or instructions aimed at models.
6. **You decide**: `a` applies (files only, never a commit), `k` keeps the copy, `x` twice discards. If
   the reviewer did not approve or SEELE vetoed, only `!` applies.

The mission has five pages (activity, plan, files, review, diff: keys 1–5) and goes on if you hide it
with Esc. `[mission]` can fix any role to a node instead of `"auto"`.

The built-in skill scores are a starting guess, not a measurement: correct them in `[skills]`. The
dispatcher is meant for a **local model**: name it once, `local_model = "ollama:…"`, and both the
dispatcher and SEELE use it. Until then they use Claude Haiku; with `[dispatcher] enabled = false`
the highest score wins, with no extra call.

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

The full analysis, with the remaining risks, is in [docs/SICUREZZA.md](docs/SICUREZZA.md) (Italian).

## Structure

A Cargo workspace of eleven crates; dependencies only point down, and a test checks it.

```
crates/magi            binary: arguments, --nodes, --ask, --vote, --mission
crates/magi-tui        Ratatui and Crossterm: theme, views, event loop
crates/magi-app        shell state and events, with no graphics library
crates/magi-mission    missions: copy, plan, writing, review, SEELE, decision
crates/magi-council    council, casting (who does what), SEELE, shared decisions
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

Architecture: [docs/ARCHITETTURA.md](docs/ARCHITETTURA.md); plan: [docs/PIANO.md](docs/PIANO.md) (both in Italian).
