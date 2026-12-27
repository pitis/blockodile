---
type: architecture
project: blockodile
tags: [autopilot, cli, desktop, automations, schedule]
created: 2026-12-15
updated: 2026-12-27
sources:
  [
    autopilot.sh,
    hooks/protect-autopilot.sh,
    prompts/automation.md,
    test/run.sh,
    apps/cli/src/commands/agent.ts,
    apps/desktop/src/automations.rs,
    apps/desktop/src/model.rs,
  ]
---

# Automations: a prompt of yours on a schedule

Ticket #48. The engine owns all of it (`autopilot.sh automation …`); `blockodile automation` passes
through like `usage` ([[wiki/architecture/cli|the CLI]]) and the window's Automations page calls the
same commands and keeps nothing of its own.

## What one is

A folder per automation in `AUTOS` = `<the config's folder>/automations/<id>/` (installed:
`~/.config/blockodile/automations/`; a repo copy: `./automations/`, git-ignored; tests: a scratch
folder). The id is the name, lowercased, other characters to `-`, 40 at most.

- `automation.json`: `name`, `description`, `project` (one of `REPOS`), `schedule` (as typed),
  `model`, `state` (`active` | `paused`), `pausedWhy`, `fails`, `checked` (epoch seconds: when the
  tick last looked).
- `instructions.md`: the prompt, read at the start of every run. `reports/`: one file per run.
  `memory/`: what a run leaves for the next. `runs.jsonl`: one line per ended run (started,
  finished, status, cost, note, by, report).

Beside the config, not in the state folder: they are the owner's settings, and a cleared state
must not lose them. `agent install --from <folder>` copies `<folder>/automations/` beside the
installed config, never over one that is there (`cpSync` with `force: false`), and says so.

`auto_ids` lists only folders whose name is an id. A record the engine can't run (`auto_broken`: not
JSON or without a name, a schedule it can't read, a state that is neither of the two) is left alone
by the tick, said once per reason (`auto_say`: the log and a notice; `$STATE/automation-<id>.said`),
and listed with `state: "broken"` and why. A history line that isn't a run (`RUN_LINE`) is skipped.

## The schedule

