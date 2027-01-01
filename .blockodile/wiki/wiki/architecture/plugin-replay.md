---
type: architecture
project: blockodile
tags: [evals, plugins, claude-code]
created: 2026-12-31
updated: 2026-12-31
sources: [evals/replay/replay.py, evals/replay/replay.sb, evals/replay/test_replay.py, autopilot.sh]
---

# Does a plugin help? The replay

A run loads every Claude Code plugin its owner has on, and pays for their instructions each time. On 2026-12-31 the owner's
run logs had superpowers' instructions in 75 of 122 Claude runs, and none of its skills was ever used. `OFF_PLUGINS`
([[wiki/architecture/autopilot-settings|settings]]) keeps such a plugin out of runs.

A plugin that works through text that is always there, such as ponytail, leaves no trace to count. `evals/replay/replay.py`
redoes merged tickets with it and without it:

- `cases` finds usable tickets: small PRs that closed one issue, whose tests fail on the code before and pass after. No AI,
  but it runs those tests.
- `run DOLLARS` lets Claude redo each one from the older code, in a copy without history. The PR's own tests, lint and the
  type check decide. It starts a replay only while $15 of the amount is left. One can end a little over $15,
  and every `run` gets its full amount again.
- `report` compares solved tickets, cost and changed lines, says whether the first two could be chance, counts what it left out,
  and gives the reason for each replay that wasn't solved. Only the plugin's newest version counts; a new one is replayed again.

It is for work on Blockodile itself and starts only by hand. Records: `~/.local/state/blockodile/replay.json`.

Limits:

- The sandbox (`replay.sb`, macOS) closes the repository, the engine's own clone (in the default workspace), its installed copy
  and records, earlier sessions, `gh`, its config and SSH. The keychain stays open, because Claude's own login is there and `gh`'s
  can be too: Claude may not look it up, but a script of its own could. The repository is public, so a plain download could still
  find the fix: a replay whose commands name its address on GitHub is left out of the report. A script that hides the address isn't noticed.
- Lint and the type check cover the TypeScript packages only. Rust code is built, but clippy and its own tests don't run.
- A replay that runs out of time (3 hours) is left out too, but counts as $15 spent: what it cost isn't known.
- The issue is read as it is today: only later comments are left out, not later edits.
- Your other plugins stay on for both sides, those in `OFF_PLUGINS` too.
- Anyone can write on a public issue, so only the owner's issues and comments reach the AI.
- Plugins are Claude Code's, so this says nothing about tickets Codex works on.
- **Unverified** on Blockodile's own tickets: only on the made-up project in `test_replay.py`.
