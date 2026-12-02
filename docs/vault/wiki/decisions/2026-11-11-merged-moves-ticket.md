---
type: decision
project: blockodile
tags: [autopilot, tickets, providers]
created: 2026-11-11
updated: 2026-12-03
sources: [autopilot.sh, providers/tickets/jira.sh, providers/tickets/linear.sh, providers/tickets/github.sh, providers/code/github.sh, test/run.sh]
---

# A merged PR moves its ticket on (2026-11-11)

Status: built, reviewed and fixed 2026-11-12.

On each tick and refresh, once `mine` was read, `sync_merged` asks the code host for my PRs merged since a day before the last check's (`.state/merged-since`;
a PR merged just before midnight UTC may not be in GitHub's search yet), a week back at most. It keeps those of
the repositories in `REPOS`, as `mine.json` does (a project switched off stays off), takes each one's ticket key
from its title (`KEY: …` as runs write it, or `[KEY] …`), only of the tracker's own shape (`owner/repo#N` for
GitHub, `ABC-1` for Jira and Linear: a title like "UTF-8: …" asks no GitHub board), skips a key one of my open
PRs in `mine.json` still carries, and calls the tickets provider's `merged <key> <status>`.

- **By the PR, not the ticket**: a PR checked (moved, or skipped) goes to `.state/merged-done` and isn't asked
  again; a ticket QA sends back moves on again when its next PR merges.
- **A failed move** (a timeout, an expired token, a status the workflow doesn't have) isn't remembered: it is
  tried again at the next check while its PR is in the search, about two days, and told once in a notification
  (`.state/merged-failed`).

- The status is the tracker's `*_MERGED_STATUS` (`jiraMergedStatus`… in settings.json); unset, nothing is read
  or moved. No default: each tracker's workflow names its own status, and Done is a person's call.
- The provider moves it only from its start or review status, so a ticket a person moved on or back is left;
  Jira also never an epic (`issuetype` Epic or `hierarchyLevel` > 0). GitHub: a Projects card only, an issue on
  no board has no status.
- Only GitHub's code host has `merged` so far; GitLab, Gitea and Bitbucket answer nothing.
- **unverified** against live Jira, Linear and GitHub: tested with the fakes in `test/run.sh`.
- Shortcut: an open PR of mine outside `REPOS` isn't in `mine.json`, so it doesn't hold its ticket back.
- Shortcut: a ticket waiting on a PR that is then closed unmerged is past the search by then and never moves.
- Shortcut: GitHub moves the card on each board that has it once one has it in start or review; one board is
  set here.
- Not locked: a `refresh` and a tick at the same moment can both ask about one PR (a second "skipped").
