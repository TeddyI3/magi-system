# MAGI — future developments

Written on 24 December 2026, after setting MAGI's own archive beside
[kuva-orchestration](https://github.com/Marukooh/kuva-orchestration): the same idea (one who directs,
agents with a trade each, gates before anything is called done) built inside Claude Code. Only ideas
were taken, no code. [PLAN.md](PLAN.md) tells what has been done; this page says what comes next, in
which order, how to know that it worked, and what was left out on purpose.

## What that project teaches

1. **It measured itself, and the answer was uncomfortable.** Blind, against the plain CLI: in the
   [second round](https://github.com/Marukooh/kuva-orchestration/blob/main/docs/bench/RESULT-2.md) the
   crew used 16% to 90% more on every pair, passed the same acceptance tests wherever both finished,
   and the judges preferred the plain CLI most of the time. Few runs, as its author says. MAGI has
   never made that comparison.
2. **Rules held by code work, rules written in a prompt do not.** Its one measured gain: requests sent
   to the right agent went from 8 out of 14 to 16 out of 16 when a program enforced the routing.
3. **Whoever directs is a large expense.** There it is a frontier model that reads everything again at
   every turn: alone it used about as much as a whole plain run. In MAGI it is code and a 3B model on
   the processor, and it must stay so.

What MAGI's archive says today: of 25 missions on real projects, 13 reached a reviewer; 11 of those were
sent back, and 8 of the 11 were approved after one round of fixes. The second pair of eyes does find
things. Whether the result is better than one CLI alone, nobody knows yet.

## Just done

The corrections decided on 23 December, with what this reading added to them.

| Step | What changed | From this reading |
|---|---|---|
| 1. Reports to rely on | audits say what was not examined; the whole suite always runs; research has the web, without the project's files | the reviewer judges against the request, not against how things worked before, and names the case in which each problem shows |
| 2. Asking instead of guessing | an agent says what it lacks; the user answers, or has what is left fixed with one key | every question has a default; what was assumed is listed in the report; a second fix goes to another family |
| 3. One entrance | question, mission, "run it", "go on": magi understands which | the trial requests live in a file, each with what it may be read as |
| 4. Memory of the project | last missions, open problems, decisions; goals in several steps; what was misread | a short note for whoever plans or answers |

## Next, in order

| # | Development | Extra cost |
|---|---|---|
| 1 | A blind bench: MAGI against one CLI alone | plans, only when started by hand |
| 2 | `magi --check`: do the cages still hold? | a few short calls, by hand |
| 3 | Requirements followed from the request to the report | some tokens per agent |
| 4 | Tests that prove the change | one more run of the new tests, no model |
| 5 | A review as deep as the change deserves | a second reviewer, only on risky files |
| 6 | What each seat is worth | none: it reads the archive |
| 7 | A lighter model for lighter jobs | it saves; needs a decision |
| 8 | Eyes on interfaces | a browser for a few seconds, only for web pages |
| 9 | Guards on the repository | GitHub's machines, not this one |

### 1. A blind bench

- **Who runs:** the strongest CLI alone; MAGI with a small crew (one writes, another family reviews);
  MAGI with the full crew.
- **On what:** a bug told only by its issue, an API that gets authentication; then a feature from a
  specification and a web page. Each has a starting project and hidden acceptance tests, which must
  fail on that project and pass on a reference solution, every check tied to a line of the request.
- **Who judges:** two models of different families, on copies without a trace of who made them, each
  twice with the order swapped (over there a judge changed its mind with the order). Each of MAGI's
  crews is compared with the CLI alone.
- **What is measured:** acceptance, requirements not met, tokens by trade, share of the plans, time.
  Runs that stopped half way are marked and left out: over there one of them had looked like a saving.
- **Where:** `bench/` and an example binary, like `local_trial`. A first round of two tasks is 6 runs,
  about an hour and a half (a reviewed work took 14 minutes on average so far), and 16 short judgements.
- **Done when** the default crew for each size follows from numbers. If the full crew does not beat the
  small one on medium requests, medium requests get the small one.

### 2. `magi --check`

MAGI's safety rests on the options of three programs that change every few days. On 24 December two
surprises came out only because that code was being changed: a codex setting that did not switch off
the user's MCP servers, and agy able to run `curl` inside its cage.

- The checks made by hand ([SECURITY.md](SECURITY.md), "Checks done") become a command: for each CLI, a
  reader that cannot write, a web searcher that cannot read a canary file, a writer that cannot leave
  the copy, a command without network.
- It runs by hand. By itself magi only compares `--version` with the last one checked, and says so.
- **Done when** a stand-in CLI that ignores one option is reported and not used.

### 3. Requirements followed to the end

Today a plan has an approach, parts and risks: nobody checks that everything asked for got a step, a
test and a ruling. Over there the judges found the crew's tests thinner than the plain CLI's.

- Gabriel numbers the requirements and says which step serves each; Remiel names the ones its tests
  cover; Raguel rules on each: met, not met, cannot tell. The lists are joined by code.
- What nobody plans is told at once as left out, with the reason: only the user drops a requirement.
- **Done when**, on a request with eight requirements of which one cannot be met, the report names it.

### 4. Tests that prove the change

magi already tells old failures from new ones, but a new test that passes on the project *as it was*
proves nothing, and nobody notices.

- After Remiel, magi runs the new tests on the old project with only the test files added. The ones
  that pass there are told as "does not prove the change". Skipped when the project is new.
- **Done when** a test that asserts nothing is reported.

### 5. A review as deep as the change deserves

The number of reviewers is decided before the work, from the size METATRON expects. Lines and files are
known after it, and they are facts.

- Many lines, or files at risk (authentication, secrets, money, data, migrations, backups, deployment,
  CI): two reviewers of different families, even if the request looked small. A few lines elsewhere: one.
- A rule in the code, on the diff, like the ones that wake SEELE.

### 6. What each seat is worth

`[skills]` holds opinions. The archive holds facts: who wrote, how often it was sent back, what the
fixes solved, what the user did with the result.

- `magi --missions --stats`: by trade and by node, with tokens and time. `:base` may propose new values
  for `[skills]` from it; the user decides.
- **Done when** the table justifies changing a seat, or says that the missions are too few to tell.

### 7. A lighter model for lighter jobs

Over there, with a lighter model writing from a precise order, one task took 27% less and another the
same as before, and both passed the same tests (two runs each). In MAGI each node has one model, and
what runs out first is the plan of whoever writes.

- An optional `light` model in each node, for exploring and testing when METATRON reads the request as
  easy; a failure climbs to the main one. Planning, writing and reviewing stay with the strongest, as
  decided, unless the bench shows that nothing is lost.

### 8. Eyes on interfaces

For a page, "the tests pass" says little, and nobody in MAGI looks at it.

- When the diff touches a web page, magi serves the copy on a local port inside its cage, takes a
  picture at 375 and one at 1440 pixels with the browser already installed, collects the console's
  errors and gives them to the reviewer: claude and codex read pictures. No new agent, no server.
- It starts a program of the project: only inside the cage, and with the user's yes.

### 9. Guards on the repository

- Format, clippy and tests at every push, on GitHub.
- A budget of words for the prompt of each archangel, held by a test: prompts only ever grow.

## Not now, and why

| Idea | Why not |
|---|---|
| Squad leaders, several writers at once | Over there the crew was slower on the largest task and ran out of time; here one agent writes at a time, by rule. If the bench shows that large works are held back by time: contracts first, a copy and its own files for each writer, one order of merging, all the tests at the end |
| Profiles by subscription | MAGI reads what is left of each plan and weighs it |
| Rules in the settings or hooks of the CLIs | MAGI never touches the user's configuration of claude, codex or agy |
| More archangels (design, browser, archive) | A new trade must win on the bench first; a measurement made by magi costs less than an agent |
| Design packs, MCP servers | weight, licences of others, network |
| Costs in money | by choice: tokens and share of the plan |

## What becomes of the old plan

| Still open in [PLAN.md](PLAN.md) | Now |
|---|---|
| Natural language detection | half done: after `??` magi understands; without it a sentence still goes to the shell |
| `[skills]` corrected from the archive, calibration of confidence | point 6 |
| Several Michaels at once | not now, see above |
| Index of the repository with a vector memory | replaced by the register: a note in plain text, no model kept in memory |
| Routing rules in `magi.toml` | dropped: the analysis of advantage and `[angels]` do it |
| Claude trying its own code in a cage | stays: today, when the work has to be run, the pen goes to codex |
| Streaming of the answers, persistent sessions | stay: an answer takes 10 to 30 seconds now that it reads the project |
| SEELE on the output of commands, dry runs, a complete parser of the shell, an audit log | stay: they are about safety |
| A real shell inside (PTY, history, completion) | stays, after the points above: MAGI is for making, testing and auditing first |
| `magid`, SEELE preloaded | only if a need is measured: something always running goes against using little of the machine |
| Several missions at once, remote nodes, GPU scheduler, plugins, MCP client | no need shown so far |
| Themes, package, demo, release | last |

## Decisions still open

1. How much of the plans the bench may use, and when.
2. Lighter models (point 7): try them before the bench, or wait for it.
3. Checks on GitHub at every push (point 9): yes or no.
