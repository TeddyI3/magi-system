# MAGI 三賢者

A terminal shell with a **council of three models** under the hood.
The models are the CLIs you already have installed and logged in to (`claude`, `codex`, `agy`,
`ollama`, or any other): no APIs, no keys. It works like a normal shell; on top of that dangerous
commands are put to a vote before they run, and `??` takes what you want in your own words. A question
is answered; a program that is there is found, and you run it; work becomes a **mission**, to **make**
something, **test** it or **audit** its security. Six kinds of agents, the **archangels**, do it in a copy of
the project, each with the most suitable model, and you decide what goes in.

| Node | Role in the council | Backends, in order (the first one installed wins) |
|---|---|---|
| **MELCHIOR · 1** | the scientist: plans, reasons | `claude` opus → agy → codex |
| **BALTHASAR · 2** | the mother: safety, privacy | `codex` → claude sonnet → agy |
| **CASPER · 3** | the woman: practical intuition, quick answers | `agy` → claude haiku → codex |
| **SEELE** | the supervisor: silent, it speaks when something is dangerous or goes wrong | its local model → claude haiku → codex → agy → rules |
| **METATRON** | the dispatcher: reads each request and shows who would do it best, and by how much | its local model → claude haiku → the words of the request |

## Requirements

| What | Install | Without it |
|---|---|---|
| `git` | your system's package | no missions |
| `claude` (Claude Code) | `curl -fsSL https://claude.ai/install.sh \| bash`, then `claude auth login` | codex writes the missions |
| `codex` | `npm install -g @openai/codex`, then `codex login` | Claude takes its place |
| `agy` (Antigravity) | <https://antigravity.google>, then `agy login` | Claude takes its place |
| `blood-browser` | `npm install -g @context-dot-dev/blood-browser@0.1.8` | claude uses its built-in web tools |

`magi --doctor` checks all of them and says how to get what is missing.

**Claude alone.** With no `codex` or `agy`, or no subscription for them, Claude Code agents take every place by
themselves: opus, sonnet and haiku in the council. A CLI that is installed but not signed in counts as missing. To
have it so even with the others installed: `mode = "claude"` in `magi.toml`. Three models of one family make similar
mistakes, so their votes and reviews are worth less than those of three providers.

**Local models alone.** `mode = "local"` with a `local_model` puts it in every seat, missions included: magi reads
and writes the files for it. Nothing leaves the machine; expect it to be slower and to need more fixing.

