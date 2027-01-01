# Missions: uses, ids and archive

## Three uses

| you type | outside the TUI | what it does | what you get |
|---|---|---|---|
| `:m[ission] <request>` | `magi --mission` | makes something: an app, a prototype, a fix, a document | the work in a copy, to apply (`a`), keep (`k`) or discard (`x`) |
| `:t[est] [what]` | `magi --test` | tries something that exists: Remiel uses it and writes the missing tests, magi runs them | what works and what does not; the new tests, if any, to apply or not |
| `:a[udit] [what]` | `magi --audit` | examines something that exists for vulnerabilities | the findings, each checked by another model and told once even if two found it; nothing changes |

`?? <request>` takes any of them, and what needs no mission too: a question is answered, a program that is there is
found for you to run, "go on" takes up the last mission ([README](../README.md#one-way-in)). METATRON says which of
the three a mission is; `:test` and `:audit` say it outright, and without
words they are about the whole project. A test or an audit never fixes anything. Once you have read the
report, ask for a mission that names it: `:mission fix the high ones of aud_261222`. What an archived
mission found (audit, tests, reviews) comes along, so nobody has to look for it again.

`:b[ase] <request>` (`magi --base`) is a mission on magi's own source, from any folder; without words it starts
from what went wrong in the archived missions.

What a mission learnt and the code does not say can stay in the project as a note, with your yes: see
[What magi remembers](../README.md#what-magi-remembers).

A request that is only for git (commit, push, create the remote) starts no mission: magi shows the commands
that do it, and you run them. After a work is applied it offers the commit in the same way.

`:goal <what>` gets to something larger in several missions: see [below](#goals).

`:dispatch <request>` (`magi --dispatch`) shows who would do what, and by how much each one wins, without
starting anything: see [SKILLS.md](SKILLS.md).

## While it runs

- **It may ask you something.** What the request leaves open, and only you can say, stops the mission: a number, `t` for
  your own words, or `:answer <words>` from the shell. At most 2 questions at a time and 3 a mission; the first answer
  is what the agent would do by itself, and is taken when there is nobody to ask. What was settled is in the report.
- **`f`, one more round**, when something is left to fix: the tests that fail, what a reviewer asks for. The work so
  far is kept if the round goes wrong.
- **`n`**: it is not what you asked. What you say of it is for `:base`.

## The id

Every mission gets an id that says what it is about and when it started, all lowercase:

```text
dev_261218      development, 18 December 2026
dev_261218_2    the second development mission of that day
trv_270105      a trip planned on 5 January 2027
```

The first three letters are the **kind**. Metatron names it together with the unit and the size; when
Metatron does not answer, or names no kind it knows, the code guesses it from the words of the request
(English and Italian) and falls back to `dev`. Research that also builds something is `rnd`, research
alone is `res`. The kinds are defined in one place, `magi-angels/src/kind.rs`.

## Units and kinds

METATRON sorts a request as a recruit is sorted on Mother Base: first the **unit**, and from the unit
follow what is done with it and the kinds it can be. A request never gets a use and a kind that
contradict each other.

| Unit | What it takes | What it does | Kinds |
|---|---|---|---|
| **R&D** | studies what is outside, designs, makes something new | create | `dev` new code · `dsn` design · `res` research only · `rnd` research, then build · `lrn` learning |
| **Base Development** | looks after the project that is there; everything about magi itself | create; on magi, any | `mag` magi itself · `ref` refactoring · `prf` performance · `doc` documentation · `cfg` configuration, build, CI · `ops` servers, deploys · `dat` data · `aut` automation |
| **Medical** | repairs | create | `fix` bugs · `sec` holes closed, hardening |
| **Combat** | tries it in the field | test | `tst` tests |
| **Intel** | looks for a way in: security tests | audit | `int` security test |
| **Audit** | goes over what exists and judges it | audit | `aud` audit · `rev` review of code, a text, a contract |
| **Support** | everyday life | create | `wri` writing · `pln` planning · `trv` travel · `buy` shopping · `fin` money · `hom` home · `hlt` health · `fod` food · `adm` paperwork · `evt` events · `job` work · `car` vehicles · `crt` creative · `org` tidying up · `fun` leisure |

- Words that leave no doubt come before the model: a request that opens with "fix…" or "add…" is made; one
  that opens with "compare…", "ricerca…" or "confronta…" is R&D.
- A request that only asks to know ("does it really…?", "read it and give me your opinion") does not go to a unit
  that changes the project, even if the model says so. The whole scheme is in [BASE.md](BASE.md).
- In magi's own source every mission is `mag`, whatever is done: `Base Development · audit · normal · mag (aud)`.
  The kind in brackets still weighs in the analysis and gives research its web.
- Elsewhere `:audit` is always `aud`. Intel and Audit work in the same way: several auditors read the code, each
  finding is checked by another, nothing is attacked.
- **The web** goes to one Uriel, who does not see the project. Without somebody who can search, a mission of `res`, `trv`
  or `buy` does not start; for `rnd`, `lrn`, `fin`, `hom`, `hlt`, `adm`, `car` and `fun` it goes on and says so. For any
  other kind an archangel can ask for it, and you say yes or no.
- Missions archived before 23 December 2026 keep their id: an old audit is a `sec_…`.

A mission always works in a copy of a git project: a daily-life mission (`trv`, `fod`, `fin`…) writes
documents there, an itinerary or a budget, which you apply, keep or discard like code.

## The archive

However a mission ends (applied, kept, discarded, cancelled, failed, left when magi closed) it is
archived under its id in `~/.local/state/magi/archive` (next to the copies when `[mission] dir` is
set). One folder a mission, 0700:

| file | what |
|---|---|
| `mission.json` | id, kind, request, project, start, duration, outcome, size of the work; the problems left open, what you decided |
| `report.md` | everything that happened, the results first: the findings of an audit, METATRON's table, what each agent did and what it cost in tokens, exploration, plan, what the writers said, tests, every review with its issues, what went wrong on the way, SEELE's alarms and ruling with its reason, files, activity |
| `diff.patch` | the work, if there was any |

Next to the missions: `goals/`, one small file for each project with a goal, and `misread.jsonl`, what you said of the
requests that were read wrong.

The folder is taken when Metatron names the kind, so two magi running at once never share an id. A
folder without `mission.json` belongs to a magi that closed before the end.

## What is remembered of a project

`:project` (`magi --project`) reads it from the archive: the last missions here, what you decided, and the problems that an
audit, a test or a review found and nobody has fixed. A problem met by two missions is one. It leaves the list when a mission
that names its report is applied, when a later audit no longer finds it, or when you set it aside (`:project drop 3`;
`:project keep 3` takes it back).

- **An audit gets the known problems** and tells them from the new: `1 high new problem · known before: 5 still there, 2
  gone`. One that you set aside is not brought up again. An audit of two files does not look at the rest: what it left out is
  counted, and stays in the list.
- **Whoever plans or answers** gets a short note of all this. An open problem is not part of a request.
- **`?? go on`** takes up what comes next: a request cut short is asked again, a copy that was kept is shown with the command
  that applies it, open problems become `fix what aud_261224 found`.

## Goals

```text
:goal a site for notes: 1. the page 2. the search 3. test: the search with accents
```

Each step is a mission of its own, in order. The user starts it, may change its words at the end, and approves its work
before the next. Without a list Gabriel reads the project and proposes 2 to 7 steps; if one is enough, magi says so. `test:`
and `audit:` before a step say what it is. `:goal` shows where it stands, `:goal skip` leaves out the next step, `:goal drop`
forgets the goal and leaves the work. Whether a step is done is read from its mission: one that was discarded is still to do.

## Opening a mission again

| where | how |
|---|---|
| in magi | **F3** with no mission at work opens the last one; `:missions` lists them, `:missions <id>` opens one |
| in a terminal | `magi --missions` lists them, `magi --missions <id>` prints the report |
| anywhere | `report.md` is plain Markdown |

A mission closed in this session opens with all six pages, read-only: keys move between pages and
scroll, nothing applies or discards. A mission of an earlier session shows its report on the first
page and its diff on the sixth. F4 copies the page you are on, as Markdown or as a patch.
