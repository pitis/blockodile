---
type: architecture
project: blockodile
tags: [desktop, autopilot, pull-request, merge, github]
created: 2026-12-15
updated: 2026-12-27
status: current
sources:
  [
    apps/desktop/src/pr.rs,
    apps/desktop/src/pr_view.rs,
    apps/desktop/src/board_view.rs,
    autopilot.sh,
    prompts/sync.md,
    providers/code/github.sh,
    test/run.sh,
    https://github.com/pitis/blockodile/issues/71,
    https://github.com/pitis/blockodile/pull/72,
  ]
---

# Sync before merge

Why (#71): #67 conflicted in this wiki's `log.md` after #70 merged, while GitHub still showed #67's
old `baseRefOid`, and so an obsolete review provider. A pull request GitHub calls mergeable can
also be behind its base. So a merge never goes by cached pull request metadata.

## The check at the click

`pr::merge_fresh`, shared by the Changes tab's Merge (`pr_view::pr_merge`) and the board's Merge
(`board_view::merge`), runs off the UI thread at the click:

1. `gh pr view <link> --json pr::FRESH`: the head, the base branch's name, whether the branch is a
   fork's (`isCrossRepository`), and GitHub's merge state.
2. `gh api repos/<repo>/compare/<base>...<head> -q .behind_by`: GitHub resolves `<base>` to the
   branch's current tip when asked, so a stacked or non-`main` base is compared with its own tip.
3. `pr::preflight` decides (tested, `pr.rs`):
   - a head other than the one on screen (the Changes tab's; the board shows none): refused,
     "commits were pushed since";
   - behind (open, not a draft): a fork's branch is refused ("merge it in there first"); else the
     merge waits and `autopilot.sh sync <owner/repo>#<n>` starts;
   - otherwise GitHub's own state decides (`pr::blocked`); merged with
     `gh pr merge --match-head-commit=<the head just checked>`, which the board's merge lacked.
     Branch protection stays GitHub's to enforce.
- Merge stays on in the Changes tab when GitHub says only behind or conflicting (`pr::syncable`),
  saying "…: Merge syncs it first".
- After a sync the head is new: the ⌘K row of the old head runs nothing, and merging is a new
  click, asked again. Nothing merges by itself.

## The sync

`autopilot.sh sync <owner/repo>#<n>` (`sync_pr`) writes the PR's fix item (`fix-<repo>-<n>`) with
`followup: sync`, `manual: true`, the head, the base, its tip and how far behind. Refused, saying why:

- not GitHub; a round on the PR running, queued, paused, held or blocked, or a session you took
  over (a second click is refused here: "is busy");
- the PR unreadable (ownership not known), not open, a fork's, or not yours;
- the compare failing; not behind ("nothing to sync", exit 0);
- the branch's worktree in the workspace's clone with uncommitted changes.

`manual` means it starts while Autopilot is paused. A run can't start one (`from_a_run`, and
`DENIED_TOOLS`). The round's prompt is `prompts/sync.md`, the conflict round's workflow: a comment
on the PR when it starts, fetch the real tips, the existing clean worktree or a new one, `make update`
or `git merge origin/<base>`, never a rebase, both sides kept, the checks, a normal push (refused
twice by a moving branch: BLOCKED), a comment with the new head, or with what failed (FAILED) or
which side should win (BLOCKED, after `git merge --abort`). Its text is Autopilot's own line, so
it isn't screened. When it ends done, `review_synced` decides about the review:

- The new head only brought the base in (`only_merged`): no new review. It has two parents, the PR's old head and a
  commit GitHub says the base has, and its files are the ones `git merge-tree` gives for them, the wiki's `log.md` aside. A review
  of the old head then stands for the new one, and [[wiki/architecture/qa|on-screen QA]] runs on it.
- Anything else, a conflict in the code or a repair commit: the review by itself on one of Autopilot's own PRs, else a
  Review now (`queue_findings`).

## In Herdr

Reviews reads how far an open PR is behind its base when you open it (GitHub's compare). On your own PR, behind or
in conflict, Sync replaces Merge and starts in one click. A round already on the branch shows Open in Queue instead.

## Limits

- GitHub only, as `findings`. The board's sync is the engine's: it works in Autopilot's workspace
  clone, not in a board task's own `<repo>.tasks/<slug>` worktree, so a dirty task worktree isn't
  seen.
- The base can move between the check and `gh pr merge`; branch protection requiring an up-to-date
  branch is GitHub's guard for that window.
- GitHub still saying BEHIND when the compare says up to date: refused until it catches up.
- Conflict resolution, checks, push races and failed checks are the run's (its prompt); the tests
  cover the engine's decisions and the prompt's rules offline, not a real Claude run.
- **Unverified:** the window on screen and a live sync against GitHub.
