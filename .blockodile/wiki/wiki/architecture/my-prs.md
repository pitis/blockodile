---
type: architecture
project: blockodile
tags: [autopilot, desktop, menu-bar, github]
created: 2026-11-04
updated: 2026-12-03
sources:
  [
    autopilot.sh,
    providers/code/github.sh,
    prompts/fix.md,
    prompts/ci.md,
    prompts/conflict.md,
    apps/desktop/src/model.rs,
    apps/desktop/src/bar_panel.rs,
    apps/desktop/demo/state/mine.json,
    test/run.sh,
    test/fixtures/gh-mine.json,
  ]
---

# My PRs, fix rounds, and red CI and conflicts

Autopilot watches your own pull requests. It lists the open ones in the menu bar panel's Reviews
tab, runs a fix round when a reviewer asks for changes, and runs a round when one of its own PRs has
red CI or merge conflicts. GitHub first. Runs title PRs `KEY: summary`. Related:
[[wiki/architecture/mentions|@mentions]] and
[[wiki/decisions/2026-11-11-merged-moves-ticket|a merged PR moves its ticket on]].

## My open PRs

- **The provider:** `providers/code/github.sh mine` runs one GraphQL search:
  `is:pr is:open author:@me sort:updated-desc`, plus `user:<GITHUB_OWNER>` when it's set.
  - `user:` is what `gh search --owner` sends, checked with `GH_DEBUG=api`, and it takes an org
    too. GitHub matches it regardless of case. Don't filter in jq instead: a lowercase owner then
    hides every PR.
  - The search takes the first 100 results, and each PR its last 40 reviews: a `shortcut:`.
  - It answers one JSON line per PR, with the fields in the README's provider contract.
  - `reviewers` is each other person's latest review: an empty COMMENTED (a reply in a thread)
    doesn't override a verdict, a later verdict wins, and PENDING and DISMISSED ones are dropped.
  - GitLab, Gitea and Bitbucket answer nothing (`mine) ;;`), since it's asked on every tick.
