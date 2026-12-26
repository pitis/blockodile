---
type: decision
project: blockodile
tags: [autopilot, guards, safety, cli]
created: 2026-12-26
updated: 2026-12-26
sources: [hooks/update.sh, autopilot.sh, hooks/protect-autopilot.sh, Makefile, test/update.sh]
---

# Installing what you merged asks nothing

**Date:** 2026-12-26. **Status:** the owner's call on #128 ("no one wants different approvals every time they
change something").

## Why

The guards stop a run from changing Blockodile and approving its own change. An install of merged code changes the
same files, so every merge ended in one more approval of something the owner had already approved by merging it.

## What was decided

`blockodile update` is the way to install after a merge. The engine already installed and trusted (`hooks/update.sh`):

1. stops if anything waits for approval or an item is running;
2. clones `main` from the address written in the engine (`UPDATE_FROM`; only `config.env`, itself a guard file, can
   change it), over HTTPS, without your git config, into a new folder. A local branch or ref plays no part;
3. builds there with the installed Node, so Node isn't replaced and stays the one you trust;
4. takes the tick's lock, checks step 1 again, installs, and trusts the result.

Nothing is compared: what is installed was built from GitHub's `main`. A comparison would also have needed the Rust
helper to build to the same bytes each time.

**Still waits for your Approve:** an install from a checkout (`make herdr-app`), a hand edit, a change by a run, and
`config.env`, `settings.json` or `rules.json` changing during the update. With no network nothing is installed.

**A run can't use it:** the engine refuses it inside a run, and the run hook and denied tools refuse the words. If one
got through, it could only install what is merged.

## Limits

- It never upgrades Node. When Blockodile needs a newer one, `make herdr-app` with it asks once.
- An engine that guards more files than the one before it asks once, as the older one can't vouch for those.
- The build uses your pnpm and Cargo caches and their settings in your home. A program running as you could tamper
  with those, as it could with the guards themselves (README, Safety).
- Settings saved in Herdr still wait for approval. That, and an Approve button beside the Queue's message, are the
  next parts of #128.
