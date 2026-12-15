---
type: architecture
project: blockodile
tags: [desktop, pull-request, review, github, changes]
created: 2026-11-11
updated: 2026-12-15
sources:
  [
    apps/desktop/src/pr.rs,
    apps/desktop/src/pr_view.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/chat_view.rs,
    apps/desktop/src/files.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/qa.rs,
    https://github.com/pitis/blockodile/pull/75,
    https://github.com/pitis/blockodile/pull/72,
  ]
---

# The Changes tab: a pull request in the window

The owner, 2026-11-11: "we should also be able to review PRs to be honest with you". A pull
request is read and acted on in the window, not the browser. On screen **unverified** (no window
was opened).

## What shows

- **A Changes tab in the chat block's header**, after Board, the terminal's and Chat
  (`chat_tabs`), while the selected ticket has a pull request on GitHub or the selected review or
  fix round is of one (`pr::of`: a ticket's first, as its chip has it; a ticket with several shows chips to pick another, [[wiki/architecture/qa|QA]]). Its count is the pull
  request's files, once read. Picking Board or Chat leaves it (`show_ticket_board`), a selection
  with no pull request leaves it for the chat (`sync_changes`), and while it shows, keys don't
  reach the chat's draft under it.
- **Top:** `acme/web#30 <title>` (`pr::name`: the same number in two repositories is two pull
  requests), then one line (`pr::says`): its files, the lines it adds and removes,
  whether it can be merged or why not, and its checks. Refresh reads it again.
- **Left:** its files, name first, each with what it adds and removes (`pr::counts`, the hunks'
  lines). **Right:** the picked file's diff in the terminal's font, each line on one row, the
  pane scrolling both ways (its lines `items_start`, as wide as they are: stretched to the pane,
  the sideways range was zero). One file at a time, styled when picked (`files::styled`, the Files
  panel's own, cut at its 2,000 lines).
- **Under the review strip:** the QA strip, with Run QA and each check's result on the head shown ([[wiki/architecture/qa|QA]]). Merge also waits for required QA and for a pick among a ticket's pull requests.
- **Bottom:** Open on GitHub, then Request changes, Approve and Merge, with why Merge is off
  beside it.

## How it is read

`gh`, as the owner, off the UI thread (`pr_view::read`), by the pull request's link:

- `gh pr view <link> --json <pr::FIELDS>`: its title, state, size, `mergeable`,
  `mergeStateStatus`, `reviewDecision`, `statusCheckRollup` and `headRefOid`. One GraphQL query.
  A check counts once, its latest run: a check is its workflow and its name (`workflowName`,
  `name`, a status's `context`; two workflows' `test` jobs are two checks), and its latest run
  the one with the later `startedAt` (GitHub's list isn't in run order).
- `gh pr diff <link> --color=never`, after the view (`read_by`, tested): a push between the two
  leaves the commit read older than the diff shown, which GitHub then refuses to merge, never
  the other way round (forced colour gives no file): the whole diff, cut at each `diff --git` (`pr::split`, tested: the parts
  joined are gh's own text, in its order, so the files and the diff match `gh pr diff`). A
  file's path is its `+++ b/` line, a deleted file's `--- a/`, else the header's second name (a
  rename alone, a binary file); a quoted one (`"b/caf\303\251"`, a quote or a byte past ASCII)
  is unquoted.
- **What it costs, measured 2026-11-11** on a pull request of 6 files and 248 diff lines, with
  `gh api rate_limit` before and after: **1 of the 5,000 GraphQL points an hour and 1 of the
  5,000 REST calls an hour** per read. Merge reads the repository's allowed methods first: 1
  more GraphQL point. Nothing is read until the tab is picked, and **it is read again each time
  it is picked**, when the selection moves, on Refresh and after one of its own writes.
- Only the newest read asked for lands (`Changes::ask`/`land`, tested): an older one of the same
  link is dropped. GitHub refuses the diff of a very large pull request (over 300 files): what
  `gh pr view` read stays, and the body says why. Every gh call of the tab says gh's first
  error line (`board::run_first`): gh says why first, then hints (`--admin`, `GH_TOKEN`). A diff with no
  file when GitHub says it has some is an error too.

## What it writes

Each is the tab's button and a ⌘K row under the same name (`changes_entries`, kind Git, so the
ticket's right-click menu has them too); a button runs as a click on its row (`menu::pick`).

- **Every write is of the commit on screen.** `Cmd::PrApprove` and `Cmd::PrMerge` carry the
  `headRefOid` of the read their row was built from: a read of a commit pushed since builds
  another row, so one asked before it runs nothing, and `pr::read_of` refuses a read of another
  commit (tested). Trap: `gh pr review` names no commit, and GitHub takes the head at the time
  of the post, so an Approve through it lands on a push nobody read.
- **Approve and Request changes are offered on a `review` only** (`pr::reviewable`), once it is
  read and open: GitHub refuses a review from the author, and a ticket's or a fix round's pull
  request is opened as the owner, through gh. Each is refused unless its pull request is
  still the one on screen (`pr::posts_on`).
- **Both post** `gh api -X POST repos/<repo>/pulls/<n>/reviews -f commit_id=<oid> -f
  event=APPROVE|REQUEST_CHANGES [-f body=<text>]` (`pr::review_args`, tested; `-f` is a raw
  string, so a text starting with `@` or a dash is not read as a file or a flag).
- **Approve** is risky, so ⌘K asks once.
- **Request changes**: its text is typed in the title bar's field (`Naming::Changes`). Its hint
  names the pull request and how much is posted ("↵ posts 412 characters (5 lines) on a/b#7 as
  you"): the field shows a long text's end only. Empty is refused; a paste keeps its lines
  (a lone `\r` is one), tabs and joined emoji; only a hidden or reordering character is
  refused. Its text is kept for its field (`Changes::keep`, one pull request's at a time) when
  the field closes unposted (Esc, ⌘K, a click outside: `drop_palette`) or its post fails, and
  forgotten once posted.
- **Merge**: risky, so ⌘K asks once. Only the person's click: no run calls it. Since #71 the
  click reads the pull request and its base branch's tip again and syncs a stale branch first
  ([[wiki/architecture/sync-before-merge|Sync before merge]]). Sync can proceed while QA is
  missing, stale or failed. It stops there. A new click on either the board or the tab goes
  through `pr::merge_fresh` again. Before merging, it checks the saved required QA results
  against the freshly read head, even if the tab expected a sync.
  `gh pr merge --match-head-commit=<oid>` (`pr::merge_args`, tested): a push since the read is
  refused by GitHub. Once gh is done, a failed read of its state says the merge was sent, never
  that it failed. It says Merged only once `gh pr view` says `MERGED` (gh exits 0 after queueing too).
  A method the repository allows, a merge commit first
  (`board::merge_flag`, the board's own). **Off, with why, unless GitHub says it can**
  (`pr::blocked`, tested): merged or closed, a draft, conflicts, a required check or review
  missing or failed (`BLOCKED`, its cause from `reviewDecision` first), behind its base, or GitHub still working it out (`UNKNOWN` is
  never a guess, and a state it doesn't know is named). `UNSTABLE` (a check that isn't required failed) can merge, as on GitHub. The
  ⌘K row requires a pick when there are several pull requests. It stays available for a
  syncable branch, and `pr_merge` checks the selection again on confirmation.
- One write at a time; after each the pull request is read again (unless the selection moved
  on) and Autopilot's own snapshot refreshed. A gh that hangs keeps the tab busy: gh has no
  timeout here, as everywhere `board::run` is used.
- Picked from ⌘K while the task board or a page is open, the tab closes them first.

## Findings on the diff's lines

Since #16 a PR Autopilot opened is reviewed by itself, the block is an object with priorities, a
review runs in two passes and keeps earlier findings until it closes them, and the tab shows the
review's state, outcomes, rules, skills and focus: [[wiki/architecture/auto-review|the automatic
review]]. What follows is the tab as built before it, still true except where that page says.

The mockup's "Claude's review" cards (the owner's redesign). The owner chose a **Review now**
button over a review that starts by itself when the tab opens (2026-11-12).

- **Review now** (the bar, beside the count) runs `autopilot.sh findings <repo>#<n>`: an item
  `findings-<repo>-<n>` in the reviews' lane, `manual`, so it starts even with Autopilot off. Its
  prompt (`prompts/findings.md`) reads the PR's text and diff, screened as a review's (your own
  comments skipped), and **posts nothing**. It is denied `gh pr review`, `gh pr comment`, `gh pr
  merge`, `gh issue comment` and `gh auth token`, and runs may not queue one.
- **Its findings** are one JSON object between `<<<FINDINGS` and `FINDINGS>>>` in its final message
  (`changes`, `findings`, `closed`, `skipped`; an array before #16): each finding a path, the line
  on the diff's new side, a priority and what breaks. `save_findings` checks them (at most 50, a
  path on one line, a line ≥ 1, some text) into `.state/findings/<repo>-<n>.json`. Exactly one
  block, or nothing changes (a run that skips it or writes two leaves the file as it was, and the
  review fails saying so); a whole line number; nothing hidden or reordering (bidi, zero-width,
  control characters), as for what you type. Each keeps the head commit it was made on (the
  review item's `sha`, which `work` reads with `provider code pr-head` as the run starts). A review
  again keeps your own comments and Claude's earlier findings: an open one is closed only when
  the review confirms its fix, a dismissed one stays dismissed, and only Claude's findings from
  before they had a number are replaced. The window never writes over a findings file it can't
  read, and its bar says "Its findings file can't be read".
- **On the diff** (`findings.rs`, tested): `new_lines` gives each row its line on the new side,
  from the hunk headers. A finding shows under the row of its line, or above the file when that
  line isn't in the diff any more or the finding was made on an earlier commit (its lines are
  that commit's) ("not in the diff any more"). A file's row in the list shows how
  many are open. The bar says the review's state (`findings::state`): a review or fix round under
  way, one that failed or is held, "N findings open" (or "left" on a PR reviewed by itself, where
  only Claude's count and your own open comments are said apart), "No finding open", "Clean"
  after a review that found nothing, or "No review yet".
- **A card's actions:**
  - **Send to Claude to fix** (on your ticket's own PR only): the reply card's command (`autopilot.sh
    reply <ticket>`, message on stdin) with one message naming each place (`fix_message`). **Send
    all to Claude** sends every open one at once. Sent ones are marked `sent`. Shortcut: a ticket
    whose session can't be resumed says why; nothing starts a fix round from here yet.
  - **Post on the PR**, asked once (the second click posts): a review comment as you (`gh api …/pulls/
    <n>/comments`, `-f` raw fields) on the commit read, on its line, or on its file
    (`subject_type=file`) when the line isn't in the diff.
  - **Dismiss.** Each state is kept in the file, so it stays after the PR is read again.
- **Your own comments**: a click on a diff row with a new-side line opens the title bar's field
  (`Naming::Comment`). What you type becomes a finding by you, with the same three actions.
- Not seen on screen **unverified**; `gh api` line comments and a real Review now run were not
  tried against GitHub.

## Review opens it

`review_item`: the Queue's Review button, the sidebar row's Review chip (a click on the chip;
the row itself still opens the ticket), and a board card's menu row "Review changes" for a card
whose ticket Blockodile holds with a pull request (`Cmd::Review`).

## Not built

- The other code hosts: only a `https://github.com/<owner>/<repo>/pull/<n>` link gets the tab;
  the rest keep Open (`pr::github`).
- A ticket's second pull request: the tab is its first's, as its chip is.
- A board card Blockodile doesn't hold has no Review row: the tab belongs to a selected ticket.
- Keys in the tab: files are clicked.
