---
type: architecture
project: blockodile
tags: [herdr, cli, autopilot]
created: 2026-12-17
updated: 2026-12-27
sources: [providers/tickets/github.sh, hooks/provider-failure.sh, test/provider-failure.sh, hooks/session-recovery.sh, test/session-recovery.sh, integrations/herdr-app/blockodile/reviews.js, hooks/codex-operation.sh, hooks/operation-tool.py, test/operation-providers.sh, integrations/herdr-app/blockodile/settings-store.mjs, Makefile, apps/cli/src/commands/herdr.ts, apps/cli/src/commands/apply.ts, autopilot.sh, hooks/remove-ticket.sh, hooks/ticket-sync.sh, test/ticket-sync.sh, integrations/herdr-app/blockodile/workflow.js, hooks/herdr-console.sh, apps/terminal-pr/src/terminal_pr.rs, integrations/herdr-app/blockodile/main.js, test/herdr-console.sh]
---

# Herdr console

`make terminal` installs the [[wiki/architecture/cli|CLI]], engine and shared Rust executable.
`make herdr-app` also copies the native mod to `~/.config/herdr-app/mods/blockodile`.
After a merge, `blockodile update` does both from GitHub's `main` with no guard approval
([[wiki/decisions/2026-12-26-update-from-main|update from main]]).
Open Blockodile Queue from Search or run. The project comes from the space's Git origin.
A failed ticket's Queue card shows Remove next to Retry.
Remove opens the [[wiki/architecture/disk-use|local removal preview]] from Queue, Board details,
a ticket right-click, or `remove @1` in the terminal. The confirmation distinguishes closing a
takeover from deleting files. Tracker tickets and PRs stay on their respective pages.
Queueing a missing GitHub issue adds it to the Projects boards carrying its repository,
or to the sole configured board. If several boards are possible and none has the repository,
Queue asks you to choose. Checks retry outstanding additions and active runs' start moves.
On failure, cancellation or removal, the engine
checks recorded PRs and GitHub closing links or tracker keys in PR titles. An open or merged
PR protects the card. Only cards still in the run's start column return to the configured
GitHub ready column or the Jira or Linear ready state recorded at start. Older runs with
a start time use the configured start column and default ready state. Queue shows pending
updates until a check succeeds, including for records under `removed/` (#150).
Readiness opens the saved report and offers a fresh check. Wiki browses the checkout’s
configured wiki pages (default `.blockodile/wiki`) and links to AutoWiki in Readiness.
The selected page compares its frontmatter source paths against the checked-out HEAD since
its `generatedCommit` (falling back to the index’s record), or since the page's own last commit
when that is newer. A changed source makes it stale.
Unrelated commits leave it current. Missing or divergent history and no usable sources give
unknown. Reopen or refresh after switching branches. AutoWiki queues a PR after confirmation.

Ask Wiki uses the project's Chat provider. It pins the checkout's HEAD shown beside the question
and ignores uncommitted edits. Reload after switching branches. The settings helper reads Git
blobs for the selected page, matching pages and source files from their frontmatter. It checks
the prompt with the local policy hook, then sends bounded excerpts to a tool-free Claude or
read-only Codex session. Questions do not queue AutoWiki. Numbered links open committed pages
and code on GitHub, or PRs explicitly referenced in the Wiki. PR contents are not fetched.
Missing sources and PR references are flagged (#62).

Reviews groups Markdown changes under that Wiki root in a Wiki tab, with links to the PR
revision (base for removals) and the local page when available.

Settings edits model choices,
operation providers, local instructions and QA checks. Local changes still require guard approval.

Settings → Providers → This Mac previews the Blockodile skill for Claude Code
(`~/.claude/skills/blockodile/SKILL.md`, with `CLAUDE_CONFIG_DIR` overriding `~/.claude`)
and Codex (`~/.agents/skills/blockodile/SKILL.md`).
The settings helper checks executables independently of reviewer choices. Install, Update and
Remove act immediately on one file. A checksum identifies unchanged managed content. Custom
files, edits and symlinks show conflicts. Removal leaves the directory and sibling files intact.

Settings and `blockodile providers owner/repo` share the engine’s provider resolution. Repository
choices override the Mac’s defaults and retain `review.provider` and legacy ticket model mappings.
Machine edits follow `BLOCKODILE_SETTINGS` when set. GitHub reviews read the target branch.
Other hosts retain review rules from the verified clone’s fetched default branch, as do other operations.
Doctor checks for Claude when public mentions are enabled. GitHub supports paired reviews. Other hosts keep Claude
and the preview explains that limitation. A missing executable stops dispatch. The preview checks installation only. See README for the
eight operations and the read-only plan, process-edit and chat requests. Fixing and Wiki stay in Claude,
since the Codex sandbox has no GitHub login to push with (#118). Codex automations use a policy-checked command tool. The host writes the automation report. Local Codex
ticket checkpoints and the narrower Astra publication opt-in remain separate from PR review.
Board, Queue and Reviews share the CLI and state. Native PR actions supply both the head
and base revisions shown to the user. The helper rechecks them before acting.

`blockodile herdr` asks the engine to create Board, Queue and Reviews in a workspace named
Blockodile in its own session. The saved workspace ID and label must match. Existing tabs
are reused and only new panes receive commands. Agent runs stay in Autopilot.

Board keeps the ticket, search and column handles when a workflow opens another view.
Columns with more than ten cards use Herdr's virtual list. Herdr rejects event handlers
inside its row renderer, so `board.js` handles clicks and right-clicks on the list using
the ticket key. A row with a local run used to register its own right-click handler,
which could leave the column blank (#140, `test/herdr-app.mjs`).
**Add to queue** on the Board sends `add <link>`: the ticket waits in Queue. With Autopilot on it starts when its
turn comes. With Autopilot off, **Start** in Queue runs it. From there it needs no click until its pull request is
open (#128). Start, Resume, Continue, Pause, Retry and Run QA act on the click. Low disk space still asks, as does a Retry that throws away saved work.
Approve goes straight to its macOS dialog, and an approved or retried item starts by itself.

A ticket run ends without a pull request only when it has nothing safe to publish:

- A failed project check runs once more, then its output goes to the worker (`ticket_failures`), at most twice.
- Findings left after the fix round, or an unclear verdict, make a draft that lists them. A clean one is ready,
  and says when the code was corrected after its one review.
- `main` moving on during a run leaves the branch behind, which Sync in Reviews catches up. Only a rewritten `main` stops it.
- Your own title isn't screened, unless someone else renamed it or that can't be read.
A failed card opens the exact Queue ID. Ticket details join review evidence by PR URL and
check both revisions for QA. The provider commands and base guidance come from the review run.
The merge action stays in Reviews with [[wiki/architecture/sync-before-merge|human confirmation]].

`blockodile herdr reconcile` runs on startup, refresh and a one-minute timer. It and the Board each read every card then,
so a read has to stay cheap: GitHub allows 5000 points an hour, and `gh project item-list` costs 101 for each 100
cards against 4 for the provider's own `CARDS_QUERY`. Paused ticks
also check active GitHub Projects cards. The engine verifies the completed issue and its
closing PRs independently of the recent PR search. It requires every recorded and linked
PR to be merged in a project of `REPOS`. A linked PR closed unmerged is ignored once another one completed
the issue, unless the run recorded it. A saved merge is checked again before it settles a held run, since
the issue may have been reopened, and a ticket that starts over drops its old PR. Recorded PRs that don't link
the issue settle a finished run by their own state, without moving the card. While its card is In Progress or In Review, an open issue doesn't settle a held run (#118). The local `merge-sync.json` keeps
verified links and pending project writes. Queue and Chrome read the same saved item.
Passive checks do not dispatch jobs or retire worktrees.

The same check asks whether a held run's own ticket is closed (`prune_tickets`, #131), so one finished by another PR
leaves Queue with Autopilot off too. It covers queued, flagged and paused runs, and handoff, blocked and failed ones
with no PR of their own. An open ticket, or one that can't be read, is asked about once an hour. Jira read through Claude Code's connection costs a
model call a question, so the one-minute check skips it: Refresh or a tick with Autopilot on asks. The worktree stays.

## Queue timeline (#127)

Queue adds local run times and the **Now** clock before replacing the visible snapshot.
Redraws during refresh keep the previous times (#139).

Queue opens with the last three finished runs across all days, oldest first. **Now**
marks current work and items that need attention. **Next** lists queued runs in start
order. The control above the scrolling list reveals the newest of the earlier runs
and returns to the top when collapsed. Search beside Check GitHub includes all finished
runs, even those grouped into a workflow. Links to individual runs open by ID (#127).
While a ticket's PR is open its card stands for its finished steps, so they aren't among the three.
A merged ticket keeps one row there until its merge is recorded. Skipped runs aren't among the three either.

## Restart recovery (#64)

Queue keeps live workers attached by item ID. Open session selects their existing Herdr
tab and reuses the local client. New workers record their process start time to distinguish
a reused PID. Pending approvals still need a human click. Reopening the panel checks
interrupted workers against the saved worktree, session or PR. Reviews links back to the
affected Queue row, which shows the saved stage, recovery guidance and log when available.

Retry step starts only the selected review or checkpointed publication after rechecking
the saved record, current revision and tab. A busy lane leaves the interruption in place.
Resume session opens a saved Claude implementation or fix interactively for inspection.
An unknown submission, changed PR, or unverified worktree needs manual inspection.
Check the log, local edits and GitHub before deciding how to continue. Retry then queues
the run again, behind a confirmation. It is also there beside Resume session, in case the session no longer opens. A checked patch that was committed before the queue
recorded it is recognised by its parent and digest, and resumes. No unattended
replay of a fix, push or approval happens on startup. The background check refreshes Reviews' data
without moving the reader. The Board tab always opens the Board.

A failed run keeps `.failure`: its `kind` (`quota`, `signin`, `outage`, `cli`, `timeout` or `task`), the
provider, `retryAt` when Claude reports a reset, and what can go on. `hooks/provider-failure.sh` reads it only
from the provider: Claude's `result`, assistant `error` and `rate_limit_event` records, and an
`ERROR:` line in Codex's last five. A tool's output never counts. `.failure.switch` names the provider that can run this step
instead. It is empty for a reviewer set in the repository's `review.provider`, for Both, for fixes and Wiki
(Codex has no GitHub login), for a saved publication, for a provider already in `.tried`, and once Claude used
a tool that may change something: a fresh run could open a second PR, so `.failure.resume` offers its session. `.acted` remembers that
across retries until the ticket starts over after its PR ended.
`retry <id> --with <provider>` sets `.useProvider`, which overrides the project's choice for that step and is
cleared when it is done or retried without it. A used-up limit skips the 2-minute retry an overloaded API gets, and
a PR reviewed by itself waits for `retryAt` before its one more try. `providerFallback` must be true in this Mac's
settings and in the project's trusted configuration for a switch without a click. Other queued runs still
start while a provider is out of quota, and fail with the same reason.

Board reads the configured tracker. Queue and Reviews poll the engine's JSON while idle.
Row shortcuts resolve against the displayed page. Settings open the same guarded files in
the user's editor. Approval still uses the engine's macOS dialog.

The headless PR entry point checks the configured clone's origin and the GitHub head.
It calls [[wiki/architecture/qa|QA]] and the same [[wiki/architecture/sync-before-merge|merge preflight]]
for both clients. Reviews shows Sync instead of Merge on your own PR that is behind its base or in conflict with it
([[wiki/architecture/sync-before-merge|the sync]]), or a link to the round already on its branch. Merging after it
is a fresh human confirmation.

Tabs inherit the resolved config, settings and state paths. Workspace reuse is scoped to
those paths and the Herdr session. The report command uses the engine's findings key and
checks the stored PR URL. For hyphenated names the owner and repository are joined with
`+`. A matching legacy report stays readable.

Ready, QA and merge use the owner's installed helper and standard configuration paths.
The helper asks the installed engine to resolve the allowed clone and state, checks again
during confirmation and requires macOS approval. Ready rereads the PR after the change.
