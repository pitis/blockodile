---
type: architecture
project: blockodile
tags: [desktop, qa, merge, pull-request]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    apps/desktop/src/qa.rs,
    apps/desktop/src/pr_view.rs,
    apps/desktop/src/pr.rs,
    apps/desktop/src/board_view.rs,
    .blockodile/qa.json,
    .blockodile/processes/qa.md,
    https://github.com/pitis/blockodile/pull/75,
  ]
---

# QA on a ticket's pull request

From #73. Run QA, its results and a human Merge sit on the ticket's
[[wiki/architecture/desktop-changes|Changes tab]]. How a project writes its checks is in
`.blockodile/processes/qa.md`. On screen **unverified**: no window was captured. The GPUI
test harness draws and clicks the PR chips.

## What shows

- **Several pull requests:** a row of chips, one per GitHub pull request on the ticket
  (`pr::all_of`, `qa::pr_tabs`). The first one shows until you pick another. Merge stays off
  until you pick one (`qa::pick_needed`), so it never acts on a guess. A review or fix round has
  one pull request, its own.
- **The QA strip** sits under the review strip (`qa_strip`). It shows the head shown, when QA
  last ran on it, or that the last run was on an earlier head (stale). It has Run QA (Run QA
  again once results exist). It lists each configured check with passed, failed, unavailable,
  stale or not run, required or optional, why, its time, and Log and Evidence buttons that
  open the local files.
- **Merge** is offered (⌘K row and button) only when GitHub allows it (`pr::blocked`) and
  `merge_wait` gives no reason. The reason shows beside Merge. `pr_merge` checks again when the
  ⌘K confirmation comes back. The task board's Merge runs `qa::merge_check`. It reads the head
  GitHub has now, refuses while required QA hasn't passed on it, and merges that head with
  `--match-head-commit`.

## How a run works (`qa::run`)

1. It finds the project's clone: a project in the window whose folder's remote is the pull
   request's repository (`qa_folder`). If there's none, Run QA says to add the project.
2. It fetches the default branch (`origin/HEAD`, else `origin/main`) and `refs/pull/<n>/head`.
   If `FETCH_HEAD` isn't the head on screen, it refuses ("Commits were pushed since").
3. It reads the config from the default branch (`git show origin/<default>:.blockodile/qa.json`),
   never from the head, so a pull request can't rewrite its own checks. `qa::parse` rejects
   unknown fields, duplicate or odd names, and limits outside 1 to 120 minutes.
4. It runs `git worktree add --detach` of the head in a temp folder. Each check runs there
   with `sh -c`, using your login PATH. `BLOCKODILE_HOME`, `BLOCKODILE_ROOT` and `TMPDIR`
   point into the scratch folder. `BLOCKODILE_QA_EVIDENCE` is the check's evidence folder.
   `HOME` stays yours so cargo and pnpm caches work.
5. Exit 0 is passed. 77 or 127, or a `needs` tool missing from PATH, is unavailable. Anything
   else, or the time limit (the process is killed), is failed.
6. The checkout and scratch folder are removed. Logs and evidence stay in
   `<state>/qa/<repo>-<n>/<head>/`. The results go to `<state>/qa/<repo>-<n>.json` with the head,
   the default branch's tip and the time.

A result belongs to its head (`qa::shown`). Any push makes it stale, and so does a base sync,
which is a new merge commit.

## Limits and traps

- **QA runs the head's code on this Mac.** It refuses a fork's pull request (`isCrossRepository`). Each check gets an empty environment except `HOME`, `USER`, `LOGNAME`, `SHELL`, `LANG`, `LC_ALL`, `TERM` and the variables above. It isn't sandboxed: a check can still write anywhere you can, including the results file. Treat Run QA like running the branch's tests yourself.

- **No project in the window, no gate.** Without a clone, the config can't be read. The strip
  says so, and Merge goes by GitHub alone. Reading the config with gh would close that gap.
- **One QA run at a time** in the window. It runs on the background executor, and the window
  stays usable.
- **The fetch writes to your clone:** objects and `origin/<default>`, never a branch or your
  working tree. The detached worktree is removed, even when a check fails.
- **The GPUI harness:** `gpui`'s `test-support` feature is on for dev builds only
  (`[dev-dependencies]`). Draw a view with `add_window_view`, give the clicked element a
  `debug_selector`, then `debug_bounds` and `simulate_click`. Release builds compile
  `debug_selector` to nothing.
- After a merge, Autopilot's `sync_merged` moves the ticket to its tracker's merged status,
  as before ([[wiki/decisions/2026-11-11-merged-moves-ticket|merged moves the ticket]]).
