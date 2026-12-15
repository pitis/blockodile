---
type: architecture
project: blockodile
tags: [desktop, welcome, first-run, health]
created: 2026-11-13
updated: 2026-12-09
sources:
  [
    apps/desktop/src/welcome.rs,
    apps/desktop/src/install.rs,
    apps/desktop/src/project_page.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/setup.rs,
    apps/desktop/src/rules.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/src/settings_view.rs,
    apps/desktop/src/model.rs,
    apps/cli/src/home.ts,
  ]
---

# The welcome guide

A first-run page in place of the blocks, like [[wiki/architecture/desktop-queue|the Queue
page]] (`Page::Welcome`). Its four steps: Herdr installed, Blockodile installed, a project added,
Autopilot set up. Three are the ones the owner agreed to, 2026-11-13 ("yes, those steps seem
good"); "Install Blockodile" came with
[[wiki/decisions/2026-12-06-brew-install|brew install]], 2026-12-09.

## When it shows

- **First run** (`welcome::first_run`): no `welcomed` file beside settings.json
  (`~/.config/blockodile/welcomed`, or beside `BLOCKODILE_SETTINGS`). The window opens on the guide
  and runs Health's check. Started with `--hidden`, it holds the guide until the window shows.
- **Leaving it for the selection or another page marks it seen**: `leave_page` (Done, Escape, a
  session, the Queue, the Changes tab) and `open_page` (a project's name, its +, ⌘K Open board).
  Settings and ⌘K open over it and don't; closing them goes back to the guide. A failed write only
  means it shows again next launch (tested: written even when the config folder doesn't exist yet).
- **⌘K Welcome guide** (kind App) opens it again at any time.
- **Not in the demo** (`BLOCKODILE_DEMO`): `demo/run.sh` uses this Mac's settings.json, so the
  demo neither opens on the guide nor marks it seen for the real window.

## The steps (`welcome::steps`, tested)

Each step is ticked (lime), still open (with why, in red, when something said so, and the button
that does it), or not known yet (a clock). Each draw reads what the window already holds: Health's
last herdr and Policy hook checks and the last Herdr and Autopilot reads. herdr is checked
again when the guide or Settings opens, on ⌘K Check health again, and each time the window comes
back to the front while the guide shows and herdr isn't found (`welcome_back`): a Herdr installed
from a terminal ticks its step when you return.

| Step                 | Done when                                                                                  | Its button                                                          |
| -------------------- | ------------------------------------------------------------------------------------------ | ------------------------------------------------------------------- |
| Install Herdr        | Health's Terminals check passes (`setup::herdr`, at least 0.9.0); else its reason shows    | Copy install command (`setup::INSTALL_HERDR`, pasted by the person) |
| Install Blockodile | Health's Policy hook row is Ok (`install::health`); else its reason shows ("Not installed", an older build, …) | Install (`install_blockodile`, as Settings → General's: `apply` with the app's own CLI, no password) |
| Add a project        | Herdr has a project workspace open, or the sidebar keeps one Herdr dropped                 | New project… (the folder panel)                                     |
| Set up Autopilot     | Autopilot's tickets tracker in force is set (`Snapshot::tracker`); unreadable: its reason | Settings → Tracker (`open_setting("tickets")`)                      |

Commands are copied, never run: a button doesn't pipe a remote script into a shell unseen
(Health's rule). Install runs nothing remote: the CLI the app carries. Where Install changes
nothing (no Claude Code on the Mac, a rules.json that can't be read) its step stays open with
Health's reason, and the button still shows. Whether a new user has `blockodile` on PATH (the install puts it in `<install dir>/bin`) is
**unverified**.

Not yet: "Add a project" shows as open, not "not known", before Herdr's first read. On screen
**unverified**: no capture of the window was made (Screen Recording).
