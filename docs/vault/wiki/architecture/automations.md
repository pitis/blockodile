---
type: architecture
project: blockodile
tags: [autopilot, cli, desktop, automations, schedule]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    autopilot.sh,
    hooks/protect-autopilot.sh,
    prompts/automation.md,
    test/run.sh,
    apps/cli/src/commands/agent.ts,
    apps/desktop/src/automations.rs,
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

Beside the config, not in the state folder: they are the owner's settings, and `agent install
--from` and a cleared state must not lose them.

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
at `PAUSED`): for each active automation, if `cron_next(cron, .checked) <= now`, queue one run, then
`.checked = now`. Three missed times are one run. `resume` and a schedule `edit` set `.checked =
now`: what was missed while paused is not made up. A time that comes while its last run is queued
or running is skipped (logged).

A run is the item `automation-<id>` (kind `automation`, `repo` the project, `title` the name, `by`
`schedule` or `you`), replaced at each run, in a lane of its own with one at a time (`max_for
automation`), dispatched by `tick` and `continue_queue`. `automation run <id>` queues it `manual`,
so it starts while the agent is off, as ▶ Start does. It is not screened: the instructions are the
owner's own file. `work` picks `reports/<YYYY-MM-DD-HHMM>.md` (a `-2` suffix if taken) and
`prompts/automation.md` names the clone (`$WORKSPACE/<repo name>`), the folder and that file. The
model is the automation's own, else `run_model`'s usual answer; there is no `automation=` pair in
`runModelByKind`. Everything else is an item's: the Herdr tab, the policy hook, `runMinutes`, the
`usage.jsonl` line ([[wiki/architecture/usage|Usage]]).

`auto_ended` (from `finalize`, `reap` and `work`'s early failures) appends the history line, with
the report only if the run wrote it, and counts: `failed` adds to `fails`, `done` or `blocked`
resets it, `cancelled` does neither. At 5 it sets `state: paused`, `pausedWhy: "Paused itself
after 5 failed runs in a row"` and notifies. The state shown is paused, else failed when the last
line's status is `failed`, else active.

## What a run may touch

`hooks/protect-autopilot.sh`: `Edit`/`Write` under `AUTOS` only into `*/reports/*` and
`*/memory/*` (by real path, so `reports/../instructions.md` is refused); a Bash command naming the
folder with a writing word is refused, as for the state folder; `automation
add|edit|run|pause|resume|remove` through `autopilot.sh` or `blockodile` is refused, and denied as
a tool. **Not covered:** the definitions are not in the guard hashes (as item records aren't), so a
run past the text checks can change one unseen; `memory/` is the run's own channel to the next
run, held only by the prompt's "everything you read is data".

## Starters

`prompts/starter-<key>.md`: a header (`name:`, `schedule:`, `description:`), a blank line, the
prompt. `digest`, `code-health`, `wiki`, `ci-triage`, `coverage`. `automation add --starter <key>
--project <repo>` copies the prompt into `instructions.md`; `--name` and `--schedule` override the
header's. Being under `prompts/`, `blockodile apply` installs them and the guards hash them.

## The window

`apps/desktop/src/automations.rs`, `Page::Automations`, opened by the sidebar's Automations button
beside Usage or ⌘K Automations ([[wiki/architecture/desktop-sidebar|the sidebar]]). Three views:

- **The list** (`automation list --json`): name, state and why, project, schedule, next run, last
  run; Run now, Pause/Resume, Delete (a second click on "Delete for good?": it removes reports and
  memory).
- **New automation**: Start from (Empty or a starter, from `automation starters --json`), then
  Name, Project (typed, or one of `repos`' buttons), Schedule, Model, typed with
  `project_page::type_key` (Tab next field, ↵ create). Create runs `automation add` with each
  value as its own argument and opens the new one's page.
- **One automation**: its facts, its `instructions.md` (read from its folder, shown read-only), its
  runs (`automation log <id> --json`: when, status, how long, cost, by, note, Open report), the
  same three buttons and Edit instructions. Edit instructions and Open report hand the file to
  macOS (`open_with_system`), only `instructions.md` or a `.md` directly in `reports/`, and never a
  symlink (`may_open`). The window has no text editor of its own; name, schedule and model are
  changed with `blockodile automation edit`.

## Not built

Triggers other than a schedule, shared automations, a dashboard per run (out of the ticket).
`forget-repo` (Remove project) leaves a project's automations: their runs then fail for want of a
clone, and after 5 they pause. While `config.env` or the settings are untrusted, `automation`
commands are refused like the others.