`schedule_cron` turns the typed schedule into five cron fields: cron as typed, or `hourly`, `daily`
(`every day`), `weekdays` (`every weekday`), `every <weekday>`, with `at 9am` / `at 5:30pm` / `at
17:00` after any but `hourly`; no time is 09:00. Anything else is refused with `SCHEDULE_HELP`,
which lists these. `cron_parse` accepts numbers, `*`, lists, ranges and steps (weekday 0-7; names
are not accepted), and cron's rule that a day of month and a weekday both set match either.
`cron_next <cron> <after>` walks forward by day, then hour and minute, in **the Mac's local time**
(bash's `printf '%(…)T'`), four years at most: an impossible date (`0 0 31 2 *`) is refused when
saved. Shown back by `automation check "<schedule>"` (cron fields and the next three runs), which
the window's form calls when the Schedule field is left.

- **Trap, DST.** A time in the hour that repeats in autumn comes twice; one in the hour skipped in
  spring isn't run that day (a `shortcut:` comment in the engine). The tests pin
  `TZ=Europe/Bucharest` and a March night.
- `AUTOPILOT_NOW` (epoch seconds) is the tests' clock: `epoch` reads it.

## When a run starts

`enqueue_automations`, in `tick` only (so nothing is due while the agent is stopped: `tick` returns
at `PAUSED`): for each active automation that isn't broken, if `cron_next(cron, .checked) <= now`,
`.checked = now` is written first and then one run is queued (`auto_queue`). Three missed times are
one run. `resume` and a schedule `edit` set `.checked = now`: what was missed while paused is not
made up. Before queueing it pauses one whose project left `REPOS` (`auto_homeless`: "its project …
isn't one of your projects anymore", which is what Remove project leaves) and one whose
instructions are empty.

`auto_queue` answers 1 while its last run is queued, running, paused in the Queue or **blocked**
(logged, nothing queued), and 2 when the item couldn't be written: then `.checked` goes back to
what it was, so the run is due again at the next tick, and Run now says "couldn't queue a run".
A blocked run holds the schedule because its item holds the question and the owner's reply: a new
run would replace both and meet the same question. Cancel, skip or an answer lets it go on.

- **Trap, `put_file`.** It took its lock in a loop with no end: an automation folder that can't be
  written (read-only, or deleted under a tick) hung the tick, and the agent with it. It now gives
  up (three looks with no lock to wait for, or 200 tries), logs, and returns 1; callers that must
  not go on check it.

A run is the item `automation-<id>` (kind `automation`, `repo` the project, `title` the name, `by`
`schedule` or `you`), replaced at each run, in a lane of its own with one at a time (`max_for
automation`), dispatched by `tick` and `continue_queue`. `automation run <id>` queues it `manual`,
so it starts while the agent is off, as ▶ Start does. It is not screened: the instructions are the
owner's own file. `work` picks `reports/<YYYY-MM-DD-HHMM>.md` (a `-2` suffix if taken) and
`prompts/automation.md` names the [[wiki/architecture/disk-use|selected checkout]], the folder and that file. The
model is the automation's own, else `run_model`'s usual answer; there is no `automation=` pair in
`runModelByKind`. Everything else is an item's: the Herdr tab, the policy hook, `runMinutes`, the
`usage.jsonl` line ([[wiki/architecture/usage|Usage]]).

`auto_ended` (from `finalize`, `reap`, `cancel` of a running item, and `work`'s early failures)
appends the history line, with the report only if the run wrote it, and counts: `failed` adds to
`fails`, `done` resets it, `blocked`, `behind` and `cancelled` do neither. At 5, if it is still
active, it sets `state: paused` and `pausedWhy: "Paused itself after 5 failed runs in a row. The
last: <the run's note>"`, puts the same words in the item's note, and notifies once (`auto_pause`
notifies only when its own write did the pausing, so one you paused yourself keeps your pause and
sends nothing).

The state `list` shows: `broken`; else `paused` (the record's, with why); else `held` (its run
paused in the Queue, with why: shown as Paused, with Pause and no Resume, since resuming the record
would reset its count and drop a due time); else `blocked` from the item's status ("Its last run waits for your answer"); else `failed`
when the last history line failed; else `active`. Paused, blocked and broken have no next run.

`progress` (the Queue's step bar) reads only the current run's log for an automation: its item has
one id for every run, so the older logs beside it are other runs.

## What a run may touch

By what holds each (README "Safety" says the same to the owner):

- **The engine.** `automation add|edit|run|pause|resume|remove` exits 1 when one of the calling
  process's parents (`ps -o ppid=`, from `$$` up) is a running item's recorded `.pid` (its Herdr
  tab's process, which the run's agent descends from: `auto_owner`, which sets `AUTO_OWNER` or
  `RUN_ABOVE`), and when `BLOCKODILE_RUN` is set (`blockodile` passes the environment on, pinned
  by a Vitest). A run's process can't unset its parents; one started detached (launchd adopts it)
  isn't found, a `shortcut:` comment. The denied tools name the same six; `list`, `log`,
  `starters` and `check` stay open to a run.
- **A click to resume.** `resume` of one whose `pausedWhy` is `AUTO_CHANGED` or "Paused until
  you've read its instructions" goes through `dialog_approves`, as approve does; other resumes are
  one step.
- **The engine, after the fact: the backstop** (`auto_snap`, `auto_changed`, `auto_resnap`;
  `$STATE/autosums.d/<run id>`). Each run keeps its own note, written when it starts: a line per
  automation (its id, a hash of `instructions.md` plus the record without `checked` and `fails`,
  a hash of `[state, pausedWhy]`, a hash of `memory/`: NUL-separated names of files and folders,
  each file's size and contents, or `odd` when it holds a link or anything else), and a `~<id>`
  line per automation whose run is going beside it; an automation's run adds its `~<id>` to the
  notes of the runs already going. Notes of runs no longer going are dropped at the next start.
  At the run's end (finalize, reap, cancel or pause of a running item) each automation that
  differs from its note, or a new one that isn't paused, is paused with `AUTO_CHANGED` ("it
  changed while a run was going (its instructions, its record or its memory): read them, then
  Resume") and one notice; memory is left out for the run's own automation and the `~` ones (a
  hash can't tell their own run's writes from this run's). The note is removed; no run's end
  touches another's note. The engine's own state writes (`auto_pause`, `automation pause`,
  `resume`) rewrite that automation's state hash in every note (`auto_resnap`): a pause always, a
  resume only after `auto_owner`. **Its cost:** the owner's own edit (the file, its memory, or
  `automation edit`) while any run is going pauses that automation too. **Not covered:**
  `reports/`, `runs.jsonl`; a Bash write by one run into the memory of an automation whose own run
  overlaps it.
- **Before a queued run starts** (`auto_held`, in `work()` before the instructions are read): not
  when the automation is broken, paused (a Run now of yours goes on, unless it was paused for
  `AUTO_CHANGED`), or its definition hash differs from a going run's note. The item ends
  `cancelled`, "Not started: …".
- **By path** (`hooks/protect-autopilot.sh`). `Edit`/`Write` under `AUTOS` only into
  `<own id>/reports/` and `<own id>/memory/`, where the id is `BLOCKODILE_RUN`'s
  (`automation-<id>`): another automation's folder, and all of it for a ticket's run or a session
  that is no run, is refused. Every path the hook compares is the real path in small letters
  (`low`, `tr`: bash 3.2, ASCII only), so `reports/../instructions.md`, `AUTOMATIONS/…` and
  `CONFIG.ENV` are what they point at (this also closes #53 for the config, the state and the
  engine's folder). With no `python3` and no folder yet, the path falls back to the config's
  folder plus `automations`, instead of empty. An odd `memory/` is `broken` (`auto_broken`): no
  run, Run now refused.
- **By text only.** A Bash command naming the folder with a writing word is refused, as for the
  state folder, and so is one run from inside it (the hook adds the folder to the text it reads
  when the cwd is under it). The rules on names read `norm`: the command with line
  continuations, `$'…'` (through `printf %b`, `\c` taken out first), quotes and backslashes
  undone. Of `automation`, only `list`, `log`, `starters` and `check` pass; a word starting with
  `$` or a backtick before `automation` is refused; so is a command naming `BLOCKODILE_RUN` with
  `unset`, `env -u`/`--unset` or an assignment, `env -i`, `env -` or `exec -c` before
  `blockodile`/`autopilot`, and `env` alone. **This narrows but can't fully stop a determined
  run:** Bash can always reach a file or the engine another way (a script written with Write, a
  path or a command built at run time), which is why the checks in the engine are the guard.
  Its cost: a run's `rg "blockodile automation" README.md` is refused too.

A run is started with `--add-dir <its folder>`, since the folder is outside the workspace it runs
in. **Not confirmed by a real run:** that the report is then written without a permission prompt;
the tests use the fake agent.

## Starters

`prompts/starter-<key>.md`: a header (`name:`, `schedule:`, `description:`), a blank line, the
prompt. `digest`, `code-health`, `wiki`, `ci-triage`, `coverage`. `automation add --starter <key>
--project <repo>` copies the prompt into `instructions.md`; `--name` and `--schedule` override the
header's. One made from a starter is added **paused** ("Paused until you've read its
instructions"): the ticket asks for a prompt you can edit before it is live, and the window has no
editor, so the page that opens shows the prompt with Edit instructions and Resume. Being under
`prompts/`, `blockodile apply` installs them and the guards hash them.

## The window

`apps/desktop/src/automations.rs`, `Page::Automations`, opened by the sidebar's Automations button
beside Usage or ⌘K Automations ([[wiki/architecture/desktop-sidebar|the sidebar]]). Three views:

- **The list** (`automation list --json`): name, state and why (Paused and Blocked amber, Failed
  and Broken red), project, schedule, next run, last run; Run now (no handler while a run is going or held in the Queue,
  blocked or broken), Pause/Resume (not on a broken one), Delete (a second click on "Delete for
  good?": it removes reports and memory). It is read again when the window's own poll sees an
  automation's run start or end (`model::runs_moved`, in `apply`). A read that fails with the
  engine's usage text says "The installed agent is older than this window: run blockodile apply"
  (`read_error`).
- **New automation**: Start from (Empty or a starter, from `automation starters --json`), then
  Name, Project (typed, or one of `repos`' buttons), Schedule, Model, typed with
  `project_page::type_key` (Tab next field, ↵ create; `FIELDS` is the table of labels and hints,
  `Form::text` what's typed in each). Create runs `automation add` with each value as its own
  argument and opens the new one's page.
- **One automation**: its facts, its `instructions.md` (read from its folder, shown read-only), its
  runs (`automation log <id> --json`: when, status, how long, cost, by, note, Open report), the
  same three buttons and Edit instructions. Edit instructions and Open report hand the file to
  macOS (`open_with_system`), only `instructions.md` or a `.md` directly in `reports/`, and never a
  symlink (`may_open`). The window has no text editor of its own; name, schedule and model are
  changed with `blockodile automation edit`.

The page's shell, header row, scrolling body, Done, small print and "Reading… / error" line are
`main.rs`'s `page`, `page_header`, `page_body`, `done_button`, `page_note`, `page_line` and
`unread`, shared with Usage.

**Lanes in the window** (`model::in_lane`, `lane_room`, `next_fits`, `held`): an automation's run
is in neither the tickets' nor the reviews' lane, so "Tickets at once" doesn't count it; the
menu bar panel lists it on its Tickets tab all the same (`model::on_tab`); its own lane is of one ("Waiting: 1 of 1 running · automations
at once").

- **The keys the window reads** are pinned in `test/run.sh` (`list --json`, `log --json`): rename
  one there and in `automations.rs` together.

## Not built

Triggers other than a schedule, shared automations, a dashboard per run (out of the ticket).
While `config.env` or the settings are untrusted, `automation`
commands are refused like the others.
