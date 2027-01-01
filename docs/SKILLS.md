# Who does what, and why

For every activity METATRON shows a table: how well each node fits each archangel, who gets the
seat, and by how much it wins. `:dispatch <request>` (or `magi --dispatch`) shows it without starting
anything; a mission opens on it.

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

`●` has the seat, `–` cannot have it.

## Who decides

The model reads, the code decides:

1. **METATRON's model** says which [unit](MISSIONS.md#units-and-kinds) the request is for (and so whether
   to create, test or audit), how large it is, of which kind and how hard. It is a small model on this machine, and this is what it does well. Asked to name the nodes
   too, as it was until December 2026, it often put the writer and the reviewer on the same one, or gave
   the pen to a CLI that may not write.
2. **The seats are computed** (`magi-angels/src/advantage.rs`), always in the same way, so the table is
   the whole reason and not a justification made up afterwards.

| Points | For |
|---|---|
| 0–10 | the skill of the model the node would use, in that trade (`[skills]`) |
| +1 | the kind of the request is among its strengths (`kinds`); not for Uriel |
| −0.5 … −4 | its plan is running out: from 40% left down, more for those who write or test |
| −3 | Remiel would test code of its own family |
| −0.5 | Remiel has no shell to try the tests: claude with `[security] cage` (magi runs them anyway) |

Some seats are closed whatever the score:

- only **claude** and **codex** write (Michael, Raphael, Remiel): the CLIs whose file tools are verified to stay in the copy;
- **Raguel** is of another family than whoever wrote, if there is one;
- a plan with 2% left or less is used only if nobody else can do the job;
- a node without a CLI never takes the seat of a real one.

On equal scores the fuller plan wins, then the order of the council. A seat fixed in `[angels]` stays
fixed. Raphael is whoever wrote: it knows the code already. In a round that the user asks for, another family fixes, if
one may write.

**A question** is given out in the same way: a hard one goes to whoever would be Gabriel, the others to whoever would be
Uriel. For an answer on the web only the CLIs that can search count.

**While a mission runs the seats are weighed again** (`recast.rs`) when a plan runs out or starts again, or when the work turns
out to need a shell. Whoever has started keeps the seat unless it cannot go on; a seat not taken yet moves for a clear
advantage, 2 points. No model is asked.

What is left of the plans comes from the CLIs themselves (`magi-backends/src/quota.rs`): no model is
called, and it is read while METATRON thinks. `[metatron] quota = false` turns it off.

## How long they reason

How hard a request is to get right is not how large it is: a rename in fifty files is large and easy, two
workers that take the same job are small and hard. METATRON reads it, and the code
(`magi-angels/src/effort.rs`) gives each archangel its effort:

| | easy | medium | hard |
|---|---|---|---|
| Uriel | low | low | medium |
| Gabriel, Michael, Remiel | low | medium | high |
| Raphael, Raguel | medium | medium | high |

Whoever reviews or fixes never goes below medium: they are the net under a request read as easy when it was
not. agy reviews at medium even when the request is hard: on two works with known defects (28 December 2026) it
found at medium every defect that it found at high, but for a trifle, in two minutes instead of four and with half
the tokens. An audit stays at high. `xhigh` and `max` are never given by magi. To decide yourself: `[mission] effort = "high"` is the same for
every request (Uriel stays low), and `effort` under `[nodes.<node>.angels.<archangel>]` wins over both. A
hard request takes longer and uses more of the plans; `[mission] timeout_secs` stays the same.

## The default skills

| | plan | code | review | explore | test | audit | strengths |
|---|---|---|---|---|---|---|---|
| **claude** (opus) | 9 | 9 | 8 | 8 | 8 | 9 | dev, ref, dsn, doc, wri, pln |
| **codex** | 7 | 8 | 9 | 7 | 9 | 4 | fix, prf, tst, aud, int, sec, cfg, ops, aut |
| **agy** | 8 | 7 | 7 | 9 | 6 | 7 | res, lrn, rev |
| claude:haiku | 5 | 6 | 5 | 7 | 5 | 5 | |

They come from what was public on 22 December 2026, for the models these CLIs use by default: Claude
Opus 5.6, GPT-6.3 Astra and Gemini 4 Neon.

| Trade | What was measured | claude | codex | agy |
|---|---|---|---|---|
| Michael | writing code, FrontierCode ([1], [2]) | **53** | 40 | 41 |
| Remiel | tasks in a terminal, Terminal-Bench ([1], [2]) | 63 | 63 | 65 |
| Uriel | questions about a repository, SWE-Atlas QnA ([1], [2]) | 57 | 47 | **60** |
| Gabriel | designing a solution, one test ([3]) | **88–90** * | – | 74–75 |
| Raguel | known bugs found in a review ([4]) | 29% * | **58%** | 10% ** |

Effort medium for claude and codex, high for agy. \* Opus 5.5, the model before. \** Gemini 3.8 Flash:
nothing on Neon.

How far to trust them:

- **Gabriel** is the least certain: one test by one person, judged by two of the contestants.
- **Raguel** comes from a vendor of review tools. The one design test puts agy ahead of claude in
  reviewing code (69 to 59).
- **Remiel**: with older models claude wrote better tests than GPT (62 to 51, [5]). Codex gets the seat
  because it finds more bugs, can run what it writes, and is another family than Michael.
- **The audit** is measured here, on two projects of 900 lines with twelve planted vulnerabilities each: claude
  alone found all twelve in ten audits out of ten. codex by itself declined four times out of four, and its share
  in five missions out of six. agy by itself is stopped by Google's filter, but it answers in a mission. Two
  small projects say who accepts, not who is best on a large one.
- **Another family reviews** for a reason: in one study with older models a second model that *rewrote*
  the first one's code sometimes made it worse (91% to 83%) and sometimes much better (72% to 90%)
  ([6]). So here the second family judges, and whoever wrote fixes.

[1]: https://artificialanalysis.ai/agents/coding-agents/comparisons/claude-code-vs-codex
[2]: https://artificialanalysis.ai/agents/coding-agents/comparisons/antigravity-cli-vs-claude-code
[3]: https://dev.to/shinpr/where-gemini-4-neon-fits-next-to-claude-opus-55-lij
[4]: https://codereviewbench.com/leaderboard
[5]: https://labs.scale.com/leaderboard/sweatlas-tw
[6]: https://arxiv.org/html/2607.21656v1

## Correcting them

These numbers are a start. What you see in your own missions counts more, and `[skills]` in
`magi.toml` wins over them: a family (`[skills.claude]`) or one model (`[skills."claude:opus"]`). The
table shows the new scores at once. A kind that does not exist is reported at startup; the codes are in
[MISSIONS.md](MISSIONS.md).
