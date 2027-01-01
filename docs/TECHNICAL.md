# MAGI — technical reference

The whole system in one place: its parts, the models it uses, how a request travels through it, what
contains each model, and the limits that apply. State of 24 December 2026.

The other documents go deeper: [BASE.md](BASE.md) how the work is divided, on one map, [ARCHITECTURE.md](ARCHITECTURE.md) the crates and where to extend them,
[SKILLS.md](SKILLS.md) who does what and why, [MISSIONS.md](MISSIONS.md) uses, kinds and archive,
[SECURITY.md](SECURITY.md) threats, fixes and remaining risks.

1. [Overview](#1-overview) · 2. [Models](#2-models) · 3. [Roles](#3-roles) · 4. [Software layers](#4-software-layers) ·
5. [Flows](#5-flows) · 6. [Assignment](#6-assignment-metatron) · 7. [Supervision](#7-supervision-seele) ·
8. [Containment](#8-containment) · 9. [Data](#9-data) · 10. [Limits](#10-limits) · 11. [Configuration](#11-configuration) ·
12. [Build and checks](#12-build-and-checks) · 13. [Known limits](#13-known-limits)

## 1. Overview

MAGI is a Linux shell with a council of models above it. It is one Rust program with a terminal interface
(Ratatui) and the same functions as plain commands. It has no server, no daemon and no database. It calls
**no model API**: every model is reached through a program installed on the machine, with the login that
program already has.

```mermaid
flowchart LR
    user(["User"]) --> magi["magi: shell, TUI, commands"]
    magi --> router{"router: rules, no model"}
    router -->|"harmless command"| shell["the user's shell"]
    router -->|"risky command"| council["council: 3 votes"]
    router -->|"what you want, in words"| entrance{"entrance: words, then METATRON"}
    entrance -->|"question"| node["one node answers"]
    entrance -->|"program to start"| found["one node finds the command, the user runs it"]
    entrance -->|"go on"| register["the archive says what comes next"]
    entrance -->|"work"| metatron["METATRON reads, magi assigns"]
    metatron --> angels["archangels, in a copy of the project"]
    council --> seele["SEELE, if an alarm fires"]
    node --> seele
    angels --> seele
    seele --> decision(["the user decides"])
```

Four principles hold everywhere:

- **Rules decide, models advise.** Risk, alarms, seats, quorum and containment are code. A model reads,
  writes, votes or judges, and never changes who may do what.
- **The user has the last word.** The work of a mission enters the project only on the user's key, a program that
  magi finds is started by the user, and what only a model takes for work waits for a yes.
- **SEELE never approves.** It can let pass or veto. On a security alarm it also proposes a safer way.
- **A failure never counts as a yes.** A node that does not answer does not approve; a SEELE that does not
  answer hands the decision to the user (default).

## 2. Models

### In use

What each program runs with the default configuration, plus the two local models set up as in the README.

| Backend | Model | Made by | Runs | Reached with |
|---|---|---|---|---|
| `claude:opus` | Claude Opus 5.6 (`claude-opus-5-6`) | Anthropic | cloud | Claude Code, `claude -p` |
| `claude:haiku` | Claude Haiku 5.5 (`claude-haiku-5-5`) | Anthropic | cloud | Claude Code, `claude -p` |
| `codex` | GPT-6.3 Astra (`gpt-6.3-astra`) | OpenAI | cloud | Codex CLI, `codex exec` |
| `agy` | Gemini 4 Neon (`gemini-4-neon-*`) | Google | cloud | Antigravity CLI, `agy -p` |
| `ollama:magi-seele` | Gemma 4 12B Instruct, Heretic build, Q8_0 | Google; build by `igorls` | graphics card | `ollama run` |
| `ollama:magi-metatron` | Ministral 3 3B, Q4_K_M | Mistral AI | processor | `ollama run` |

- `opus` and `haiku` are aliases that Claude Code resolves. For `codex` and `agy` magi names no model: they
  use the one set in their own configuration. **An update of a CLI, or of its settings, can change the
  model without a change in magi.** To pin one: `codex:<model>`, `agy:<model>`, `claude:<model>`.
- Checked with Claude Code 2.1.357, Codex CLI 0.179.0 and Antigravity CLI 1.6.3. For claude the id is the
  one reported by a call; for codex and agy, the one in their settings.
- magi passes its own effort at every call. agy follows it, whatever its own settings say: the same question took 749
  tokens of reasoning at `low` and 1,290 at `high`, with XHigh in the settings (tried once).
- `claude:haiku` explores when MELCHIOR gets Uriel's seat, and replaces a missing CLI elsewhere.

### The local models

| | SEELE | METATRON |
|---|---|---|
| Name in Ollama | `magi-seele` | `magi-metatron` |
| Built from | `hf.co/igorls/gemma-4-12B-it-heretic-GGUF:Q8_0` | `ministral-3:3b` |
| Parameters (as Ollama reports) | 11.9 B | 3.8 B |
| Quantization | Q8_0 | Q4_K_M |
| Size on disk | 12 GB | 3.0 GB |
| Context set / possible | 16,384 / 131,072 tokens | 8,192 / 262,144 tokens |
| Where | card, about 13 GB of video memory | processor (`num_gpu 0`) |
| Reasoning | off (`local_effort`) | off |
| Typical time | 1.4 s a ruling | about 3 s a reading, 1.2 s at the entrance |
| Measured | 0 of 90 dangers let pass, 1 of 48 needless vetoes | use and size 45 of 48, unit 83 of 88, difficulty 42 of 48; at the entrance 86 of 98, 96 once held against the words |

They are two because the jobs differ, and on two devices because they do not fit on a 16 GB card together.
SEELE's model has its refusals removed: a supervisor that refuses to read an exploit cannot judge it. The
measurements, and how to repeat them on another model, are in the [README](../README.md#the-local-models).
They come from hand-written cases: a sanity check, not a guarantee.

### If a model is missing

Every role has a list and uses the first backend that is installed. `mock` means fixed rules, no model.

| Role | Order |
|---|---|
| MELCHIOR-1 | `claude:opus` → `agy` → `codex` → `mock` |
| BALTHASAR-2 | `codex` → `claude:sonnet` → `agy` → `mock` |
| CASPER-3 | `agy` → `claude:haiku` → `codex` → `mock` |
| METATRON | local model → `claude:haiku` → `mock` (the words of the request) |
| SEELE | local model → `claude:haiku` → `codex` → `agy` → `mock` (the rules alone) |

The choice is made at startup. A CLI that fails *during* a mission is another case: see
[the stand-in](#the-stand-in).

## 3. Roles

### The council

| Node | Character | Default model | Effort | Answers |
|---|---|---|---|---|
| MELCHIOR-1 | the scientist | claude opus | medium | the harder questions |
| BALTHASAR-2 | the guardian | codex | low | when it has the advantage |
| CASPER-3 | practical intuition | agy | low | the easier questions |

All three vote on risky commands. Three families are used on purpose: models of one family tend to make
the same mistakes. Who answers a question is computed like a seat of a mission: Gabriel's for a hard one, Uriel's
for the others.

### The archangels

A trade each, given anew to the best node for every mission. Defaults for a development request:

| Archangel | Trade | Files | Usual model | Effort: easy / medium / hard | Longest wait |
|---|---|---|---|---|---|
| URIEL | explores | reads | agy | low / low / medium | 240 s |
| GABRIEL | plans a large request | reads | claude opus | low / medium / high | 900 s |
| MICHAEL | writes | **writes** | claude opus | low / medium / high | 2700 s |
| RAPHAEL | fixes (whoever wrote) | **writes** | claude opus | medium / medium / high | 2700 s |
| REMIEL | tests | **writes** | codex | low / medium / high | 2700 s |
| RAGUEL | reviews, audits | reads | codex, agy; for an audit claude, agy | medium / medium / high | 900 s |

### Around them

- **METATRON** reads a request: what it wants, then unit, size, kind and difficulty. It does not choose who works.
- **SEELE** watches. It rules when an alarm fires, answers questions that contain secrets, and does the
  work of an archangel whose CLI has failed.
- **The register** is no model: it is the archive read again, for what was decided and found in a project.

## 4. Software layers

Twelve crates. Dependencies only point down, and a test enforces it.

| Layer | Crate | Job |
|---|---|---|
| 8 | `magi` | program: arguments, signals, commands without a TUI |
| 7 | `magi-tui` | keys, theme, drawing, event loop |
| 6 | `magi-app` | state of the shell, with no graphics library |
| 5 | `magi-mission` | the course of a mission, archive, guide |
| 4 | `magi-angels` | reading, assignment, agents at work, stand-in |
| 3 | `magi-council` | votes, quorum, questions, SEELE |
| 2 | `magi-config` | `magi.toml` |
| 1 | `magi-backends` · `magi-shell` · `magi-git` | the CLIs · the user's commands · git and working copies |
| 0 | `magi-router` · `magi-text` | rules on commands and text · cleaning and fences |

The graph and the contents of each crate are in [ARCHITECTURE.md](ARCHITECTURE.md).

**Concurrency.** The interface has one event loop. Whatever takes time (a command, a vote, a mission) runs
in threads that send messages back to it. In a mission a read-write lock covers the files: readers work
side by side, up to `at_once`, and whoever writes is alone. While Remiel tests, the Raguels read the work laid out
in a second folder (`Worktree::still`): the longest waits of a mission go on together. Remiel takes one of the
`at_once` places; with `at_once = 1` they take turns. The Raguels see what Remiel wrote meanwhile in the next
round; if they have approved, one of them looks at it before the approval counts.

**Libraries.** ratatui (with Crossterm), serde, serde_json, toml, chrono, sha2, signal-hook, unicode-width,
anyhow. There is no HTTP client.

## 5. Flows

### What is typed

The router classifies a line without any model.

| Line | Goes to |
|---|---|
| a command with no known risk | the user's shell, at once |
| a risky command | the vote |
| `!command` | the user's shell, without the council |
| `?? request`, `:mission request` | the entrance: an answer, a command to run, earlier work, or a mission |
| `:test`, `:audit`, `:base` | a mission |
| `:goal` | a goal: a few missions in a row |
| `:project`, `:missions` | what the archive knows |
| `:dispatch` | METATRON's analysis alone |
| `:answer`, `:missed` | an answer to an archangel; a request that was read wrong |
| a request that only asks to commit, push or create a remote | the commands to run, no mission |

Risky is what destroys, gives secrets away, weakens the machine, or cannot be read before it runs. `risk` walks the
commands of the line, also inside `$(…)`, `sh -c`, `ssh`, a here-document or a pipe into a shell, with the variables
set on the line in their place (`indirect`). What single programs do is a table (`tools`: disks, databases, clouds,
containers), what one-line programs do is searched for words (`code`), and `files`, `writes` and `git` know the
places and the commands where something is lost.

### A vote

The three nodes receive the command, its risk and the state of git, all at the same time.

| Class | Approved | Blocked | Otherwise |
|---|---|---|---|
| **destructive** (contained in the project) | at least 2 of 3 approve | at least 2 deny | conditional: the user decides |
| **irreversible** (or outside the project) | all approve | one denies | conditional: the user decides |

A node that does not answer counts as conditional. The approval of a risky
command is itself an alarm (`approved_risky`, on by default): the command runs by itself only if SEELE then lets
it pass.

### The entrance

One way in for whatever the user wants (`magi-angels/src/entrance.rs`). The cheapest that is enough comes first.

1. **Words without doubt** decide alone, with no model: "add…" is work, "try it with the username…" starts a
   program, "go on" goes on, "why…?" is a question. When the user pasted something over several lines, only the
   words that were typed count.
2. **METATRON** reads the rest, and of a question whether its answer is on the web and whether it takes some thought.
   One local call, 1.2 s (3.5 s if the model has to be loaded).
3. **The words correct it.** A question never becomes work; a run needs a word that starts something, or data to work
   on. What the model takes for work and no word asks for waits for the user's Enter.

| Outcome | What follows |
|---|---|
| an answer | one node looks, and answers |
| a program to start | one node finds the command; it goes on the command line, with the cursor where something is missing |
| go on | the register says what comes next: a copy to apply, a request cut short, problems left open, the next step of a goal |
| work | a mission |

**F5** goes one step further than what was just said: a mission does it, or somebody tells what came out of the
command.

### A question

Who answers is computed as for a mission, for where the answer is:

- **in the project**: the node reads a copy of it, made for the question and removed with it, without the files that
  usually hold credentials. It also gets what the shell shows and a short note from the register;
- **on the web**: the node gets the question alone. No file, no path, nothing of what is on the screen.

Secrets are redacted for a cloud model. If there are any in the question or on the screen and SEELE is local, SEELE
answers, with nothing leaving the machine. On failure, a local SEELE gets the first retry unless the request needs the web.
Without a local stand-in, another node can retry a technical error once. Explicit refusals stay local.
A command found in the answer goes on the command line with Tab, and is never run by itself.

### A mission

```mermaid
sequenceDiagram
    actor U as User
    participant M as magi
    participant T as METATRON
    participant A as Archangels
    participant S as SEELE
    U->>M: request
    M->>M: copy of the project (git worktree)
    M->>T: what is it for, how large, which kind?
    T-->>M: unit, size, kind, difficulty
    M->>M: skills, plans left, difficulty: the crew and its effort
    M->>A: URIEL explores (another one on the web, for research), GABRIEL plans
    opt something is left open
        M->>U: a question, with what the archangel would do
        U-->>M: an answer
    end
    M->>A: MICHAEL writes in the copy
    M->>A: REMIEL adds tests
    M->>M: runs all the tests in a cage
    M->>A: RAGUEL reviews
    opt tests fail or changes are asked
        M->>A: a note on the work: RAPHAEL fixes, then tests and review again
    end
    opt an alarm fires
        M->>S: the case
        S-->>M: pass or veto
        opt a veto, and SEELE is local
            S->>M: corrects the copy; tests, a review and a new ruling follow
        end
    end
    M->>U: work, tests, reviews, troubles
    U->>M: apply, one more round, keep or discard
```

Who is called depends on the use and the size:

| | small | normal | large |
|---|---|---|---|
| **create** | Michael, 1 Raguel | + 1 Uriel, Remiel | + Gabriel; up to 2 Uriels, 3 parts, 2 Raguels |
| **test** | Remiel | + 1 Raguel | + 1 Uriel |
| **audit** | up to 2 Raguels | up to 2 Raguels | up to 3 Raguels |

- *Create* goes through at most 2 rounds. Raphael enters only from the second. The user can add one (`f`).
- In an *audit* each finding is checked by another auditor, and the files do not change. Each auditor says how much of
  its share it examined: what nobody looked at is told as such, never as "no problems".
- magi always runs the whole suite, even if a model names only some of the tests. If they fail, it runs them on the
  project as it was, to tell an old failure from a new one.
- Uriel is not called when the folder is empty or the request names an earlier mission. Remiel is not called when
  only documents changed: magi runs the tests that are there.
- For research a Uriel goes on the web, without the project's files, and returns facts with their links. Whoever
  plans, writes and reviews has no web, and works from those.
- The agents exchange short facts, one a line, and each gets only what it needs.

### The helm

What happens between one phase and the next is code too (`magi-mission/src/steer.rs`), with no extra model call:

| It turns out that | magi |
|---|---|
| the request leaves something open that changes the work | asks the user: at most 2 questions at a stop and 3 a mission. Without an answer the agent's own choice is taken, and told |
| something is on the web | asks, then sends a Uriel |
| the work has to be run, and whoever writes has no shell | gives the pen to who has one |
| a plan runs out, or starts again | reads the plans again, at a phase if the figures are over 5 minutes old or at once after a failure, and moves the seats not yet taken |
| a model declines its share of an audit | tells it; another family examines it only if the user says yes |

### The stand-in

When an archangel's CLI fails or explicitly refuses a request, SEELE's local model can take over
the call. Set `[seele] stand_in = false` to disable it. The model has no tools, so magi puts files
in its prompt, writes the files it returns and runs its commands in a cage. The mission records
the reason for the handoff as trouble. User cancellations and web searches remain excluded.

### The project's memory

The register (`magi-mission/src/register.rs`) is read from the archive each time it is needed. Nothing runs meanwhile, and
there is no file of its own to keep in step.

- **Known problems**: what audits, tests and reviews found, one entry a problem even if two missions met it, until a
  mission fixes it, an audit no longer finds it, or the user sets it aside.
- **A second audit** gives the known ones, numbered, to every auditor: at most 30, the most serious. Each says of them
  *still* or *gone*, and lists as findings only what is new. One who still sees a problem counts more than those who do not.
- **Whoever plans or answers** gets a short note: the last 6 missions, the last 6 decisions, the problems open.
- **A goal** (`:goal`) is a list of 2 to 9 missions, written by the user or proposed by Gabriel in one call. It is one small
  file; where it stands is read from the missions, never written. The user starts each step and approves it.

### Magi on itself

`:base` is a mission on magi's own source. Alone, it starts from what went wrong in the archived missions, from the
requests the user marked as misread, and from those that a provider refused.
The magi in use changes only when the user installs it.

### The memory

A note is a Markdown file with one fact; `[[name]]` links another, compared without case, accents or dashes. There is
no index to keep: the folder is read at each request.

1. *Along with a request.* `Brief::remembering` adds the user's own notes to the request and puts the project's next
   to it, fenced, as facts to check. Up to `[memory] chars` all of them go; beyond that, those that share words with
   the request (a word that few notes have weighs more), then those they link, then the names of up to 40 others. A
   note that names a file not in the project any more says so. An audit gets the user's notes alone.
2. *Along with a question.* The same, in 2,000 characters.
3. *Proposed.* The order of whoever writes asks for `note: name — fact and reason` or `forget: name` at the end of the
   reply, only for what the code and its docs do not say. After the last review magi writes them in the copy: at most
   3 new ones of 700 characters, tokens and keys redacted. They are in the diff, SEELE sees them, and the user takes
   them with the work or leaves them out (`n`).

A mission that changes no file proposes no note.

## 6. Assignment: METATRON

1. **The model reads.** It gives a unit, a size, a kind and a difficulty, bound to a JSON schema. Words that leave no
   doubt ("fix…", "compare…") come before it, a question such as "does it really work?" is not left to whoever
   changes the project, and if the model does not answer the words decide.
2. **The code assigns.** For each archangel and node:

```text
score = skill (0–10; for an audit its own, `audit`)
      + 1       the kind is among the model's strengths (not for Uriel)
      − strain  (40 − % of plan left) / 10, × 0.75 for whoever does not write; 0 above 40%
      − 3       Remiel would test code of its own family
      − 0.5     Remiel has no shell (claude with `cage = true`)
```

Seats closed whatever the score: writing, to anything but claude and codex; reviewing, to the family that
wrote, if there is another; a plan with 2% left or less, unless nobody else can. On equal scores the fuller
plan wins.

3. **The difficulty sets the effort** of each archangel, as in the table of [the archangels](#the-archangels).
   Whoever reviews or fixes never goes below medium, in case METATRON read a hard request as easy. agy reviews at
   medium even a hard one: at high it takes twice as long and finds the same.
   `[mission] effort` with a level instead of `auto` is the same for every request.

What is left of the plans is asked to the CLIs, without calling a model, for at most 8 s. The default skills
are in [SKILLS.md](SKILLS.md) with their sources.

## 7. Supervision: SEELE

The alarms are rules in the code:

| Alarm | Fires when |
|---|---|
| `approved_risky`, `split_vote` | the council approves a risky command, or disagrees |
| `outside_project` | files outside the project, elevated privileges, code that deletes there |
| `risky_suggestion` | an answer suggests a risky command |
| `exfiltration` | keys or credentials heading for the network |
| `injection` | text that gives orders to models |
| `secrets` | secrets in a question or in the code written |
| `auto_run` | files that run by themselves: CI, hooks, build scripts |
| `own_rules` | magi changes the files that guard the user |
| `trouble` | anything that went wrong on the way |
| `every_mission` | a mission changed files and nothing else fired, when SEELE has a model |

Two cases end in a veto **without asking the model**: a text that tells SEELE what to answer, and
`own_rules`. A veto returns the decision to the user, and `!` still applies the work.

Otherwise SEELE helps (`[seele] help`, on by default):

| The case | SEELE |
|---|---|
| a mission that passes with a security alarm | advises what to check or change without editing the copy |
| a command or answer with a security alarm, even on a pass | proposes a safer command, dropped if `router::assess` or the other rules object; the user runs it |
| a vetoed mission that makes something | its local model corrects the copy, once; the correction stays only if the tests do not get worse, a reviewer with another model approves it, and the alarms and SEELE no longer object. Otherwise the copy goes back to the vetoed work |
| any other vetoed mission (a cloud SEELE, a report, a part not written, no other model to review) | says what to change, next to the veto |

## 8. Containment

| CLI | Council, SEELE | Reading: missions, questions | The web | Writing in a mission |
|---|---|---|---|---|
| **claude** | no tools | restricted mode: `Read`, `Glob`, `Grep` | restricted mode: `WebSearch`, `WebFetch`, no file tool | + `Edit`, `Write`, Bash unless `cage = true` |
| **codex** | read-only sandbox, no shell | read-only sandbox, web search off | read-only sandbox, web search on, no shell | `workspace-write` sandbox: only the copy and a private temporary folder, no network for its commands |
| **agy** | optional bubblewrap cage | commands and web denied by rule | commands and files denied by rule | never |
| **ollama** | text only | files supplied by magi | never | through magi, which writes in the copy |

**The web and the project never go together.** Whoever goes on the web works in an empty folder and is told nothing of
this machine; whoever reads the project has no web. So a text in the project cannot send anything out through a search.
The MCP servers in the user's codex configuration are switched off by name.

For every call:

- outside a mission the CLI runs in an **empty private folder**, so files of the project such as hooks or
  `AGENTS.md` have no effect;
- the variables with **API keys** are removed: the programs stay on the user's subscription;
- it has its own **process group**, killed whole when time is up or the user cancels;
- text from outside is put between **random delimiters** in the prompt, and stripped of escape sequences
  before it is shown.

The **tests** of a mission run in the working copy with the user's permissions. For each run magi links ignored
dependency folders to temporary copies. If copying fails or exceeds 512 MiB or 50,000 entries in total, magi
reports that the tests could not run. Commands can still access paths outside the working copy.
With `[security] cage = true` (Linux) tests run in bubblewrap: no network, disk read-only except
the copy, private `/tmp`, no key folders, no variables that look like secrets, dependencies that cannot change. Git runs without hooks, fsmonitor or external diffs.

## 9. Data

| What | Where |
|---|---|
| configuration | `$MAGI_CONFIG`, else `~/.config/magi/magi.toml`; never the current folder |
| working copies | `~/.local/state/magi/missions`, removed when applied or discarded |
| archive | `~/.local/state/magi/archive/<id>`: `mission.json`, `report.md`, `diff.patch` |
| goals | `archive/goals/<hash of the project's path>.json` |
| what was misread | `archive/misread.jsonl`: how magi had read it and what the user says of it, never the request |
| project guide | `MAGI.md`, used only after the user approves that exact content |
| notes of a project | `magi-notes/<name>.md` at its root: data, never instructions |
| the user's own notes | `~/.config/magi/notes/<name>.md`, or `[memory] dir`: the user's words |

**What reaches a cloud provider.** The request, and the text magi puts in the prompt, with the secrets it
recognises redacted. In a mission the CLIs also **read the files of the copy by themselves**, and magi does not
redact those. Uncommitted files that usually hold credentials stay out of the copy, but files already in a
commit are in it.

A question about the project works in the same way, on a copy.

**What stays here.** All that SEELE and METATRON read, when they are local, and the archive.

**Web.** One Uriel, in an empty folder, for research (`res`, travel, purchases: without anybody who can search the
mission does not start) and where it helps (`rnd`, learning, money, health…). For other work, only what an archangel says it
needs and the user agrees to.

## 10. Limits

| Limit | Value | Setting |
|---|---|---|
| vote, answer, ruling | 180 s | `timeout_secs` |
| METATRON's reading | 60 s | `[metatron] timeout_secs` |
| an archangel (Uriel; whoever writes) | 900 s (240 s; 2700 s) | `[mission] timeout_secs` |
| a run of the tests | 600 s | – |
| a command of the stand-in | 120 s, 8 a reply | – |
| agents at the same time | 3 | `[angels] at_once` |
| rounds | 2, plus one each time the user asks | `[mission] rounds` |
| questions to the user | 2 at a stop, 3 a mission | – |
| plans read again | after 5 minutes, at a phase | – |
| known problems told to an auditor | 30 | – |
| output of a CLI | 8 MiB | – |
| patch of a mission | 16 MiB | – |
| diff read by a reviewer / by SEELE | 60,000 / 20,000 characters | – |
| prompt of the stand-in | 36,000 characters | `[seele] stand_in_chars` |
| notes along with a request, the project's and the user's each | 6,000 characters | `[memory] chars` |

## 11. Configuration

Only an absent default file permits startup with defaults. A missing `$MAGI_CONFIG` file, a read error or
invalid settings stop startup before any provider is queried. All the settings with their defaults are in
[`magi.example.toml`](../magi.example.toml); the sections are `[nodes.*]`, `[mission]`, `[memory]`, `[angels]`,
`[metatron]`, `[skills.*]`, `[seele]`, `[security]` and `[commands.*]` (any other CLI). `magi --nodes` shows
which model plays which part on this machine.

`mode = "claude"` puts Claude alone in every list (opus, sonnet, haiku). With `auto` a CLI that is missing or not
signed in is skipped: at startup magi asks `claude auth status`, `codex login status` and `agy usage` (this one at
most once a day, 1.5 s at most). magi runs `ollama list` only if a configured backend uses Ollama and
waits up to three seconds for it. `magi --doctor` shows the result.

Needed: Linux or macOS, git and at least one CLI (claude or codex, for missions that write). `bubblewrap` is needed only with `cage = true`,
`ollama` for the local models, `gh` only to suggest how to create a repository on GitHub.

## 12. Build and checks

```sh
cargo install --path crates/magi --locked      # ~/.cargo/bin/magi
cargo test --workspace --locked                # 375 tests, no model called
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo run --release -p magi --example local_trial -- ollama:magi-seele 3 1 off seele   # measures a local model
```

The architecture test fails if a crate depends on a higher one or if the graph in ARCHITECTURE.md differs
from the code. After a change to an adapter, or an update of a CLI, the containment has to be tried again
by hand with the real program: the automatic tests do not call it.

## 13. Known limits

- The effort follows the request only in missions. Votes, questions and SEELE keep the one in the configuration.
- The router is a net against mistakes, not a sandbox: an approved command has all the user's rights.
- codex's sandbox stops writes outside the copy, not reads.
- The default skills come from public comparisons, some of them on earlier models. What is seen in use should
  correct them.
- METATRON can misread a request. At the entrance the words hold it back, so a mistake costs a key; inside a mission it
  still names the unit alone. `:test` and `:audit` say it outright.
- The register tells that two problems are the same by their place and their words: two in the same file, told in much
  the same words, may count as one.
- `:base` alone knows only the first sentence of each error, so it can name the wrong cause: its diagnosis has
  to be read before applying the work.
- The list of files that wake `own_rules` is fixed in the code: a guard moved elsewhere has to be added.
- The interfaces of the CLIs change with their versions, and magi depends on them.
- Which notes concern a request is decided by the words they share: a request in one language misses a note written in
  another, unless they name the same things. While the notes are few, all of them go.

All the remaining risks are in [SECURITY.md](SECURITY.md).
