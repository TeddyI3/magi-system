# MAGI — architecture

## The workspace

MAGI is a Cargo workspace of twelve crates. Each one has a single job and may depend only on
crates of lower layers:

```
8  magi            binary: arguments, signals, assembly, the commands without a TUI (--ask, --mission, --audit…)
7  magi-tui        Ratatui and Crossterm: keys, theme, drawing, event loop
6  magi-app        shell state and events, with no graphics library
5  magi-mission    missions (make, test, audit), questions, goals: working copy, plan, writing, tests, review, SEELE, archive
4  magi-angels     the archangels: the entrance, METATRON's reading and analysis, the agents at work, SEELE standing in
3  magi-council    council, SEELE, engine (the shared decisions)
2  magi-config     magi.toml: schema, loading, warnings
1  magi-backends   the models' CLIs as processes   ·  magi-shell  the user's commands  ·  magi-git  git and working copies
0  magi-text       cleaning, fences, identifiers   ·  magi-router  lexer, risk, privacy, files that run by themselves
```

The dependencies between the crates, as a graph. An arrow means "depends on". An arrow that a longer
path already implies is left out (`magi-app` also uses `magi-text` directly, for instance); the full
list is in the "Depends on" column below. `crates/magi/tests/architecture.rs` checks that these
arrows are exactly what the `Cargo.toml` files declare, so the graph cannot drift from the code.

```mermaid
flowchart TD
    magi["magi · 8"] --> tui["magi-tui · 7"]
    tui --> app["magi-app · 6"]
    app --> mission["magi-mission · 5"]
    app --> shell["magi-shell · 1"]
    mission --> angels["magi-angels · 4"]
    mission --> git["magi-git · 1"]
    angels --> council["magi-council · 3"]
    council --> config["magi-config · 2"]
    council --> router["magi-router · 0"]
    config --> backends["magi-backends · 1"]
    backends --> text["magi-text · 0"]
    git --> text
    shell --> router
    shell --> text
```

`magi-angels` sits above the council because its nodes supply the models of the archangels.
Ratatui and Crossterm are only in `magi-tui`; `chrono` is in `magi-tui` and in `magi-mission`,
which names the archived missions by local date.

`magi-mission` uses the archangels and SEELE, and sits below the app because the TUI and
`magi --mission` must run the same mission in the same way. The split between the two: `magi-angels`
knows *who* an archangel is and how agents share the copy; `magi-mission` knows *what* they are asked
and in which order.

The rules, and who enforces them:

| Rule | Enforced by |
|---|---|
| a crate uses only what its `Cargo.toml` declares | the compiler |
| no cycles between crates | Cargo |
| dependencies only point down; every crate has a layer | `crates/magi/tests/architecture.rs` |
| Ratatui and Crossterm only in `magi-tui`, Chrono only in `magi-tui` and `magi-mission` | `crates/magi/tests/architecture.rs` |
| the graph above matches the `Cargo.toml` files | `crates/magi/tests/architecture.rs` |
| no `unsafe` code (a single declared exception, in a test) | `unsafe_code = "deny"` for the whole workspace |

## Crate by crate

