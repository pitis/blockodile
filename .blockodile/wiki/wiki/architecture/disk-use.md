---
type: architecture
project: blockodile
tags: [autopilot, cli, disk, worktrees, cleanup]
created: 2026-12-15
updated: 2026-12-27
sources: [scripts/cargo-cache.py, test/cargo-cache.sh, apps/cli/src/commands/herdr.ts, integrations/herdr-app/blockodile/main.js, autopilot.sh, integrations/herdr-app/blockodile/settings.js, integrations/herdr-app/blockodile/settings-store.mjs, hooks/remove-ticket.sh, test/run.sh, test/merged-worktrees.sh, apps/desktop/src/main.rs, providers/code/github.sh, providers/code/gitlab.sh, providers/code/gitea.sh, providers/code/bitbucket.sh, apps/cli/src/commands/agent.ts, https://github.com/pitis/blockodile/pull/67]
---

# Disk use and a safe cleanup

Ticket #56. What Blockodile keeps on disk, by project and ticket, before anything is deleted:
`autopilot.sh disk [--json]`, `blockodile disk` (the CLI passes it through, as `usage`). Removing:
`disk clean <path>…`, with the paths `disk` shows. No window page yet: the engine's JSON is what one
would read. Ticket removal and merged-worktree cleanup share these checks.

## Build space (#58)

Manual starts, resumes, retries and QA in Herdr sample available bytes on the project volume
(QA uses the temporary volume). The estimate sums existing common build outputs and dependencies
in the open checkout. Sparse files, shared blocks and different build profiles affect the result.
Missing measurements stay unknown. Below estimated demand plus 1 GiB, or below 1 GiB with
unknown demand, the owner can postpone, inspect Cleanup or continue. Automatic runs are unchanged.

On macOS, Make seeds empty terminal-pr debug and release profiles with APFS clones. Each snapshot
is local to a Git repository, toolchain, profile, manifest, lockfile, Cargo configuration and build
environment. Only dependency artifacts matching names in Cargo.lock enter the snapshot. One snapshot per
repository and profile is retained. A busy cache, custom target directory, missing Python or
unsupported filesystem skips reuse. Concurrent builds write to their own targets.

On 2026-12-22, `bash test/cargo-cache.sh` measured free volume space in KiB before and after each
offline debug build at one commit. Without reuse the second checkout used 101,488 KiB. With reuse,
free space went from 46,802,280 to 46,700,656 to 46,681,404 KiB. B used 19,252 KiB. These
volume deltas include unrelated activity. Changing B and building both concurrently produced
distinct executable output. The benchmark requires macOS, APFS and locally available crates.

## Remove a ticket (#5)

`hooks/remove-ticket.sh` previews each matching worktree under the project and legacy roots.
The confirmation token covers the item, tabs, Git state and file contents. The engine takes the
tracker and disk locks, validates the plan, verifies any live worker PID, closes the tab and moves
the record under `removed/`. A tracker scan skips that ID. A deliberate start by link can create
a new record. Reviews and mentions use their own IDs. Usage still reads the archived record for
merged PR totals. Stopping a live worker releases both locks before continuing the queue.

A change to the worker or takeover invalidates the preview. If a running worker edited files,
the default confirmation keeps all worktrees. Keeping all also works after edits to a paused
ticket. Discard always requires the complete preview to match.

Git removes clean worktrees after a final check. Only explicit discard allows force for changes
or unpushed commits. Shared trees, unfinished Git operations and uncertain checks stay protected.
See [[wiki/architecture/herdr-console|Herdr]] for the controls.

## After a merge

Herdr Settings → Cleanup (#57) defaults to preview even for existing installations.
Only a local `autopilot.localWorkflows[repo].cleanupMerged` set to true enables automatic
removal for that repository. Save and approve the change on each Mac. A shared file cannot opt in.
`blockodile herdr cleanup owner/repo` previews reasons and abandoned sessions. The confirmation
token binds one folder, clone, repository, branch, revision and owning record. Confirmation
repeats the host lookup and checks local state under the disk lock. A lost takeover or dead
worker stays available in Queue for manual recovery and is excluded from automatic cleanup.

`mark_ended` runs on a scan, refresh or tick and through the active window's minute check
(`ended`), even with Autopilot off. `clean_merged_worktrees` revisits folders of done or skipped
items and failed tickets with `prEnded=merged`, including those kept on a previous check. All the item's PRs must
have merged. A closed PR, a personal checkout or a branch prefix alone cannot trigger cleanup.

The engine skips calls from a run and waits for trusted guards. It checks `disk_why` before
asking the code host about a PR. The URL, repository and branch must match a merged, same-repo
PR whose head contains the local commit. A detached Codex ticket instead proves its identity
with the recorded worktree path and `checkedHead`, then gets the same ancestry check.
GitLab network origins keep their full subgroup path. Bitbucket short hashes must resolve
to exactly one local object of type commit. Missing evidence keeps the folder. A failed
verification or Git removal is logged and retried after an hour. A change to the repository,
branch, HEAD or item bypasses this delay. Retry records never authorize deletion.

Under `disk.lock` the engine checks the item, clone, branch, HEAD, unfinished Git operations
and `disk_why` again. A busy lock defers cleanup. Git removes only the worktree without force.
The engine records the result in `autopilot.log` and leaves branches and run logs alone.
This path avoids the disk inventory's size measurements.

## What it lists (`disk_scan`, `disk_entries`)

- **clone**: each `WORKSPACE/<clone>` with a `.git` (project from its `origin`): git data, build
  outputs and caches that its worktrees share. Never offered.
- **worktree**: each `<project>/.blockodile/worktrees/<folder>` and legacy
  `WORKSPACE/.worktrees/<folder>`. A unique matching origin in the desktop's saved projects
  selects both the checkout for fetching and reading remote branches and the destination.
  With zero or multiple matches the engine uses `WORKSPACE/<repo>`. Doctor reports this fallback.
  Existing worktrees retain their Git owner. The legacy root drops out of inventory when empty.
  Nested worktrees are counted separately from their clone. Its ticket is the longest item id, of the clone's
  repository, that the folder is or starts with plus `-` (a ticket's `<id>-<repo>`, a fix round's or
  a wiki's `<id>`, a wiki's `<id>-2`, an automation's `<id>-<slug>`), else the name less `-<repo>` (the
  clone from `git rev-parse --git-common-dir`); the project that item's, else the clone's `origin`.
- **log**: a ticket's run logs, `STATE/logs/<id>-YYYYMMDD-HHMMSS.jsonl`, one entry per item; its
  `path` is the pattern `<id>-*.jsonl` (quoted in the table, for zsh), `files` the exact files.
- **engine-log**: `autopilot.log`, `herdr.log`, `launchd.log`. Never offered (the engine writes them).

## The numbers

- **size**: one `du -sk` call over every entry (not through `xargs`: a batch of its own would count a
  shared file again; too many operands for one call measures none, "unknown"), so a file hard-linked into several (pnpm's store, another
  worktree) counts once, in the first (clones come first). The sum is the total.
- **ignored**: what `git ls-files --others --ignored --directory` lists in a clone or worktree
  (build outputs, `node_modules`, caches), by its own `du`: files it shares are included, so it can
  exceed `size`. A listing that failed gives null; a `du` that couldn't read all of it `buildExact: false`.
- **reclaimable**: a worktree's files with one link (`find -links 1`, then `stat`); a log's size; 0 for
  anything kept. A failed `find` or `stat` (a file gone meanwhile) gives null, not a partial sum.
- **Unknown, never 0**: `du` that couldn't read all of an entry gives `exact: false` (`≥` in the
  table); a path that vanished gives `kb: null` ("unknown"); a `find` that failed gives a null
  reclaimable. The project's and overall totals take `≥` from any entry not read in full. `disk clean`
  reports a removed entry with no measure as "unknown" and its sum as "at least".
- **Trap: APFS clones.** pnpm on macOS imports by copy-on-write clone, not hard link: each file has
  one link, so "reclaimable" counts blocks the store still holds. Measured on this Mac: a worktree
  of this repo shows ~960 MB, nearly all `node_modules`. Don't "fix" it with link counts; `disk clean`
  reports the volumes' free space before and after (`df`), the real number.
- **Slow on big trees**: the `find`/`stat` pass took ~28 s over 14 GB of worktrees here.

## What keeps an entry (`disk_why`), checked again right before removal

A log: its item (`disk_item_why`). A worktree, in order: not a real folder directly under
the matching project, clone or legacy worktree root; git can't read it; no registered project or workspace clone owns it; then every item
using it (`disk_users`): each whose folder it is, as for its ticket above, **and each whose `.branch` is
its branch** (a fix, CI, conflict or findings round works in the ticket's worktree under its own id).
An item holds it (`disk_item_why`) when it is running, queued or paused, or has a live pid (a
take-over); when it is in any state but done, failed, skipped or cancelled ("it waits for you");
or done or failed with a session and a PR not marked ended whose PR is open, or couldn't be looked
up (Continue and a reply resume it there). Then: Blockodile's only if a folder item is of this clone's
repository (T-1 of acme/app doesn't own another project's T-1-web) or its branch is under
`BRANCH_PREFIX`; anything in `git status --porcelain --untracked-files=all`; any commit in
`rev-list HEAD --not --remotes`. A git call or an items list that fails keeps it.
**Trap:** git runs here with `-c status.showUntrackedFiles=all` (and `core.fsmonitor=false`): a clone's
`showUntrackedFiles=no` hides untracked files from `status` and from `git worktree remove`'s own check,
which then deletes them.

## `disk clean`

Scans again, then per path (a log by its pattern or by one of its files, as a shell expands the
pattern; each entry once): not a worktree or log entry → kept; under `STATE/disk.lock`, `disk_why` again
→ kept; else
`git worktree remove` (no `--force`: it refuses changes of its own too) or `rm` of the log files. Each
line says what it removed and how much of its own, or what it kept and why. Kept entries go to
`STATE/disk-kept.json` (`disk` shows them as "last cleanup failed"; a later removal clears them) and
the clean exits 1. Branches, pushed or not, PRs and tickets are never touched. Refused from a run
(`BLOCKODILE_RUN`, `from_a_run`), as `wiki` is.

`disk.lock` (the engine's `lock`, with its owner's pid) is also taken by `start` and `take_over`: no run
or take-over begins in a worktree between its check and its removal. A start that finds it held says
so and starts nothing (a queued item starts on a later tick); `disk clean` waits up to 2 minutes for a
start to let go.

## Tests

`test/run.sh`, "disk use by project and ticket": a bare origin, a clone and six worktrees sharing a
hard-linked file, with one clean and pushed, one dirty (the clone set to `showUntrackedFiles=no`), one
with an unpushed commit, one running, one blocked, one not Blockodile's with an unreadable folder, a
wiki's, one a running fix round uses by branch, a failed one with an open PR; another project's clone
with no origin and a worktree named like a ticket of the first. A change made after the preview keeps
it; a start refuses while `disk.lock` is held; the logs are cleaned by their expanded file names.
