---
type: decision
project: blockodile
tags: [autopilot, tickets, providers]
created: 2026-11-11
updated: 2026-12-19
sources: [autopilot.sh, providers/tickets/jira.sh, providers/tickets/linear.sh, providers/tickets/github.sh, providers/code/github.sh, test/run.sh, test/merged-links.sh, https://github.com/pitis/blockodile/pull/79, https://github.com/pitis/blockodile/pull/94]
---

# A merged PR moves its ticket on (2026-11-11)

Status: built, reviewed and fixed 2026-11-12.

On each tick and refresh, once `mine` was read, `sync_merged` asks the code host for my PRs merged since a day before the last check's (`.state/merged-since`;
a PR merged just before midnight UTC may not be in GitHub's search yet), a week back at most. It keeps those of
the repositories in `REPOS`, as `mine.json` does (a project switched off stays off), takes each one's ticket key
from its title (`KEY: …` as runs write it, or `[KEY] …`), only of the tracker's own shape (`owner/repo#N` for
GitHub, `ABC-1` for Jira and Linear: a title like "UTF-8: …" asks no GitHub board), skips a key one of my open
PRs in `mine.json` still carries, and calls the tickets provider's `merged <key> <status>`.

- **2026-12-19.** PRs #79 and #94 closed issues #78 and #32 without title keys. The cards stayed
  in review. GitHub's `mine` and `merged` now read up to 50 closing issue references per PR.
  A merged PR adds closed issues in its own repository to the title matches. An open PR with a
  closing link holds that issue back even without a key in its title.
- **One check per PR and ticket pair.** `.state/merged-done` stores the URL and key together so
  one PR can move several cards independently. Existing URL-only entries still cover the whole PR.
- **A failed move** (a timeout, an expired token, a status the workflow doesn't have) isn't remembered: it is
  tried again at the next check while its PR is in the search, about two days, and told once in a notification
  (`.state/merged-failed`).

- The status is the tracker's `*_MERGED_STATUS` (`jiraMergedStatus`… in settings.json). Unset, a Jira or
  Linear ticket is neither read nor moved: each team's workflow names its own status after a merge.
- **A GitHub Projects card goes to Done when `GITHUB_MERGED_STATUS` is unset** (2026-12-15, `merged_status`,
  tested). Until then it had no default either, and the owner's own board kept five merged tickets in
  "In Review" (their issues closed, the board's "Item closed" automation off): "shouldnt a refresh, while
  seeing they are merged, move them to DONE?". The card already goes to In Progress and In Review unasked,
  and a merged PR closes its issue. A board with no Done column: the move fails, is told once and tried for
  about two days, as any status the board lacks; name its column in `githubMergedStatus`. With no board
  (`GITHUB_PROJECT` empty) there is no default: no card, so no merged PR is read. No off switch, as the start
  and review moves have none.
- **A board's cards are read once a check** (`PROJECT_ITEMS_CACHE`, a folder `sync_merged` makes and removes;
  `project_items`, tested: 2 `item-list` calls in a refresh that moves one card, 3 before). The first check goes
  through a week of merged PRs, and each one read the whole board, twice when its card moved.
- The provider moves it only from its start or review status, so a ticket a person moved on or back is left;
  Jira also never an epic (`issuetype` Epic or `hierarchyLevel` > 0). GitHub: a Projects card only, an issue on
  no board has no status.
- Only GitHub's code host has `merged` so far; GitLab, Gitea and Bitbucket answer nothing.
- Verified GitHub closing links and board moves for #32 and #78. Jira and Linear use test fixtures only.
- Shortcut: an open PR of mine outside `REPOS` isn't in `mine.json`, so it doesn't hold its ticket back.
- Shortcut: a ticket waiting on a PR that is then closed unmerged is past the search by then and never moves.
- Shortcut: GitHub moves the card on each board that has it once one has it in start or review; one board is
  set here.
- Not locked: a `refresh` and a tick at the same moment can both ask about one PR (a second "skipped").
