---
type: decision
project: blockodile
tags: [autopilot, guards, safety, cli]
created: 2026-12-26
updated: 2026-12-26
sources: [hooks/update.sh, integrations/herdr-app/blockodile/main.js, autopilot.sh, hooks/protect-autopilot.sh, Makefile, test/update.sh]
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
   change it), over HTTPS, into a new folder. A local branch or ref plays no part;
3. builds there with an empty temporary home, since a run can write the git, Cargo and pnpm settings and caches in
   yours, never with Cargo or Node settings in a folder above the copy, and with the installed Node, so Node isn't replaced and stays the one you trust;
4. takes the locks a tick and a start you click take, checks step 1 again and installs without building again;
5. compares each guard file that changed with the copy, and trusts them only if all match.

**Still waits for your Approve:** an install from a checkout (`make herdr-app`), a hand edit, a change by a run, and
`config.env`, `settings.json` or `rules.json` changing during the update. With no network nothing is installed.

The Queue, Board and Reviews said "Guard approval required in Blockodile" with nothing to click. They now say "Nothing
starts until you approve 2 changed files", name the files, and have **Approve**, which opens the same macOS dialog as
`blockodile herdr guards` (mock-up approved by the owner). Cancel leaves the line there.

**A run can't use it:** the engine refuses it inside a run, and the run hook and denied tools refuse the words. If one
got through, it could only install what is merged.

## Limits

- It never upgrades Node. When Blockodile needs a newer one, `make herdr-app` with it asks once. **Since #160 there is
  no Node in an install**: Cargo builds both programs, and the update that brings that asks once, as the old updater runs it.
- An engine that guards more files than the one before it asks once, as the older one can't vouch for those.
- The tools that build (git, make, pnpm, cargo and the Rust compiler in `~/.rustup`) are the ones on this Mac, as for
  every other engine command. A
  program running as you could replace those, as it could the guards themselves (README, Safety).
- A changed wrapper (`bin/blockodile`, written by `apply`) has no file in the copy to match, so it asks once.
- Settings saved in Herdr still wait for approval: a later part of #128.
