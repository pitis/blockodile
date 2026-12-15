---
type: architecture
project: blockodile
tags: [autopilot, cli, disk, worktrees, cleanup]
created: 2026-12-15
updated: 2026-12-15
sources: [autopilot.sh, test/run.sh, apps/cli/src/commands/agent.ts, https://github.com/pitis/blockodile/pull/67]
---

# Disk use and a safe cleanup

Ticket #56. What Blockodile keeps on disk, by project and ticket, before anything is deleted:
`autopilot.sh disk [--json]`, `blockodile disk` (the CLI passes it through, as `usage`). Removing:
`disk clean <path>…`, with the paths `disk` shows. No window page yet: the engine's JSON is what one
would read. Shares its checks with the Remove of #5 and the retiring of #57, which don't exist yet.

## What it lists (`disk_scan`, `disk_entries`)

- **clone**: each `WORKSPACE/<clone>` with a `.git` (project from its `origin`): git data, build
  outputs and caches that its worktrees share. Never offered.
- **worktree**: each `WORKSPACE/.worktrees/<id>-<clone>`; the ticket is the name less `-<clone>`
  (the clone from `git rev-parse --git-common-dir`), the project its item's (`project_of`), else the
  clone's.
- **log**: a ticket's run logs, `STATE/logs/<id>-YYYYMMDD-HHMMSS.jsonl`, one entry per item; its
  `path` is the pattern `<id>-*.jsonl`, `files` the exact files.
- **engine-log**: `autopilot.log`, `herdr.log`, `launchd.log`. Never offered (the engine writes them).

## The numbers

- **size**: one `du -sk` over every entry, so a file hard-linked into several (pnpm's store, another
  worktree) counts once, in the first (clones come first). The sum is the total.
- **ignored**: what `git ls-files --others --ignored --directory` lists in a clone or worktree
  (build outputs, `node_modules`, caches), by its own `du`: files it shares are included, so it can
  exceed `size`.
- **reclaimable**: a worktree's files with one link (`find -links 1`); a log's size; 0 for anything
  kept.
- **Unknown, never 0**: `du` that couldn't read all of an entry gives `exact: false` (`≥` in the
  table); a path that vanished gives `kb: null` ("unknown"); a `find` that failed gives a null
  reclaimable.
- **Trap: APFS clones.** pnpm on macOS imports by copy-on-write clone, not hard link: each file has
  one link, so "reclaimable" counts blocks the store still holds. Measured on this Mac: a worktree
  of this repo shows ~960 MB, nearly all `node_modules`. Don't "fix" it with link counts; `disk clean`
  reports the volumes' free space before and after (`df`), the real number.
- **Slow on big trees**: the `find`/`stat` pass took ~28 s over 14 GB of worktrees here.

## What keeps an entry (`disk_why`), checked again right before removal

In order: its item is running, queued or paused, or has a live pid (a take-over); its item is in any
other state but done, failed, skipped or cancelled ("it waits for you": Continue needs the worktree).
A worktree also: not a real folder directly under `WORKSPACE/.worktrees`; git can't read it; not a
worktree of a clone in `WORKSPACE`; no item and a branch outside `BRANCH_PREFIX` ("not Blockodile's");
anything in `git status --porcelain` (untracked included, ignored not); any commit in
`rev-list HEAD --not --remotes`. A git call that fails keeps it.

## `disk clean`

Scans again, then per path: not a worktree or log entry → kept; `disk_why` again → kept; else
`git worktree remove` (no `--force`: it refuses changes of its own too) or `rm` of the log files. Each
line says what it removed and how much of its own, or what it kept and why. Kept entries go to
`STATE/disk-kept.json` (`disk` shows them as "last cleanup failed"; a later removal clears them) and
the clean exits 1. Branches, pushed or not, PRs and tickets are never touched. Refused from a run
(`BLOCKODILE_RUN`, `from_a_run`), as `wiki` is.

## Tests

`test/run.sh`, "disk use by project and ticket": a bare origin, a clone and six worktrees sharing a
hard-linked file, with one clean and pushed, one dirty, one with an unpushed commit, one running, one
blocked, one not Blockodile's with an unreadable folder; a change made after the preview keeps it.