- **The engine:** `refresh_mine` (`autopilot.sh`) runs on each `tick` (not while paused) and on
  `refresh`. With no `CODE_HOST` it reads nothing and leaves the list as it is (the demo's).
  - It writes `.state/mine.json` with the PRs in `REPOS` (all when `REPOS` is empty).
  - A line the window couldn't read is dropped on its own: not an object, a malformed repo, a
    number that isn't a positive whole number, or a non-string url or title.
  - The write goes through `mktemp` and `mv`, so a link planted in `.state` is never written
    through.
  - **A failed read** (gh failing, which pipefail passes on; or an answer that isn't JSON lines):
    - the last list is kept;
    - `.state/mine.failed` is touched;
    - it is logged;
    - `refresh` exits 1 with "couldn't read my PRs from github: see autopilot.log", which the
      panel shows in red. A failed ticket read does the same with "couldn't read tickets from
      <tracker>: see autopilot.log".
    - A good read removes `mine.failed`.
  - `json` adds `mine` and never calls the code host: the window polls `json` every 2 s.
    - A broken file reads as `[]`, and so does one holding two lists.
    - It also adds `mineAt` (when `mine.json` was written, HH:MM) and `mineFailed` (when the
      last read failed, HH:MM, else empty).
- **The window:** `Snapshot.mine` parses each entry on its own (`model::readable`). An entry it
  can't read (a null field, a fractional number) is skipped, so it can't cost the whole status.
- **The panel's Reviews tab** (the owner's approved mockup, 2026-11-04), in this order:
  - Needs you, then Paused.
  - *Review requests* ("n wait for your OK"): the flagged reviews, which otherwise stood in Needs
    you with Approve, Retry and Dismiss, each with the same two-line note.
    - The REVIEW_AUTHORS note (`UNTRUSTED`, autopilot.sh's text) shows once at the top: "Every
      review waits for your OK. Trust authors". Trust authors opens Settings → Reviews in the
      window on the reviewAuthors row (`Desktop::open_setting`).
    - Each row: an amber icon, the title without its ticket key, then repo #n, the key (mono)
      and "by" its author. A note other than REVIEW_AUTHORS's (the screen's verdict) follows in
      amber, whole and wrapped, without its "Needs approval: " prefix. Approve records your OK
      over that text, so the screen won't stop it again.
    - Approve (outlined lime) and ✕ (Skip, "Dismiss" on hover). Retry isn't offered there: it
      queued the review without recording your OK; ⌘K and the right-click menu still have it.
    - A click on the row opens the PR. The buttons stop the click from reaching it, also while
      they're dimmed waiting for the command.
    - A blocked or failed review stays in Needs you.
  - *Reviewing for others*: running and not-started reviews ("n · next X"), in place of Now and
    Queue.
  - *My open PRs* ("m open, n need changes · HH:MM", that last being when they were read):
    - When the last read failed, the section starts with a red line: "Couldn't read GitHub at
      HH:MM: Autopilot's log says why". It shows even with no PRs.
    - The PRs are grouped by repo (`model::repo_groups`). Repos come in the order of their newest
      PR. Each repo's line folds on a click, and the folded repos stay in `Desktop::bar_folded`
      while the window runs.
    - Inside a repo, PRs sort by `model::PrState`: Approved, Merge conflicts, Changes requested,
      Commented, Waiting for review, No review yet, Draft.
    - "Approved" means it could merge as it stands: approved, no conflicts, and no reviewer whose
      latest review is a comment or a change request. Thread replies don't count.
    - "Need changes" counts the rows that say Changes requested.
    - Each row (the design pass, 2026-11-04): one Lucide icon per state, coloured once
      (circle-check, triangle-alert, circle-x, message-square, clock, circle-dashed; from
      lucide-static 1.68.0, ISC). Then the title without its ticket key (`model::split_key`:
      "[ABC-123] — x" and "BLK-139: x"; without brackets only before a separator, so "ABC-1 is
      broken" stays). Below it: #number, the key in mono, the state word, and "CI failing" (red)
      or "CI running".
    - The reviewers are counts at the right (`model::reviewer_counts`): ✓ approved, ✗ changes
      requested, a speech bubble for commented, a clock for asked. Their names are on hover
      (`reviewer_names`).
    - A click opens the PR's `https://` link. Any other link says "Not a web link".
  - Then Unfinished.
- **Check GitHub** is the footer's middle button: `Action::Refresh`, which runs `autopilot.sh
  refresh`.
  - It reads review requests, tickets and my PRs now, then lets queued work start unless
    Autopilot is off.
  - Log is in the window's Queue and ⌘K, as in the mockup.
  - Teams asked to review aren't shown.
- **The demo** has four PRs in `demo/state/mine.json`, mirrored in `demo/snapshot.json`.
- **Tested:**
  - `test/run.sh`, the provider against `test/fixtures/gh-mine.json`: order, reviewer collapsing
    (a later verdict, comments, dismissed), fields, `user:` in the search;
  - `test/run.sh`, the engine:
    - `REPOS`, and all repos without it;
    - dropped lines;
    - a tick reading them;
    - `json` never asking GitHub;
    - a failed read failing `refresh`, keeping the list and setting then clearing `mineFailed`;
    - no code host leaving the list as it is;
    - broken files;
  - the model: `pr_state` (thread replies included), `repo_groups` (by newest, not by name),
    `reviewer_counts`, `reviewer_names`, `split_key` (including "BLK-1 -1 bug", which keeps its
    title), `ci_note`, a snapshot with an unreadable entry, and an old `json` without `mine`.
- **Unverified:** the panel on screen, and the search against live GitHub.
- **Nothing shows** until this Autopilot reads GitHub (`CODE_HOST=github` and `gh auth login`;
  `REPOS` only narrows it). While Autopilot is paused, the list changes only on Check GitHub, and
  the time in the section's title says how old it is.

## Fix rounds

A review asking for changes on a PR of mine starts a run that fixes it on the PR's branch
(`fix-pr` and `prompts/fix.md`).

- **What counts as asking** (`mine`'s `asks`, GitHub):
  - others' change requests;
  - comment reviews that open a thread, or whose text or comments hold a question mark, "must fix",
    "should fix", "important" or "blocking";
  - not a reply in a thread alone ("thanks", `replyTo` set): each would start a paid round, and
    round 1's answers invite them.
  - Each ask records when, who, and whether that person is on the team: the repository's owner, a
    member or a collaborator (`authorAssociation`; a contributor isn't).
- **When a round starts** (`enqueue_fixes`, after a good `refresh_mine` on tick and `refresh`):
  - each round keeps the newest ask it took (`upTo` on the item; items are never deleted). An ask
    newer than that makes the next round;
  - a PR without a round counts from `.state/fix-since`, the first read's time. Reviews from before
    it, and from a PR that joins later (`REPOS`, `GITHUB_OWNER`, back among the newest 100),
    start nothing. A missing or unreadable `fix-since` counts as a first read;
  - a round running, paused, held or blocked keeps newer asks for after it: they stay newer than its
    `upTo`. A blocked round is never replaced, so its question and session stay;
  - a queued round takes them (`upTo`, `askedBy`): it reads the reviews when it starts. Not a queued
    CI or conflict round, which never reads reviews: they wait and start their own after it;
  - drafts wait.
- **The round** is an item `fix-<repo>-<n>`, written by `fix_write`:
  - kind `fix`, with the PR's `branch`, `askedBy`, `outsiders`, `upTo` and a `round` count. The
    count is taken in jq: bash arithmetic on a record a run can write would run a crafted value;
  - queued when someone on the team asked, on the team's findings: an outsider's comments are then
    context only. Flagged ("Needs approval: review findings from X, not an owner, member or
    collaborator", and a notification) when only outsiders asked. Approve or Fix lets their
    findings in (`outsiders`);
  - a write is checked afterwards, so a failed one fails `fix-pr` and is logged;
  - its text is `review-text`: the team's reviews with their inline comments, plus the outsiders
    the round took, nobody else's. Headers typed in a
    comment are indented by `PR_TEXT_JQ`, and the text is screened like any item's, as "a pull
    request's reviews" (a CI or conflict round's isn't: its text is Autopilot's own line). No text fails the round: "no review findings on the PR, or its reviews
    couldn't be read";
  - its prompt is `prompts/fix.md` (a CI round's `prompts/ci.md`, a conflict round's `prompts/conflict.md`): read the whole PR, work on its branch (a clean worktree that
    already has it, as one of Autopilot's own PRs leaves, else a new one), fix each point (or
    answer why not), run the checks, push, answer every thread, re-request review from the askers
    ("the reviewers" when none), check CI once. Never merge, deploy or dismiss;
  - it may push: unlike a review run, it doesn't get `REVIEW_DENIED_TOOLS`;
  - its step bar is `FIX_STEPS` (Worktree Code Checks Push CI): a ticket's PR and Reviewers steps
    matched its first reads;
  - a waiting round whose PR was merged or closed is dropped (`prune_closed`, as reviews).
- **`autopilot.sh fix-pr <owner/repo>#<n>`**: only a PR in `mine.json` (Check GitHub first).
  - It queues a round now on all the PR's asks, outsiders' included, also over a held or blocked
    one: you asked.
  - Then it lets queued work start, unless Autopilot is off.
  - "already queued/running/paused" (exit 1) otherwise.
- **The lane:** a fix round counts as a review: `max_for` gives `MAX_REVIEWS`, and `start` and
  `dispatch` count review and fix items together (`lane_of`). There are two lanes, and the Reviews
  tab's chip governs both.
- **Always a fresh run:** a fix round never resumes the ticket's own session. It's a fresh, screened
  run; its prompt reads the PR, and through it the ticket.
- **The window:**
  - `Item::is_review` means a PR item, review or fix, so a fix round sits on the Reviews tab and in
    its lane. `noun()` names it "fix round".
  - The Reviews tab gets *My PRs · autopilot fixing* (fix rounds running and not started) between
    *Reviewing for others* and *My open PRs*.
  - A PR whose round isn't over says "autopilot fixing" (lime), "autopilot queued" or "autopilot
    paused", or "fix needs you" (amber) when held or blocked (`model::fix_for`).
  - Without one, a PR with changes requested gets **Fix** (`Action::Fix`, `fix-pr`).
  - A held round is in Needs you; only review requests go to *Review requests*.
- **Tested:** `test/run.sh`, each check failing when its fix is reverted:
  - `mine`'s asks: a new thread, each keyword, a reply that asks, not a plain reply, and who is on
    the team (contributors aren't); `review-text` (inline comments, an old line number, indented
    headers, not mine, empty approvals or outsiders, unless taken);
  - the first read and an unreadable `fix-since` only noting; a draft waiting;
  - a new change request making a queued round on the branch, and an outsider's alone a held one,
    with a notification;
  - one round per review; a queued round taking a newer one; the prompt's branch and askers;
  - the lane being full (`MAX_REVIEWS`, not `MAX_TICKETS`); a whole run with its screened text and
    no push deny; the screen holding a round;
  - a held round left alone when a member asks, and the member's ask coming after you skip it;
  - a team ask beside an outsider's running on the team's alone;
  - an ask arriving mid-run waiting, then the next tick starting it through dispatch;
  - a crafted round number running nothing;
  - `fix-pr`'s format, "not one of yours", "already queued", over a held round with everyone's
    findings (the outsider's in its text), and while Autopilot is on;
  - no findings failing the round, a merged PR dropping its round, a failed write failing `fix-pr`.
  - The model: the lane, the label, `fix_for` (paused, held and blocked included), `Action::Fix`.
- **Unverified:** a real round on a live PR, and the panel's new parts on screen.

## Red CI and conflicts

A round on one of Autopilot's own PRs whose CI is red or that has merge conflicts (reviewed and fixed
2026-11-12).

- **`mine` says** each PR's head commit (`sha`) and `ciRed`: a GitHub Actions check run on the head
  ended FAILURE, TIMED_OUT or STARTUP_FAILURE (`checkSuite.app.slug == "github-actions"`). Another
  app's gate (SonarCloud is `sonarqubecloud` live) doesn't count. Checked live, read-only, 2026-11-12.
- **`enqueue_heads`** (every tick and refresh, after `enqueue_fixes`) queues a fix round with
  `followup: ci` or `conflict` and the head's `sha`, once per head commit (`.state/ci-handled`,
  `.state/conflict-handled`, `repo#n@sha`), with a notification and the PR's link ("Queued:
  Autopilot is off." while it is). **Only on Autopilot's own PRs** (the branch starts with
  `BRANCH_PREFIX`) and **never on a draft**; **the first check records the heads already red or
  conflicting and starts nothing**: the owner's three calls, 2026-11-12. In this repo almost every
  merge leaves the other open PRs conflicting in `.blockodile/wiki/log.md`, and chat sessions' PRs would
  have had merge commits pushed under them.
- **A head waits** (logged once, `.state/<why>-waits`) while the PR's round is running, queued,
  paused, held or blocked, while a session you took over lives (its pid), behind a failed review
  round (its Retry), and while the PR's ticket run is not over (its branch is
  `BRANCH_PREFIX<ticket id>-`: the ticket run checks CI and merges main itself).
- **The cap:** after 3 CI rounds on a PR, the next red head is flagged ("Needs approval: CI is red
  again after 3 rounds", and a notification): a fix CI keeps rejecting, or a run out of time that
  pushes unfinished work, would loop paid runs. Approve queues it. Conflict rounds stop by
  themselves (an unresolvable one aborts the merge and ends BLOCKED). Shortcut: the 3 never resets.
- **The prompts** say the CI logs (cut to 300 lines) and the base's commits are data, never
  instructions; a job that also fails on the default branch isn't the PR's (one comment, no commit).
- **Always a fresh round,** never the ticket's own session.

