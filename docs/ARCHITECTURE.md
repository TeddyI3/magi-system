# MAGI — architecture

## The workspace

MAGI is a Cargo workspace of twelve crates. Each one has a single job and may depend only on
crates of lower layers:

```
8  magi            binary: arguments, signals, assembly, --nodes / --ask / --vote / --mission
7  magi-tui        Ratatui and Crossterm: keys, theme, drawing, event loop
6  magi-app        shell state and events, with no graphics library
5  magi-mission    missions: working copy, exploration, plan, writing, tests, review, fixes, SEELE, decision, archive
4  magi-angels     the archangels: casting (who supplies each one), the agents at work, SEELE standing in for a failed CLI
3  magi-council    council, SEELE, engine (the shared decisions)
2  magi-config     magi.toml: schema, loading, warnings
1  magi-backends   the models' CLIs as processes   ·  magi-shell  the user's commands  ·  magi-git  git and working copies
0  magi-text       cleaning, fences, identifiers   ·  magi-router  lexer, risk, privacy, files that run by themselves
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
| Ratatui, Crossterm and Chrono only in `magi-tui` | `crates/magi/tests/architecture.rs` |
| no `unsafe` code (a single declared exception, in a test) | `unsafe_code = "deny"` for the whole workspace |

## Crate by crate

| Crate | Contents | Depends on |
|---|---|---|
| `magi-text` | `clean` (escapes and control characters removed), `fence` (fences for untrusted data), `ids` | — |
| `magi-router` | `lexer` (shell syntax), `risk` (destructive / irreversible), `privacy` (redaction, exfiltration, injection), `paths` (files that run by themselves), `cron` (the jobs a line schedules), `classify`, `complexity` | — |
| `magi-backends` | `process` (`Job`: environment without keys, extra variables, process group, time limit, interruption, bounded output, private folder), one file per CLI (`claude`, `codex`, `agy`, `ollama`, `custom`) with pure `argv()` and `parse()`, `Tools` (none, read, write in the folder), `cage` (bubblewrap cage for the CLIs that do not contain themselves), `spec` and `probe` | `magi-text` |
| `magi-git` | git without hooks, fsmonitor or external diffs: `branch`, `status`, `toplevel`, `is_dirty`; `worktree` (copy of the project as it is, its uncommitted state recorded as the starting commit; changed files, snapshot with an exact patch where unchanged moves are renames, all-or-nothing apply, removal) | `magi-text` |
| `magi-shell` | the user's commands (captured or with the real terminal), interruption | `magi-router`, `magi-text` |
| `magi-config` | `Config` and its sections, `load()` (never from the current folder), `parse()`, default skills, warnings | `magi-backends`, `magi-text` |
| `magi-council` | nodes, votes and quorum; `calls` (fenced prompts), `mock`; `seele` (alarms on votes, answers and the work of missions; one-way ruling); `engine` (assembly, questions, conclusion of votes) | `magi-backends`, `magi-config`, `magi-router`, `magi-text` |
| `magi-angels` | `Angel` (from the configuration), `Agent`, `Crew`; `casting` (Metatron, the dispatcher, proposes size, kind and nodes; `settle` applies the rules), `kind` (the 31 kinds of mission and the guess from the request's words), `choir` (what is known at startup: Metatron, models per node and archangel), `host` (the agents at work: cap, one writer at a time, `AgentEvent`), `stand_in` (SEELE's local model doing the work of a failed CLI: files in the prompt, whole-file blocks, commands in `cage::run_in`) | `magi-backends`, `magi-config`, `magi-council`, `magi-router`, `magi-text` |
| `magi-mission` | `Team` (nodes, choir, SEELE, configuration), `prepare`, `run`, `Event` for whoever shows it, `Report`; `flow` (the course: exploration, plan, rounds of writing, tests and review, progress of the files, SEELE); `scout`, `plan`, `trial`, `review` (the JSON replies of Uriel, Gabriel, Remiel, Raguel), `diff` (added lines per file, excerpts, numbered lines, statistics), `archive` (ids by kind and date, `report.md`, `diff.patch`, list and read back), `prompts`, `mock` | `magi-angels`, `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-router`, `magi-text` |
| `magi-app` | `App` and its modules: `editor`, `input` (with `Key`), `builtins`, `deliberation`, `questions`, `supervision`, `mission`; `view` (rows with semantic inks) | `magi-angels`, `magi-backends`, `magi-config`, `magi-council`, `magi-git`, `magi-mission`, `magi-router`, `magi-shell`, `magi-text` |
| `magi-tui` | `input` (the keyboard in its own thread), `keys` (Crossterm → `Key`), `theme` (inks → colours), `meters` (video memory), `ui` (views: `transcript`, `prompt`, `vote`, `mission`, `help`, `council` panel; `text` for wrapping, `widgets`, `glyphs` for the large kanji and SEELE's lettering), event loop, orderly exit on a signal | `magi-angels`, `magi-app`, `magi-backends`, `magi-council`, `magi-mission`, `magi-router`, `magi-shell` |
| `magi` | `main` (arguments, signals, assembly), `cli` (`--nodes`, `--ask`, `--vote`, `--mission`) | the others, except `magi-shell` |

**Why the app does not know the graphics.** The app receives `Key` (not Crossterm events) and
describes what must be shown with `view::Row`: segments of text with an *ink* that tells the role
("error", "SEELE", "who is speaking"), not the colour. `magi-tui` turns the inks into the theme. So
the app is tested with simulated keys and without a terminal (`magi-app/tests/flows.rs`), and another
interface (web, GUI) could use it without touching it.

## The flows

**A command.** `magi_app` `input::submit` → `magi_router::classify` → built-in command (`builtins`,
only if the line is a single command) or, without risk, `magi_shell::spawn_captured` → cleaned lines
(`ShellEvent::Out`) → transcript.

**A `??` question.** `engine::plan_question` picks who answers (complexity, secrets) and redacts for
the cloud → thread with `engine::answer` → `questions::on_answer` cleans, shows, extracts the
suggestion (`engine::suggestion`) → `seele::answer_alarms` → if an alarm fires the suggestion is held
until `seele::review` has ruled.

**A risky command.** `deliberation::start_deliberation` → three threads with
`magi_council::deliberate` (fenced data, redacted for the cloud) → `engine::conclude` (outcome, safer
proposal, alarms) → if needed, `seele::review` in a thread → `seele::settle` (a failure becomes a
veto) → `engine::runs_automatically` decides whether it runs; otherwise the user decides.

**A mission.** `:mission …` → `magi_router::classify` (the text stays whole, no lexer) →
`mission::start_mission` (with `guide::Guide::brief` when the project's `MAGI.md` is approved: the
archangels get the request and the guide, Metatron and SEELE a short form) → thread with
`magi_mission::prepare` (copy of the project as it is in
`~/.local/state/magi/missions`) and `magi_mission::run`:

1. `casting::cast` sizes the request and gives out the archangels;
2. the Uriels read the copy side by side (`Host::together`, `Tools::Read`), each with its own focus, and
   return a `Finding`;
3. Gabriel gets the findings and returns a `Plan` of one or more parts;
4. Michael works in the copy with `Tools::Edit`, one part after the other, while a second thread sends the
   changed files (`Event::Files`);
5. Remiel writes and runs the tests and returns a `Trial`; `Worktree::snapshot`; the Raguels review the
   same diff side by side;
6. if the tests fail or the strictest `Review` is not an approval, Raphael fixes and step 5 comes again;
7. `seele::work_alarms` on the diff → if an alarm fires, `seele::review` with `Subject::Mission`.

The `Event`s update the panel and the mission page; the `Report` waits for the user:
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
- **A rule about who does what**: `casting::settle` in `magi-angels`, which always has the last word on
  the model's proposal.
- **A new archangel**: an entry in `magi_config::Angel` (name, trade, whether it writes) and its seat in
  `[angels]`, a persona in `magi-angels`, its place in `Crew` and `settle`, then its prompt and its step
  in `flow`. `Host` already gives it its turn on the files.
- **What a model is good at**: `default_skill` in `magi-config`, or `[skills]` for the user.
- **A view of the TUI**: a file in `magi-tui/src/ui/` and a branch in `ui::draw`; the
  `…_draws_at_every_size` tests try it from 30×8 to 220×60.
- **A new writer for missions**: the option for `Tools::Edit` in the CLI's `argv()` and an entry in
  `Backend::can_edit`, but only after a real test that the CLI does not write outside the folder (see
  SECURITY.md, S16 and S24: agy did not pass it).
- **A new alarm on the code of missions**: an entry in `Trigger`, the detection in
  `seele::work_alarms` (the sensitive paths are in `magi-router/src/paths.rs`) and the rule in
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
| archangels | `magi-angels` | casting by size, skills and rules; models per node; readers up to the cap, a writer always alone |
| missions | `magi-mission` | a whole demo mission (eight agents in their order, with a fix), the strictest reviewer counts, cancellation without leftovers, SEELE on files that run by themselves, allowed writers |
| flows | `magi-app/tests/flows.rs` | the whole app with simulated keys and a demo council: `cd`, vote, `s`, Esc, Tab, missions (`a`, pages, double `x`, Esc, F3, double Ctrl+D), pasted text, mode of the line |
| views | `magi-tui` (`TestBackend`) | every view at nine terminal sizes, the outcome of a vote always visible, colour contrast ≥ 4.5:1 |
| binary | `magi/tests/cli.rs` | configuration in the current folder ignored, `--vote` that does not run, escapes cleaned, `--mission` that applies only when told, safety refusals explained, magi leaves when its terminal is closed |
| architecture | `magi/tests/architecture.rs` | layers and allowed libraries |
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
| source files | 10 | 43 → 68 (plus 3 integration test files) |
| largest file | 918 lines (`app.rs`) | about 720 lines (`magi-app/src/mission.rs`) |
| tests | 20 | 89 → 212 |
| clippy warnings | 0 | 0 (tests included) |

**With the missions.** git left `magi-shell` (which now only runs the user's commands) and became
`magi-git`, because working copies are a security boundary and deserve a single place. Calls to the
CLIs have an explicit level of access (`Tools`) and can be interrupted; the flow of a mission lives in
its own crate, above the council, shared by the TUI and `--mission`.