| Crate | Contents | Depends on |
|---|---|---|
| `magi-text` | `clean` (escapes and control characters removed; `plain` keeps the tabs, for a text to copy), `fence` (fences for untrusted data), `ids` | — |
| `magi-router` | `lexer` (shell syntax), `risk` (destructive / irreversible), `privacy` (redaction, exfiltration, injection), `paths` (files that run by themselves), `cron` (the jobs a line schedules), `wipe` (code that deletes outside the project), `guards` (the files of magi that guard the user), `want` (what the words of a request want: an answer, a run, earlier work, work; `words` has the lists, `phrases.tsv` the 215 requests it is tried on), `course` (what work is for: to make, to test, to audit), `errand` (requests that are only for git), `classify` | — |
| `magi-backends` | `process` (`Job`: environment without keys, extra variables, process group, time limit, interruption, bounded output, private folder), one file per CLI (`claude`, `codex`, `agy`, `ollama`, `custom`) with pure `argv()` and `parse()`, `Tools` (none, the web alone, read, write in the folder), `cage` (bubblewrap cage for the CLIs that do not contain themselves and for the commands magi runs in a copy), `quota` (what is left of each plan, asked to the CLIs without calling a model), `spec` and `probe`; `Tokens`, what a call cost | `magi-text` |
| `magi-git` | git without hooks, fsmonitor or external diffs: `branch`, `status`, `toplevel`, `is_dirty`, `remote`; `worktree` (copy of the project as it is, its uncommitted state recorded as the starting commit; changed files, snapshot with an exact patch where unchanged moves are renames, marks to compare two moments of the work or go back to one, all-or-nothing apply, removal) | `magi-text` |
| `magi-shell` | the user's commands (captured or with the real terminal), interruption | `magi-router`, `magi-text` |
| `magi-config` | `Config` and its sections, `load()` (never from the current folder), `parse()`, default skills, warnings | `magi-backends`, `magi-text` |
| `magi-council` | nodes, votes and quorum; `calls` (fenced prompts), `mock`; `seele` (alarms on votes, answers and the work of missions; one-way ruling; the help to the user who decides); `engine` (assembly, conclusion of votes) | `magi-backends`, `magi-config`, `magi-router`, `magi-text` |
| `magi-angels` | `Angel` (from the configuration), `Agent`, `Crew`; `entrance` (what a request wants: the words, then METATRON's model held against them); `reading` (METATRON's model: unit, size, kind and difficulty of a request), `effort` (how long each archangel reasons), `advantage` (how well each node fits each archangel, who wins, by how much and why; the table), `casting` (the crew that comes out of the two; who answers a question), `recast` (the seats weighed again when a plan runs out, a shell is needed or a share was declined), `unit` (the seven units of the base: from the unit follow the course and the kinds allowed), `kind` (the 34 kinds of mission and the guess from the request's words), `choir` (what is known at startup: Metatron, models per node and archangel), `host` (the agents at work: cap, one writer at a time, tokens, `AgentEvent`), `stand_in` (SEELE's local model doing the work of a failed CLI: files in the prompt, whole-file blocks, commands in `cage::run_in`) | `magi-backends`, `magi-config`, `magi-council`, `magi-router`, `magi-text` |
| `magi-mission` | `Team` (nodes, choir, SEELE, configuration), `prepare`, `dispatch`, `run`, `Event` for whoever shows it, `Report`; `flow` (the course of a mission: make or test; rounds, troubles, SEELE), `inspect` (the course of an audit); `steer` and `needs` (what an archangel lacks, and what becomes of it: a question, a Uriel on the web, another hand on the pen); `inquiry` (questions, the command of a run, the steps of a goal: one archangel and no mission); `register` (what the archive knows of a project), `past` (the known problems in a new audit), `goal`, `misread`; `base` (magi on itself: where its source is, what its mistakes teach); `errand` (commit, push, a new remote: the commands, never run); `scout`, `plan`, `trial`, `review`, `audit` (the replies of Uriel, Gabriel, Remiel, Raguel), `wire` (the few words they use: one fact a line), `bench` (magi runs the tests in the cage, with the project's dependencies lent), `diff` (added lines per file, excerpts, numbered lines, statistics), `record` (a mission told in Markdown, part by part), `archive` (ids by kind and date, `report.md`, `diff.patch`, list and read back), `guide` (`MAGI.md`), `prompts`, `mock` | `magi-angels`, `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-router`, `magi-text` |
| `magi-app` | `App` and its modules: `editor`, `input` (with `Key`), `builtins`, `deliberation`, `entrance` (`??`, `:mission`, F5), `questions` (the answers, the commands found), `memory` (`:project`, `:goal`, `:missed`), `supervision`, `dispatch` (METATRON's table), `guide`, `copy` (the text on screen without the rest); `mission/` (`story`: every event as state and as a line of the activity, also for the commands without a TUI; `events`, `decide`, `shelf`); `view` (rows with semantic inks and a role: content, what was typed, magi's remarks) | `magi-angels`, `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-mission`, `magi-router`, `magi-shell`, `magi-text` |
| `magi-tui` | `input` (the keyboard in its own thread), `keys` (Crossterm → `Key`), `theme` (inks → colours), `meters` (video memory), `copy` (a text by itself on the terminal's own screen; OSC 52 for the clipboard), `ui` (views: `transcript`, `prompt`, `vote`, `mission` and its `pages`, `help`, `council` panel; `text` for wrapping, `widgets`, `glyphs` for the large kanji and SEELE's lettering), event loop, orderly exit on a signal | `magi-angels`, `magi-app`, `magi-backends`, `magi-council`, `magi-mission`, `magi-router`, `magi-shell` |
| `magi` | `main` (arguments, signals, assembly), `cli` (`--nodes`, `--vote`, `--missions`, `--project`, `--guide`), `cli/request` (`--ask`, what needs no mission), `cli/mission` (`--mission`, `--test`, `--audit`, `--base`, `--dispatch`) | the others, except `magi-shell` |

**Why the app does not know the graphics.** The app receives `Key` (not Crossterm events) and
describes what must be shown with `view::Row`: segments of text with an *ink* that tells the role
("error", "SEELE", "who is speaking"), not the colour. `magi-tui` turns the inks into the theme. So
the app is tested with simulated keys and without a terminal (`magi-app/tests/flows.rs`), and another
interface (web, GUI) could use it without touching it.

## The flows

**A command.** `magi_app` `input::submit` → `magi_router::classify` → built-in command (`builtins`,
only if the line is a single command) or, without risk, `magi_shell::spawn_captured` → cleaned lines
(`ShellEvent::Out`) → transcript.

**METATRON alone.** `:dispatch …` → a thread with `magi_mission::dispatch` (step 1 of a mission, on the
project's file names) → `dispatch::rows` in the transcript, and on the command line the mission that would
start.

**Copying.** F4 or `:copy` → `App::plain`: the transcript without magi's remarks, a vote, or a page of the
mission as Markdown (the diff as a patch), cleaned with `magi_text::plain` → `App::pending_copy` → the
event loop leaves its screen and `magi_tui::copy::show` prints the text on the terminal's own; `y` sends
the last answer to the clipboard. Nothing keeps running afterwards.

**A `??` request.** `App::enter` → `magi_angels::at_once` (words without doubt) or a thread with
`magi_angels::enter` (METATRON, then `Want::checked`) → `App::go`:

- *an answer*: a thread with `magi_mission::inquiry::answer`: `casting::answerer` says who, the project is
  copied without credentials (or the node goes on the web with the question alone) → `questions::on_answer`
  cleans, shows, extracts the suggestion (`engine::suggestion`) → `seele::answer_alarms` → if an alarm fires
  the suggestion is held until `seele::review` has ruled; then `seele::help` may offer another command (`seele::helps` tells when);
- *a program to start*: `inquiry::command` → `questions::on_found` puts the command on the line;
- *go on*: `Register::onward`, no model;
- *work*: a mission, after a yes if only the model says so (`Entry::doubtful`).

**A risky command.** `deliberation::start_deliberation` → three threads with
`magi_council::deliberate` (fenced data, redacted for the cloud) → `engine::conclude` (outcome, safer
proposal, alarms) → if needed, `seele::review` in a thread → `seele::settle` (a failure becomes a
veto) → `engine::runs_automatically` decides whether it runs; otherwise the user decides.
`seele::help` looks for a safer command either way. Only a pending vote offers it for selection.

**A mission.** `:mission …` → `magi_router::classify` (the text stays whole, no lexer) →
`mission::start_mission` (with `guide::Guide::brief` when the project's `MAGI.md` is approved: the
archangels get the request and the guide, Metatron and SEELE a short form; and with `Brief::remembering`, what
is remembered) → thread with
`magi_mission::prepare` (copy of the project as it is in
`~/.local/state/magi/missions`) and `magi_mission::run`:

1. `casting::cast`: `reading::read` (METATRON's model, or the words of the request) says course, size,
   kind and difficulty (which sets the effort), while `quota::read` asks the CLIs what is left of the plans; `advantage` weighs every node for
   every archangel, and the winners are the crew (no Uriel when `Request::explored`: the folder is empty, or
   the request names an earlier mission, whose results come along);
2. **to make**: the Uriels read the copy side by side (`Host::together`, `Tools::Read`), each with its own
   focus, and return a `Finding`; on a large request Gabriel returns a `Plan` of one or more parts; Michael
   works in the copy with `Tools::Edit`, one part after the other, while a second thread sends the changed files
   (`Event::Files`); Remiel writes the missing tests and says how to run them, `bench` runs them and the
   result goes in the `Trial`; the Raguels review the same `Snapshot` side by side. If something that matters
   is wrong (`Trial::to_fix`) or the strictest `Review` is not an approval, Raphael fixes, with a `Note` on the
   work so far (`note`: what changed, what was said, what to open first), and only what changed is reviewed again;
3. **to test**: Remiel uses the thing and writes the tests, `bench` runs them, a Raguel checks the report;
4. **to audit**: the Raguels share out the project (`audit::shares`), `Audit::gather` puts the same finding
   of two of them together, `Audit::duties` gives each finding to somebody else to check;
5. between one phase and the next `steer` looks: `provide` settles what somebody lacks (`Event::Asks` waits for the
   user's answer), `look_again` reads the plans again and moves the seats not yet taken. When the user asks for one more
   round, `magi_mission::again` goes on from the report and the copy;
6. everything that went wrong on the way is a *trouble*; `seele::work_alarms` on the diff and the troubles →
   if an alarm fires, `seele::review` with `Subject::Mission`. After a veto `Flow::correct` has SEELE's local model
   correct the copy, and `Flow::close` keeps that or rewinds it (`Event::HelpLeftOut`);
   on a passed alarm or where it cannot correct the work, `Flow::advise` adds advice to the ruling (`Event::Advised`).

`magi_app::Mission::take` turns the `Event`s into the state and the activity of the mission, for the view
and for `magi --mission`; the `Report` waits for the user:
`Worktree::apply` (a check, then files only, no commit), `keep` or `remove`. Cancelling (`x x`, or
leaving) stops the CLI with its process group and removes the copy.

The same `engine` functions serve `magi --ask` and `magi --vote`, and `magi_mission::run` serves
`magi --mission`: the interfaces cannot decide differently.

## Where to extend it

- **A new CLI**: a file in `magi-backends/src/` with `argv()`, `parse()` and `complete()`, an entry in
  `Backend` and in `spec::Spec`. The tests of `argv()` and `parse()` do not need the CLI.
- **A new risk rule**: a branch in `magi-router/src/risk.rs` (`simple`, `git`, `find`) and a case in
  the tests `known_bypasses_are_caught` or `network_scripts_and_remote_deletes`.
- **A new alarm for SEELE**: an entry in `magi_config::Trigger` (it becomes configurable, with its
  label), the detection in `magi_council::seele` and the model-free rule in
  `seele::review::rules_only`.
- **A built-in command**: a branch in `magi-app/src/builtins.rs`.
- **A rule about who does what**: `Scales::weigh` in `magi-angels/src/advantage.rs`: points with their
  reason, which the table shows, or a closed seat (`Bar`).
- **How long an archangel reasons**: `Difficulty::effort` in `magi-angels/src/effort.rs`.
- **How many agents a size deserves**: `casting::settle`.
- **What whoever takes over the work is told**: `magi-mission/src/note.rs`; the words come from `SUMMARY` in `prompts.rs`.
- **What is worth a note**: `REMEMBER` in `magi-mission/src/prompts.rs`; how many, how long and which go along with a
  request: `memory.rs`.
- **A new use besides make, test and audit**: an entry in `magi_router::Course` with its words, its crew in
  `casting::settle`, its steps in `flow::run`, its row in `ui/mission.rs` (`path`).
- **Something else that wakes SEELE as trouble**: a line with `Flow::trouble` where it goes wrong.
- **How the tests of another language are recognised**: `magi-mission/src/bench.rs` (the lines worth
  showing, the folders of dependencies lent to the cage).
- **A new archangel**: an entry in `magi_config::Angel` (name, trade, whether it writes) and its seat in
  `[angels]`, a persona in `magi-angels`, its place in `Crew` and `settle`, then its prompt and its step
  in `flow`. `Host` already gives it its turn on the files.
- **What the words of a request say**: `magi-router/src/words.rs` (the lists) and `want.rs` (how they weigh), with the request added to `phrases.tsv`: a test tries
  every one of them against every answer a model could give, and fails if work starts that nobody asked for.
- **Something else an archangel may lack**: `Lack` in `magi-mission/src/needs.rs`, and what is done about it in
  `steer::provide`.
- **What a model is good at**: `default_skill` in `magi-config`, or `[skills]` for the user; the numbers and
  their sources are in [SKILLS.md](SKILLS.md).
- **A view of the TUI**: a file in `magi-tui/src/ui/` and a branch in `ui::draw`; the
  `…_draws_at_every_size` tests try it from 30×8 to 220×60.
- **A new writer for missions**: the option for `Tools::Edit` in the CLI's `argv()` and an entry in
  `Backend::can_edit`, but only after a real test that the CLI does not write outside the folder (see
  SECURITY.md, S16 and S24: agy did not pass it).
- **A new alarm on the code of missions**: an entry in `Trigger`, the detection in
  `seele::work_alarms` (the sensitive paths are in `magi-router/src/paths.rs`, deletions in `wipe.rs`) and the rule in
  `rules_only` for `Subject::Mission`.
- **Another interface**: a new crate at layer 6 that uses `magi-app` (keys → `Key`, `Row` → its own
  drawing), plus a line in `architecture.rs`.
- **A new crate**: a line in `LAYERS` of `architecture.rs`, otherwise the test fails.

## Commands

```sh
cargo test --workspace                  # every test (no calls to the models)
cargo test -p magi-router               # a single crate
cargo clippy --workspace --all-targets  # lints, tests included
cargo run --release                     # the shell
```

## Tests

| Level | Where | What |
|---|---|---|
| unit | `#[cfg(test)]` in every crate | lexer, risk, redaction, quorum, routing, casting, adapters, editor, rows and keys |
| processes | `magi-backends`, `magi-shell` | keys removed, group killed (on time-out and on request), bounded output, private folder, cage, clean lines |
| git | `magi-git` | working copies on real repositories: hooks never run, the copy's `.git` file ignored, all-or-nothing apply, non-UTF-8 bytes, binaries and links |
| archangels | `magi-angels` | how a request is read; the advantage by skill, kind, plan and rules; crews by course and size; models per node; readers up to the cap, a writer always alone |
| entrance | `magi-router`, `magi-angels` | 215 requests in two languages: sure words are never wrong, no reading starts work that nobody asked for, pasted text does not count |
| missions | `magi-mission` | whole demo missions (to make with a fix, to test, to audit), tests run in the cage and told apart from old failures, the strictest reviewer counts, findings checked by another auditor, cancellation without leftovers, troubles that wake SEELE |
| flows | `magi-app/tests/flows.rs` | the whole app with simulated keys and a demo council: `cd`, vote, `s`, Esc, Tab, missions (`a`, pages, double `x`, Esc, F3, double Ctrl+D), a test and an audit that end in their report, `:dispatch`, the text to copy, pasted text, mode of the line |
| views | `magi-tui` (`TestBackend`) | every view at nine terminal sizes, the outcome of a vote always visible, colour contrast ≥ 4.5:1 |
| binary | `magi/tests/cli.rs`, `magi/src/main.rs` | configuration in the current folder ignored, `--vote` that does not run, escapes cleaned, `--mission` that applies only when told, a scripted `claude` that shows who gets the note, `--test` and `--audit` that print a report, `--dispatch` that starts nothing, safety refusals explained, the manual with every option and every command; in a terminal of its own (`script`): magi leaves when it is closed, the copy view shows the text alone |
| architecture | `magi/tests/architecture.rs` | layers, allowed libraries, the dependency graph of this file |
| TUI | virtual terminal (pyte), by hand | keys, views, SEELE, with the real CLIs |
| real | by hand | one call per CLI after every change to the adapters; containment of every CLI; a complete mission |

The automatic tests never call a model: they use `mock`, system programs and configurations written
for the purpose.

## Structural analysis: how it was and what changed

| Problem | Effect | Fix |
|---|---|---|
| a single crate: the layers were a convention | nothing stopped a low module from using a high one | separate crates; the compiler and an architecture test enforce the layers |
| the app built Ratatui lines and read Crossterm keys | the app could not be tested without a terminal, nor the interface replaced | `view::Row` with semantic inks and `Key`; the graphics only in `magi-tui` |
| `app.rs` of 918 lines: line editor, built-ins, votes, SEELE, questions, style | every change touched everything; the editor was not testable | modules by responsibility; `LineEditor` on its own, with tests |
| the logic of questions and votes was duplicated between the TUI and `--ask`/`--vote` | the two paths could diverge (and did: `--ask` extracted the suggestion in another way) | `engine`: shared, tested decisions |
| `shell` (low layer) depended on the app's messages | circular dependency between layers | `ShellEvent` and an `Emit` function passed by the caller |
| processes, four adapters and parsing in one file | no test possible without the CLIs installed | one file per CLI with pure `argv()`/`parse()` |
| router based on splitting at spaces, with classification, privacy and complexity inside | easy to get around (see SECURITY.md, S3), hard to extend | `magi-router`: `lexer`, `risk`, `privacy` |
| backends as strings, skipped silently when wrong | a typo changed the model without warning | `Spec` with `FromStr` and warnings at startup |
| external text shown as it was in several places | escapes and control characters reached the terminal | a single place: `magi_text::clean` |

| Measure | Before | After |
|---|---|---|
| crates | 1 | 9 → 11 with the missions → 12 with the archangels |
| source files | 10 | 43 → 98 → 113 (plus 3 integration test files) |
| largest file | 918 lines (`app.rs`) about 880 lines (`magi-mission/src/lib.rs`), 730 without tests (`magi-config/src/lib.rs`) |
| tests | 20 | 89 → 295 → 375 |
| clippy warnings | 0 | 0 (tests included) |

**With the missions.** git left `magi-shell` (which now only runs the user's commands) and became
`magi-git`, because working copies are a security boundary and deserve a single place. Calls to the
CLIs have an explicit level of access (`Tools`) and can be interrupted; the flow of a mission lives in
its own crate, above the council, shared by the TUI and `--mission`.