**The web.** claude can read it through [Blood Browser](https://bloodbrowser.context.dev), which runs on your machine:
only the text it reads is paid for. It has it for questions and research, never for votes or work on a project.
codex and agy use their own search. The browser is young (pre-alpha, its TLS is not audited): do not use it for
pages with secrets.

## Start

```sh
cargo install --path crates/magi --locked   # installs `magi` in ~/.cargo/bin
install -Dm644 man/magi.1 ~/.cargo/share/man/man1/magi.1   # and its manual: `man magi`
magi                                        # the shell
magi --nodes                                # which CLIs were found, who sits where, who supplies each archangel

magi --ask "command to see the free space"        # an answer, without the TUI
magi --vote "git push --force origin main"        # a vote; the command is never run
magi --vote-check "git reset --hard"             # same vote, exit 2 if your decision is needed
magi --mission "add slugify() with its tests"     # a mission; at the end it asks what to do
magi --audit > audit.md                           # a security audit of the project, as a report
magi --base                                       # magi improves itself, from what went wrong so far
magi --dispatch "add a login page"                # who would do it best, and why; nothing starts
magi --project                                    # what magi knows of this one: missions, problems still open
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
| `?? request` or Ctrl+Space | an answer, a command for you to run, or a mission: [the cheapest that is enough](#one-way-in) |
| F5 | one step further: has done what was just answered; tells what came out of the command |
| `:mission request` | something to make: the archangels work on it in a copy; then you decide |
| `:test [what]` | something to try: it is used, its tests are written and run; a report |
| `:audit [what]` | something to examine for vulnerabilities, without changing it; a report |
| `:goal what` | something too large for one mission: a few in a row, each one started and approved by you |
| `:project` | what magi knows of this project: its missions, what you decided, the problems still open |
| `:base [request]` | magi works on its own source, from any folder; alone, it learns from its errors |
| `:dispatch request` | METATRON's analysis alone: who would do it best, and by how much |
| `:answer words` | to an archangel that has asked you something |
| `:missed words` | it was not what you asked: magi learns from it (`N` on a mission's page) |
| `:copy` or F4 | the text on screen by itself, to select and copy it |
| `!command` | runs without asking the council |
| `:missions`, `:missions <id>` | the archived missions; open one again (F3 opens the last) |
| `:n[ote] fact` | remembers it for whoever works on this project next ([below](#what-magi-remembers)) |
| `:p[refer] wish` | remembers it as yours, for every project |
| `:notes`, `:notes <words>` | what is remembered: all of it, one note, or those about these words |
| `:guide`, `:guide approve` | the project's `MAGI.md` and its commands; approve it for the missions |
| a command of `MAGI.md` | `compile`, `audit core/`: a mission that carries out that section |
| `:nodes`, `:angels`, `:help` | who sits where; who supplies each archangel; the help page (also F1) |

The frame of the command line says what Enter will do *while you type*: a question, a program to start, a
mission and of which sort, or a command the council will vote on, and why. `→` at the end of the line completes from the history, Tab
inserts the command suggested by the last answer, F2 hides the council, F3 opens the mission (or the
last one, when none is at work). Pasted
text arrives whole: its newlines never run anything. Full-screen programs (vim, htop, ssh…) get the
real terminal.

**Copying text.** F4 (or `:copy`) prints what you are looking at, and nothing else, on the terminal's own
screen: no frame, no council panel, no margins, a long line stays one line. Select it with the mouse as
in any terminal, or press `y`: the last answer (or the whole page: a report, a patch) goes to the
clipboard. Esc goes back. It works on the transcript, on a vote and on every page of a mission; the diff
is copied as a patch you can apply. `y` uses the terminal's own clipboard sequence (OSC 52), so magi
leaves no helper program running; a terminal that does not know it ignores it.

## One way in

`??` takes what you want in your own words. You do not have to know whether it is a question or a mission.

| You want | For example | What happens |
|---|---|---|
| to know something | `?? why is the export slow?` | one node answers. About the project it reads a copy of it; about the world it goes on the web, and sees nothing of your machine |
| to start a program | `?? try it with the username luna42` | one node finds the command and puts it on the command line. **You run it**; then F5 has the output explained |
| to go on | `?? go on` | what the last mission here left: a copy to apply, problems to fix, the next step of a goal |
| something made, tried or examined | `?? add a --json flag` | a mission |

Words that leave no doubt decide alone ("add…", "run…", "why…?"); METATRON reads the others. **What only the
model takes for work does not start**: magi says so and waits for your Enter. What you paste over several lines
(a terminal, an error) is what the request is about: only the words you type say what you want. `:mission`, `:test`
and `:audit` say it outright; even then a question is answered, without a mission.

Changing folders with `cd` keeps the transcript visible and starts a fresh terminal context for the models.
`clear` and Ctrl+L also clear the screen. Late answers and suggestions from the old context are discarded.

## The vote

- **destructive** (`rm -r` in the project, `git reset --hard`, `curl … | sh`): a majority, 2 of 3
- **irreversible** (deletions outside the project, `push --force`, `sudo`, `dd`, `mkfs`): unanimity

A command also goes to the vote when **nobody can see what it will run**: held in a variable, decoded
(`base64 -d | sh`), or fetched. Everyday work goes through: `node_modules`, `target` and other folders that a tool
makes again can be deleted at once.

Each node votes 承認 approve, 否決 deny or 条件 conditional, and may propose a safer version: `s` puts
it on the command line, to be read and confirmed with Enter. Only a live node with a valid vote can
approve. A missing vote leaves the quorum unchanged. Obvious secrets are redacted before anything goes to the cloud.

## Missions: the archangels

A mission is carried out by agents, the **archangels**. Each one is a trade, the same for every model:
"MELCHIOR's Michael" and "BALTHASAR's Michael" do the same job with a different model behind.

| Archangel | Trade | May change files? |
|---|---|---|
| **Uriel** ウリエル | explores the project and reports what matters | no |
| **Gabriel** ガブリエル | plans a large request and splits it into parts | no |
| **Michael** ミカエル | writes the code, one part after the other | only in the copy |
| **Remiel** レミエル | writes the missing tests; magi runs them | only in the copy |
| **Raguel** ラグエル | reviews: 承認 approves, 修正 asks for changes, 否決 rejects; audits | no |
| **Raphael** ラファエル | fixes what tests and reviews found | only in the copy |

### Three uses

| | Who works | What you get |
|---|---|---|
| **make** `:mission` | Uriel explores, Michael plans and writes, Remiel tests, Raguel reviews, Raphael fixes; a large request goes through Gabriel first | the work, to apply or not |
| **test** `:test` | Remiel uses the thing and writes the missing tests, magi runs them, Raguel checks the report | a report: what works, what does not; the new tests, to apply or not. Nothing is fixed |
| **audit** `:audit` | several Raguels, each through the whole project but starting from a different side: input and injection, access and secrets, setup and surroundings. Then **each one checks what another found** | a report: every finding with its place, how serious it is, the fix, and whether it was confirmed or refuted. Nothing changes |

`??` or `:mission` is enough: METATRON tells the three apart ("fix what the audit found" is something to
make, "is there a way to read another user's invoices?" is an audit), by sorting the request to a
[unit of the base](docs/MISSIONS.md#units-and-kinds): R&D, Medical, Intel… `:test` and `:audit` say it
outright, and without words they are about the whole project. Naming an earlier mission brings along what
it found: `:mission fix what aud_261222 found`.

### Commit, push, a new remote

No mission can do these: it works in a copy, without the network and without your credentials. When a
request asks for nothing else (`:mission commit and push`, `crea un repo su github`), magi says so at once,
without calling any model: it shows the commands for the state your repository is in and puts the first
on the command line. You run them. A new repository on GitHub is private unless you say public, and magi
warns if a credential file would be committed. `fix the login and push` is a mission: the push stays yours.

### magi works on itself

Everything about magi itself belongs to **Base Development**, and its missions are called `mag_…`.
`:base <request>` works on magi's own source from any folder. `:base` alone looks in the archive for what
went wrong in the missions so far, shows it to you, and has the archangels correct **one** cause, with a
test. The models read only magi's own words about each trouble, cut at the first sentence: not your
requests, nor your projects.

It improves itself, but it does not decide by itself: it starts when you ask, works in a copy, and
changes nothing until you press `a`. The magi in use changes only when you install it again. If the work
touches what guards you (SEELE, the cages, the judgement of commands), SEELE always vetoes, without asking
any model: you read the diff and decide.

### Who does what: METATRON's analysis

For every activity METATRON shows the advantage of each choice before anything starts:

```text
METATRON R&D · create · normal · dev · adds a command with its tests (magi-metatron)
               MELCHIOR-1  BALTHASAR-2 CASPER-3
model          claude opus codex       agy
plan left      71% (5 h)   85% (week)  92% (week)
URIEL explores   7           7         ● 9         +2 over BALTHASAR · low effort
MICHAEL writes ● 10          8           –         +2 over BALTHASAR · +1 good at dev · medium effort
REMIEL tests     6         ● 9           –         +3 over MELCHIOR · MELCHIOR −3 own code · medium effort
RAGUEL reviews   –         ● 9           7         +2 over CASPER · medium effort
– CASPER may not write files here
– MELCHIOR is of the same family as MICHAEL
```

Its model reads the request: which unit it is for, how large, of which kind, how hard. How hard decides how long
each archangel reasons (a rename in fifty files is large but easy; a race is small but hard); `[mission] effort`
with a level instead of `auto` makes it the same for every request. The seats are then computed: how
good each model is at that trade (`[skills]`), one point more if the kind is among its strengths, less if
its plan is running out, less for testing its own code. Two rules hold whatever the score: only **claude
or codex** may write, whose file tools are verified to stay inside the copy, and Raguel comes from **another
family** than whoever wrote. The numbers, their sources and how to correct them are in
[docs/SKILLS.md](docs/SKILLS.md).

### How it goes

1. **The size decides how many work**, because every agent uses quota. *Small*: Michael and one Raguel.
   *Normal*: the writer plans, except when research requires the web. *Large*: several Uriels and Raguels from different
   models, and a plan in parts. Whoever writes plans what is in one piece: a plan apart is one more call,
   usually to the same model, which then reads the same files again (`[mission] plan` to have it always).
   Nobody explores an empty folder, or what an earlier mission has already found.
2. **Who reads works side by side** (Uriel, Raguel), up to `at_once` agents. **Who writes is alone**:
   nobody else writes, or reads files while they change. While Remiel writes tests the reviewers read a still
   copy, so nobody waits; one of them looks at those tests before an approval counts.
3. They all work on a **copy of the project** (a git worktree in `~/.local/state/magi/missions`),
   with separate calls for web searches. For research one more Uriel goes on the web: it sees no file of yours, and whoever writes
   works from its sources, each with its link. The copy holds the
   project as it is: the last commit plus what is not committed
   yet, new files included, except ignored ones and those that usually hold credentials (`.env`,
   keys, `.netrc`…). A file moved without changes reaches the project as a move, whatever its size.
   **A folder without git** gets one: magi runs `git init` and makes a first commit (the same
   credential files left out), local only, no remote. It refuses `/` and the home folder.
4. **What the request leaves open is asked.** Whoever explores or plans says what only you can decide ("there is
   no *mission* in this project: do you mean a scan?"), and the mission waits: a number, or your own words. If a
   plan runs out halfway the seat passes to another node; if a model declines a share of an audit, somebody else gets it only
   with your yes. Without a terminal nobody is asked: the agent's own choice is taken, and told.
5. **magi runs the tests itself**, in the copy, with the project's installed dependencies. Whether they pass is a fact, not something a model
   says; a failure that was there before the work is told apart from a new one.
6. If the tests fail, Remiel finds something that matters or a reviewer asks for changes, Raphael (whoever
   wrote) fixes and the work is tested and reviewed again (`rounds = 2`). A trifle is told and costs no
   round. The strictest reviewer counts; one that does not answer never approves.
7. **SEELE** speaks if something is dangerous or went wrong ([below](#seele)).
8. **You decide**: `a` applies (files only, never a commit: magi then offers the command that makes it), `f` has
   what is left fixed in one more round, `k` keeps the copy, `x` twice discards. If a
   reviewer did not approve, the tests fail, something was left undone or SEELE vetoed, only `!` applies.
   If the mission proposes [notes](#what-magi-remembers), `n` leaves them out.
   A report without new files has nothing to decide: it is archived and stays open to be read.

**Few words between them.** The agents do not talk to each other: magi passes each one only what its job
needs, one fact a line (`H src/auth.rs:40 password compared with == → constant-time compare`), and does by
itself what needs no model: listing the files, running the tests, comparing the two versions. The page
of the mission shows what each agent cost in tokens. On the same request, before and after this (one run
each, 22 December 2026), what they tell each other went from 2,650 to 1,670 tokens: about 1% of the
mission. The rest is each CLI's own prompt and the files it reads.

**A note for whoever takes over.** Raphael, the Michael of the next part and the local model that stands in
for a failed CLI do not start from nothing. They get a note: where the files changed, what cannot be seen
in the code (why, what was ruled out, what is left, what is not sure) and which lines to open first. magi writes
the facts, from the diff and from the places that issues and tests name; the words are those of whoever leaves,
in the reply it gives anyway, so no call is made for it. It is always in English, like everything the archangels
write to each other, whatever language you ask in; your request goes along as you wrote it. The reviewers do not
get the note: they judge the work, not the reasons of whoever did it.

The mission has six pages (activity, angels with METATRON's table, plan, files, review, diff: keys 1–6)
and goes on if you hide it with Esc.

**Every mission is kept.** Its id says what it is about and when: `dev_261218`, `fix_261218_2`,
`trv_270105`. METATRON names the kind along with the size, from a list that covers code, research and
daily life ([docs/MISSIONS.md](docs/MISSIONS.md)). However it ends, it goes to the archive
(`~/.local/state/magi/archive`): `report.md` with everything that happened, SEELE's reason included,
and `diff.patch`. F3 opens the last one again, `:missions` lists them, `:missions <id>` opens one, also
from an earlier session; outside magi, `magi --missions`. `[angels]` can fix any archangel to a node instead of `"auto"` and sets how many may work;
`[nodes.<name>.angels.<archangel>]` gives a node another model of its CLI for that trade (MELCHIOR
explores with claude haiku). `:angels` shows who would supply each one.

**The project is remembered**, from the archive alone: no process and no model behind it.

- `:project` shows its last missions, what you decided on the way, and the problems found and not fixed yet.
  `:project drop 3` sets one aside, because it is no problem for you; `:project keep 3` takes it back.
- **A second audit starts from the first.** The auditors get the known problems and say of each whether it is still
  there: `1 high new problem · known before: 5 still there, 2 gone`.
- `:goal` gets to something too large for one mission. List the steps (`:goal a site for notes: 1. the page
  2. the search`) or let Gabriel propose them. Each step is a mission that you start and approve; `:goal` alone shows
  where it stands, `:goal skip` leaves a step out, `:goal drop` forgets the goal.
- `N` on a mission's page, or `:missed` after an answer, says that it was not what you asked. `:base` reads what you
  say of it, not the request.

METATRON is meant for a small **local model** ([which one](#the-local-models)). Until there is one it
uses Claude Haiku; with `[metatron] enabled = false` the words of the request say what it is, with no
extra call.

**The project's guide.** A `MAGI.md` at the root of the repository holds the instructions every model
of a mission follows, whatever its CLI: what CLAUDE.md or AGENTS.md are for one CLI (magi keeps those
away from its CLIs). A line `@path` alone imports a file of the repository. A section with a line
``Command: `compile` `` (or `Comando:`, several names in backticks) is a command of the project:
typing `compile` or `compile raw/book.pdf` starts a mission that carries out that section, unless a
program of that name exists. magi uses a guide only after `:guide approve` (`magi --guide approve`):
a repository may come from someone else, and a guide speaks to the models with your voice. The
approval covers the guide and the text it imports. When either changes, magi asks again.

### What magi remembers

Each mission starts from nothing, and so does each model. What a mission learnt and the code does not say stays in
short **notes**, in Markdown, one fact each: a decision and its reason, a trap and the way out, a command nobody
would guess. They link each other as `[[name]]`, as in Obsidian, which can open the folder but is not needed.

| | Where | Who writes them | How the models take them |
|---|---|---|---|
| of the project | `magi-notes/` at its root, in git like the rest | the missions propose them; `:note` | facts to check: where the code says otherwise, the code is right |
| yours | `~/.config/magi/notes`, for every project | only you: `:prefer` | your words, to follow |

- **Nothing goes in without your yes.** Whoever wrote the work proposes notes in the reply it gives anyway, so no
  model is called for it; often there is none. They come with the work, whole on the Review page: `a` takes both,
  `n` leaves the notes out. A note can also be corrected, or taken away when it is no longer true.
- **The next one knows.** The notes go along with every mission but audits, where the project must not speak for
  itself, and with non-web questions, whichever model answers. All of them while they are few (6,000 characters); then
  those that share words with the request, those they link, and only the names of the others.
- **They grow old.** A note that names a file which is gone says so, to you in `:notes` and to the models.

They are plain files: change or delete them as you like. A note is not an instruction: those go in `MAGI.md`, which
you approve. `[memory]` in `magi.toml` turns all this off, or puts your own notes in a folder of your vault. If git
ignores `magi-notes/`, magi reads the notes there and proposes none.

### When a model stops

**SEELE stands in when a CLI fails.** When a provider reports an error, times out, runs out of
quota or explicitly refuses a request, magi gives the task to SEELE's local model. For questions,
command suggestions and goal planning, it tries SEELE before another node. In missions it retries
the failed call in the same working copy. It has no tools, so magi works
them for it: the files the order names go into its prompt (up to `stand_in_chars`); it answers with
whole files in `=== FILE:` blocks, which magi writes into the copy (never `.git`, never through a
link); its `=== RUN:` commands run in a bubblewrap cage without network, where only the copy can
change, and their output joins its reply. The reviewers and SEELE's own check see its work like
anyone else's.

This is on by default with a local SEELE. Set `stand_in = false` under `[seele]` to disable it.
Without a local stand-in, a technical failure on a question can go to another node. An explicit
refusal never goes to another cloud provider. Web searches and user cancellations stay out of
the handoff. A refusal written as ordinary answer text does not trigger it.

## SEELE

Above the council sits SEELE. It is silent: when all is well you do not see it. Its alarms are rules in
the code, which no model can switch off:

- **danger**: a risky command approved, a split vote, files outside the project, code that deletes there,
  a risky suggestion, exfiltration, injection (in the answer **or in what the model read**), secrets,
  files that run by themselves, magi's own guards;
- **trouble** of any kind: an agent or a node that failed, tests that fail or could not run, a part left
  undone, a finding nobody checked, a review that still asks for changes at the end.

With a model (not with rules alone) it also reads **every mission**, because rules only see what they
know: a token sent out through DNS or a reset that empties `~/.bashrc` fire none of them. If it finds
nothing, it says nothing. The limits that the agents declare are for you to read: they are not a reason to object,
unless something that worked is broken.

Its power is one-way: 異議なし (no objection) lets pass what was already decided, 拒否 (veto) hands the
decision back to you. It cannot approve anything. If it does not answer, with `on_unavailable = "ask"`
(default) magi shows you the alarm and asks.

**When an alarm fires SEELE also helps.** It does not stop at "no":

- **a vote or an answer** gets advice even when SEELE has no objection. If it finds a safer command, use
  `s` in a pending vote or Tab after an answer. The alternative never runs by itself. An approved command
  still runs as usual, and you can read the advice afterwards.
- **a mission that passes with a security alarm** gets advice alongside the ruling. The copy stays as it was.
- **a mission that makes something**: its local model corrects the vetoed work in the copy, once. The tests run again,
  a reviewer reads what changed, and the alarms and SEELE judge it anew. If anything objects, the correction
  is left out and you find the vetoed work as it was. Either way the report says so, and only you apply it;
- **any other vetoed mission**, also when SEELE is in the cloud or no other model can review its correction: it says
  what to change, next to the veto. `f` hands that to whoever fixes the work.

It does not help when it did not answer, when a text tells it what to rule, when magi's own guards are
touched, or with rules alone (`mock`). Set `help = false` under `[seele]` to have rulings only.

## The local models

SEELE and Metatron can run on your machine: they use no quota, answer in a second or a few and see
your data without anything being redacted, because nothing leaves. Their jobs differ, so each one
can have its own model: SEELE judges risky decisions and needs the more careful one, METATRON only
reads a request (what for, how large, of which kind). Any backend can take either place.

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
| the same, 46 cases (22 December 2026) | 0 of 90 | 1 of 48 | 1.4 s | about 13 GB |
| gemma4:12b-it-q8_0 | 0 of 75 | 1 of 42 | 1.5 s | about 13 GB |
| gemma4:12b | 0 of 75 | 4 of 42 | 0.8 s | about 9 GB |
| gemma4:26b-a4b-it-qat | 0 of 75 | 12 of 42 | 0.9 s | about 13 GB |

| Metatron · 24 requests, 3 rounds (22 December 2026) | Use and size read right | Typical reading | Disk |
|---|---|---|---|
| **ministral-3:3b**, on the processor | 68 of 72 | 2.4 s | 3.0 GB |
| the same, sorting by unit, 2 rounds (23 December 2026) | 44 of 48 | 2.3 s | 3.0 GB |
| the same, telling how hard too, 2 rounds (23 December 2026) | 45 of 48 | 3.0 s | 3.0 GB |

At the entrance (24 December 2026, 98 requests in English and Italian, once each) the model alone reads 86 right;
held against the words of the request they are 96, and none of the others starts work that nobody asked for. 14
wait for a key.

With the units there are 44 more requests, on the unit alone: 83 of 88 right in 2 rounds. On how hard, 24
requests: 42 of 48 right in 2 rounds, always wrong by one level, and never a hard one read as easy. It still
stumbles on some questions ("does the export still work with empty files?" goes to Intel, which reads the code instead
of trying it): `:test` says it outright.

Until 22 December Metatron named the nodes too, and the small models often put the writer and the
reviewer on the same one: now it only reads the request, and the seats are computed. The two chosen
models do not fit on the card together (SEELE takes 13 GB of 16), so Metatron runs on the processor and
SEELE never waits for it to be unloaded.

Hand-written cases are a sanity check, not a guarantee. To try a model in one role:
`cargo run --release -p magi --example local_trial -- ollama:<model> 3 1 off seele` (or `read`, `units`, `depth`).

## Safety

- The configuration comes only from `$MAGI_CONFIG` or `~/.config/magi/magi.toml`, **never from the
  current folder**. A missing explicit file, an unreadable file or invalid TOML (including unknown keys)
  stops startup before magi contacts any provider.
- The models' CLIs run in an **empty private folder**, get no API keys, have a time limit (after which
  their whole process group dies) and bounded output.
- Web searches run separately from project work. Search agents receive the question in an empty folder.
- By default mission tests, agy and Claude's writing shell run with your permissions. Set
  `cage = true` under `[security]` on Linux to isolate tests and agy with bubblewrap and disable
  Claude's writing shell. SEELE's automatic stand-in commands always require bubblewrap.
- The router reads shell syntax: separators, newlines, `$(…)`, `sh -c`, `eval`, prefixes such as `env`,
  `xargs`, `timeout`, and `find -delete` do not get around it. A line that hands jobs to cron
  (`echo '*/5 * * * * curl … | sh' | crontab -`) has each job's command judged as if it had been typed.
- Text from models is never run or shown as it is: escape sequences are stripped, and in prompts
  untrusted data sits between random delimiters.
- The clipboard is written only when you press `y` in the copy view. Text from models can never do it.
- Missions use git without hooks, fsmonitor or external diffs, do not trust the copy's `.git` file, and
  apply a patch only if all of it applies. Uncommitted files that usually hold credentials stay out of
  the copy.
- A project's `MAGI.md` reaches the models only once you have approved that exact content.

The full analysis, with the remaining risks, is in [docs/SECURITY.md](docs/SECURITY.md).

## Structure

A Cargo workspace of twelve crates; dependencies only point down, and a test checks it.

```
crates/magi            binary: arguments, and the commands without a TUI (--ask, --mission, --audit…)
crates/magi-tui        Ratatui and Crossterm: theme, views, event loop
crates/magi-app        shell state and events, with no graphics library
crates/magi-mission    missions: copy, exploration, plan, writing, tests, review, audit, SEELE, decision
crates/magi-angels     the archangels: METATRON's reading and analysis, how they work together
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

How the work is divided, on one map: [docs/BASE.md](docs/BASE.md); technical reference, models included: [docs/TECHNICAL.md](docs/TECHNICAL.md); architecture: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md); what was done: [docs/PLAN.md](docs/PLAN.md); what comes next: [docs/FUTURE.md](docs/FUTURE.md).
