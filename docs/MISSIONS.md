# Missions: uses, ids and archive

## Three uses

| you type | outside the TUI | what it does | what you get |
|---|---|---|---|
| `:mission <request>` | `magi --mission` | makes something: an app, a prototype, a fix, a document | the work in a copy, to apply (`a`), keep (`k`) or discard (`x`) |
| `:test [what]` | `magi --test` | tries something that exists: Remiel uses it and writes the missing tests, magi runs them | what works and what does not; the new tests, if any, to apply or not |
| `:audit [what]` | `magi --audit` | examines something that exists for vulnerabilities | the findings, each checked by another model and told once even if two found it; nothing changes |

After `:mission`, METATRON says which of the three it is. `:test` and `:audit` say it outright, and without
words they are about the whole project. A test or an audit never fixes anything. Once you have read the
report, ask for a mission that names it: `:mission fix the high ones of sec_261222`. What an archived
mission found (audit, tests, reviews) comes along, so nobody has to look for it again.

`:dispatch <request>` (`magi --dispatch`) shows who would do what, and by how much each one wins, without
starting anything: see [SKILLS.md](SKILLS.md).

## The id

Every mission gets an id that says what it is about and when it started, all lowercase:

```text
dev_261218      development, 18 December 2026
dev_261218_2    the second development mission of that day
trv_270105      a trip planned on 5 January 2027
```

The first three letters are the **kind**. Metatron names it together with the size of the request; when
Metatron does not answer, or names no kind it knows, the code guesses it from the words of the request
(English and Italian) and falls back to `dev`. Research that also builds something is `rnd`, research
alone is `res`. The kinds are defined in one place, `magi-angels/src/kind.rs`.

## Kinds

### Software

| code | kind |
|---|---|
| `dev` | development: new features, new code |
| `fix` | bug fixing |
| `ref` | refactoring: same behaviour, better code |
| `prf` | performance: profiling, speed-ups |
| `tst` | tests only |
| `doc` | documentation only |
| `sec` | security: audits, hardening |
| `cfg` | configuration, build, packaging, CI |
| `ops` | operations: servers, deploys, system upkeep |
| `dat` | data: analysis, cleaning, conversion, spreadsheets |
| `aut` | automation: scripts for repetitive chores |
| `dsn` | design: UI, UX, mockups, visuals |

### Knowledge

| code | kind |
|---|---|
| `res` | research only: study, compare, investigate |
| `rnd` | research and development: investigate, then build |
| `lrn` | learning: explanations, study plans, exercises |
| `rev` | review of something that exists: code, text, a contract |

### Daily life

| code | kind |
|---|---|
| `wri` | writing: emails, letters, posts |
| `pln` | planning: agendas, schedules, goals |
| `trv` | travel: trips, itineraries, bookings |
| `buy` | shopping: comparisons, purchases, prices |
| `fin` | money: budget, bills, taxes |
| `hom` | home: repairs, furniture, appliances |
| `hlt` | health and fitness: training, diet, appointments |
| `fod` | food: recipes, meal plans |
| `adm` | paperwork: forms, bureaucracy |
| `evt` | events: parties, gifts, celebrations |
| `job` | work and career: CV, job search, meetings |
| `car` | vehicles: car, bike, maintenance |
| `crt` | creative: music, video, photography, art |
| `org` | organizing: files, photos, backups, digital cleanup |
| `fun` | leisure: games, books, films |

A mission always works in a copy of a git project: a daily-life mission (`trv`, `fod`, `fin`…) writes
documents there, an itinerary or a budget, which you apply, keep or discard like code.

## The archive

However a mission ends (applied, kept, discarded, cancelled, failed, left when magi closed) it is
archived under its id in `~/.local/state/magi/archive` (next to the copies when `[mission] dir` is
set). One folder a mission, 0700:

| file | what |
|---|---|
| `mission.json` | id, kind, request, project, start, duration, outcome, size of the work |
| `report.md` | everything that happened, the results first: the findings of an audit, METATRON's table, what each agent did and what it cost in tokens, exploration, plan, what the writers said, tests, every review with its issues, what went wrong on the way, SEELE's alarms and ruling with its reason, files, activity |
| `diff.patch` | the work, if there was any |

The folder is taken when Metatron names the kind, so two magi running at once never share an id. A
folder without `mission.json` belongs to a magi that closed before the end.

## Opening a mission again

| where | how |
|---|---|
| in magi | **F3** with no mission at work opens the last one; `:missions` lists them, `:missions <id>` opens one |
| in a terminal | `magi --missions` lists them, `magi --missions <id>` prints the report |
| anywhere | `report.md` is plain Markdown |

A mission closed in this session opens with all six pages, read-only: keys move between pages and
scroll, nothing applies or discards. A mission of an earlier session shows its report on the first
page and its diff on the sixth. F4 copies the page you are on, as Markdown or as a patch.
