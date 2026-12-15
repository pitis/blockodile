---
type: decision
project: blockodile
tags: [install, cli, autopilot, lock, security]
created: 2026-12-06
updated: 2026-12-06
sources:
  [
    docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md,
    docs/superpowers/plans/2026-12-06-install-without-sudo.md,
    apps/cli/src/commands/apply.ts,
    apps/cli/src/agents/user-hooks.ts,
    autopilot.sh,
  ]
---

# Install without sudo, with an opt-in Lock

2026-12-06. Status: built on `feat/install-without-sudo` (the spec's Part 1); the owner asked for
it ("i thought we didnt need it anymore") and approved the plan.

**What:** `blockodile apply` runs as you, into your own folder, and merges the hook into each
agent's own settings ([[wiki/architecture/cli|the CLI]]). Autopilot's runs carry the hook
themselves in `--settings` with `disableAllHooks: false`, so a run waits only on a CLI that is
missing, older or can't read `rules.json` (or `lockHooks`); your own sessions without the hook
are a warning (`policy_warn`, `json`'s `warn`, the menu bar), never a wait. `rules.json` and the
CLI's wrapper, bundle and `node` are guard files (`node` by size, change time and inode: hashing it cost
0.24 s on every `json` poll). A run's hooks carry `onFailure: "block"`, so a CLI removed mid-run blocks
its calls; your own settings don't (an older Claude Code's reading of the key is unknown).
In a run the hook refuses `claude` with `--settings`, `disableAllHooks` or `CLAUDE_CONFIG_DIR`,
and `~/.claude/settings*.json`. The old root install is the opt-in **Lock** (`sudo blockodile
apply --lock`, Settings → Safety): managed settings and a root-owned CLI only, no
`allowManagedHooksOnly`.

**Why:** a password at install was harder than pasting a ticket into Claude
([[wiki/architecture/desktop-settings|Settings]]), and runs never needed the managed hook once they
carry their own.

**Limits** (as the README's Safety says): a run past the text checks can still change `rules.json`
(caught after it, by the guards) or your settings (only a hook taken out or `disableAllHooks` on is
noticed after it, as the warning); a session started outside the window has only your settings' hook,
which a repo can switch off; a determined run can get past the text checks. The Lock closes the
last two. A run's own plain `claude -p` gets only your settings' hook: unguarded without it, or
in a repo that switches hooks off (open for the owner: refuse a session-starting `claude` in runs?).
Codex runs a user hook only once you trust it in its `/hooks`.

**Checked on Claude Code 2.1.337 (2026-12-06, `claude -p --settings` in a scratch repo):** a repo's
`disableAllHooks: true` turns off a `--settings` hook, and `disableAllHooks: false` beside it keeps
it on; the same command in two settings files runs once, and the copy with `onFailure: "block"`
wins (a missing command then blocks the call). **Unverified:** the Lock with a real password;
Codex, Gemini CLI and Cursor user hooks (written from their docs).
