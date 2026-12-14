---
type: decision
project: blockodile
tags: [desktop, autopilot, guards, safety]
created: 2026-11-07
updated: 2026-12-14
sources:
  [
    autopilot.sh,
    apps/desktop/src/model.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/bar_panel.rs,
    apps/desktop/src/settings_view.rs,
    test/run.sh,
  ]
---

# Autopilot's approval happens in the window (2026-11-07)

**Status:** built.

Told to paste `trust-guards` into a terminal before ▶ Start could run, the owner asked "why do i even
have to run this?", then "the idea of blockodile is to have a list of what is accepted and what is
not", and chose: "make the approval happen in the window first". What needs a person is an item with
Approve in the window, not a command.

## What changed

- **The window asks.** `autopilot.sh json` reports `guards`: what changed since the last approval, or
  `fresh` when there's no manifest, and their sum. While something waits, a strip under the title bar
  and the first row of the panel's Needs you say all of it, with **Approve**. A first run on a machine
  needs no terminal either.
- **Settings → Autopilot lost its Copy the trust command row.**
- **The window starts no work while an approval waits** (`Action::waits_for_approval`, and the at-once
  chips hold their `_continue`). Stop and Skip still go, as autopilot.sh's own refusal lets them
  through. A scheduled check can still open a run's tab, but `work` checks the hashes first now, so an
  unapproved change never reaches the tracker or a model: it used to pay for the screening and move the
  ticket, then stop.

## Why this reverses "the window never trusts"

The window used to copy the command and never run it, because `trust-guards` trusts every guarded file
at once and a run can write some of them: one click could approve a change nobody saw. Now:

- The strip names every changed file, uncut, with characters that could hide part of a name escaped. A
  first approval names the kinds it covers, not each file.
- Approve sends the sum of what the strip **first** showed, kept across the 2 s reads
  (`model::approving`): the list reads the same when a file on it changes again, so following the newest
  sum would approve a version nobody saw. `trust-guards <sum>` refuses a mismatch ("changed again"), and
  the next click takes up what's there. It writes the same read it compared, or an edit landing between
  the two would be trusted.
- Trusted settings that went or broke say so: approving runs Autopilot without them, denied tools
  included (`guards.dropped`). Worded as a plain change, this loosening would be one unread click away.

## What it doesn't protect against (open)

In the window, the button is the only route. **Outside it, code running as the owner can approve
itself:** the `Bash(*trust-guards*)` denial and the hook read a command's text, so
`t=trust-; autopilot.sh ${t}guards` passes both (the hook tested in review; not tried in a real
run), and a web module's `shell.run` can call it. So the hashes catch mistakes and most attacks, not a
determined run as the owner's own macOS user: stopping one needs a manifest that user can't write, or runs
under another.

`autopilot.sh` is also both a guard file and what reports on them, so a tampered one can list anything.

## Left as they are

- **Autopilot stays off after an approval.** A change switches it off (`PAUSED`), and nothing records
  whether you or the change did, so Approve can't tell whether to turn it back on. Turning it on starts
  work, which an approval didn't ask for. It says so, and the switch is beside it.
- **The hashes stay.** Blockodile's rules could take over what a run may do, but they're read from a
  command's text before it runs and can't see what a script it starts does; the hashes look at the
  files. The rules aren't installed on the owner's Mac yet either. The owner's next direction, not built:
  ask only when a change wasn't theirs, so a setting saved in the window wouldn't need the click. An app
  update is the hard case: Autopilot can't yet tell it from a run's edit.
- **`trust-guards` in a terminal** still works, for a machine with no window.
- **Since #34, an install you run asks then:** `blockodile apply` in a terminal shows the guard files it
  changed in the same dialog (`trust-guards --ask`), so the next run isn't held
  ([[wiki/decisions/2026-12-14-own-text-and-install-approval|own text and install approval]]).
- **It names files, not what changed in them:** the manifest holds hashes, so there's no old version to
  compare with.
- **`json` costs more on each 2 s read:** about 176 ms of wall time against 110, 9% of a core against 5%
  (measured in review, 20 runs each on scratch copies with no items). Most of it is `shasum` starting, which
  `sha256sum` would cut, but that isn't on the PATH the engine sets.

## Trap: a test build's state folder

`AUTOPILOT_STATE` doesn't reach a Herdr tab: `via_herdr` and `start` type the command into a login
shell, which never saw it. A test build given its own state folder reads the board fine, then ▶ Start's
tab looks in `<autopilot>/.state`, finds nothing trusted, refuses and closes, leaving the item queued
with no error (the owner hit this while testing). Test from a worktree's own `.state` instead.

## Unverified

How the strip looks: this shell can't capture the window, so only the owner has seen it. Their click on
Approve worked (`guards trusted` in the log, 2026-11-07 13:53). A real ▶ Start run after it. Approve
clearing the strip at once, and the at-once chips holding back, have no test: they're in `act` and
`set_at_once`, which need the running window.
