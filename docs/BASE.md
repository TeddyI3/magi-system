# The base: how MAGI divides the work

Every request is sorted as a recruit is on Mother Base: first the **unit** it belongs to. From the unit follow
what is done with it, the kinds it can be, whether it may go on the web and who is called.

## The map

```text
                               ┌─────────────────────┐
                               │     YOUR REQUEST    │
                               └──────────┬──────────┘
                               ┌──────────┴──────────┐
                               │   COMMAND PLATFORM  │
                               │  METATRON reads it  │
                               │ the code assigns it │
                               └──────────┬──────────┘
          ┌───────────────────────────────┼───────────────────────────────┐
          │ CREATE                        │ TEST                          │ AUDIT
          │ something changes             │ something is tried            │ something is judged
┌─────────┴─────────┐           ┌─────────┴─────────┐           ┌─────────┴─────────┐
│ R&D               │           │ COMBAT            │           │ INTEL             │
│ new things, study │           │ does it work?     │           │ is there a way in?│
├───────────────────┤           └─────────┬─────────┘           ├───────────────────┤
│ BASE DEVELOPMENT  │                     │                     │ AUDIT             │
│ upkeep, and magi  │                     │                     │ is it well made?  │
├───────────────────┤                     │                     └─────────┬─────────┘
│ MEDICAL           │                     │                               │
│ repairs           │                     │                               │
├───────────────────┤                     │                               │
│ SUPPORT           │                     │                               │
│ everyday life     │                     │                               │
└─────────┬─────────┘                     │                               │
          └───────────────────────────────┼───────────────────────────────┘
                               ┌──────────┴──────────┐
                               │  SEELE, if needed   │
                               │  pass or veto       │
                               └──────────┬──────────┘
                               ┌──────────┴──────────┐
                               │     YOU DECIDE      │
                               └─────────────────────┘
```

Before the map there is the entrance (`??`): a question, a program to start and "go on" need no unit, and no mission.
Only work is sorted. See [One way in](../README.md#one-way-in).

## The units

| Unit | Ask yourself | For example | Does | Web | Kinds |
|---|---|---|---|---|---|
| **R&D** | Is something new made, or something outside studied? | "add an export to PDF", "compare three PDF libraries" | create | needed for `res`, useful for `rnd`, `lrn` | `dev` `dsn` `res` `rnd` `lrn` |
| **Base Development** | Is what is there looked after? Is it about magi itself? | "bring the README in line with the code", `:base` | create | no ¹ | `ref` `prf` `doc` `cfg` `ops` `dat` `aut` `mag` |
| **Medical** | Is something broken? | "the export crashes on empty files" | create | no | `fix` `sec` |
| **Combat** | Do I want to know whether it works? | "does the backup really restore everything?" | test | no | `tst` |
| **Intel** | Do I want to know whether someone can get in? | "can one enter the panel without a password?" | audit | no | `int` |
| **Audit** | Do I want a judgement? | "read the parser and give me your opinion" | audit | no | `aud` `rev` |
| **Support** | Is it not software? | "plan a weekend in Naples" | create | needed for `trv`, `buy`; useful for `fin` `hom` `hlt` `adm` `car` `fun` | `wri` `pln` `trv` `buy` `fin` `hom` `hlt` `fod` `adm` `evt` `job` `car` `crt` `org` `fun` |

The web goes to a Uriel who does not see the project; the others work from what it brings back. ¹ Research about magi itself
keeps its web, and any archangel can ask you to have something looked up. What each kind means is in [MISSIONS.md](MISSIONS.md#units-and-kinds).

The kind begins the id of the mission: `dev_261223` is development of 23 December 2026.

## The sorting

```text
 1  did you say it?       :test   → a test       :audit → an audit       :base → magi itself
 2  words without doubt   "fix…" "add…" → create      "compare…" "look into how … works" → R&D
 3  METATRON reads        unit · size · kind · difficulty
 4  words that correct    "does it really…?" → Combat    "read it and tell me what you think" → Audit
                          only if METATRON gave it to Base Development or Medical, who change things
 5  no answer?            the words of the request decide by themselves
```

The project counts too: inside magi's own source everything is Base Development, whatever is done.
A request that only asks to commit, push or create a remote never becomes a mission: magi shows the commands.

## The four readings

| Reading | Values | What it decides |
|---|---|---|
| **unit** | the seven above | create, test or audit |
| **size** | small · normal · large | how many archangels are called |
| **kind** | 34 codes | the id, the web, one point more to the models that are good at it |
| **difficulty** | easy · medium · hard | how long each archangel reasons |

Size and difficulty are not the same thing: a rename in fifty files is large and easy, a fault that comes and
goes is small and hard.

## The crews

```text
             small                normal                          large
 CREATE      Michael              Uriel → Michael                 2 Uriels → Gabriel → Michael, up to 3 parts
             → Raguel             → Remiel → Raguel               → Remiel → 2 Raguels
 TEST        Remiel               Remiel → Raguel                 Uriel → Remiel → Raguel
 AUDIT       2 Raguels,           2 Raguels,                      3 Raguels,
             then they swap       then they swap                  then they swap
```

*Create* also has Raphael, who corrects what the tests and the reviews found: once, and again each time you press `f`. When
only documents change there is no Remiel: magi runs the tests that are there. *They swap*: each
finding is checked by another auditor. These are the most that are called: a node that cannot do the job, or a
limit in `[angels]`, makes them fewer.

| Archangel | Trade | Usual model |
|---|---|---|
| **Uriel** | explores | agy |
| **Gabriel** | plans what is large, and splits it | claude |
| **Michael** | writes, the only one while he does; plans the rest | claude |
| **Remiel** | tests | codex |
| **Raguel** | reviews and audits; from another family than the writer | codex, agy |
| **Raphael** | corrects | whoever wrote |

*Usual* because the seats are given again for every request: by skill, kind and how much is left of each plan.
See [SKILLS.md](SKILLS.md).

## Four requests through the base

```text
"add an export to PDF"                          → R&D · create · normal · dev
    Uriel looks, Michael plans and writes, Remiel tests, Raguel reviews → you apply it or not

"two workers sometimes take the same job"       → Medical · create · normal · fix · hard
    the same crew, with high effort (Uriel medium) → you apply it or not

"does the backup really restore everything?"    → Combat · test · normal · tst
    Remiel tries it, magi runs the tests, Raguel checks the report → a report, and the new tests if any

:base                                           → Base Development · create · … · mag
    magi reads what went wrong in its missions, and what you said of the requests it misread, and corrects
    one cause → you apply it, then install it
```

Size, kind and difficulty in the examples are what METATRON is expected to say: `:dispatch <request>` shows what it
says for yours, without starting anything.

## If it goes to the wrong unit

METATRON is a small model and can misread. Then press `N` on the mission's page and say what you wanted: `:base` reads it.
`:dispatch` shows the unit first; `:test` and `:audit` settle the use, and
a verb at the beginning ("fix", "add", "compare") leaves no doubt. In any case the work is done in a copy, and
nothing enters the project without your yes.

In the code: `magi-angels/src/unit.rs` (units), `kind.rs` (kinds), `reading.rs` (sorting), `effort.rs` (difficulty),
`casting.rs` (crews), and `magi-router/src/course.rs` (the words).
