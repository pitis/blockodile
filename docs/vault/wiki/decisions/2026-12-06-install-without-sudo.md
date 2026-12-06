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
CLI's wrapper and bundle are guard files; the CLI's `node` isn't (0.24 s on every `json` poll).
In a run the hook refuses `claude` with `--settings`, `disableAllHooks` or `CLAUDE_CONFIG_DIR`,
and `~/.claude/settings*.json`. The old root install is the opt-in **Lock** (`sudo blockodile
apply --lock`, Settings → Safety): managed settings and a root-owned CLI only, no
`allowManagedHooksOnly`.

**Why:** a password at install was harder than pasting a ticket into Claude
([[wiki/architecture/desktop-settings|Settings]]), and runs never needed the managed hook once they
carry their own.

**Limits** (as the README's Safety says): within one run a run can still edit `rules.json` or your
settings (caught after it); a session started outside the window has only your settings' hook,
which a repo can switch off; a determined run can get past the text checks. The Lock closes the
last two. Codex runs a user hook only once you trust it in its `/hooks`. **Unverified:** the
Lock with a real password; Codex, Gemini CLI and Cursor user hooks (written from their docs).
