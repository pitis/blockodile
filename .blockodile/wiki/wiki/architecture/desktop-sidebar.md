---
type: architecture
project: blockodile
tags: [desktop, sidebar, tickets, projects]
created: 2026-11-11
updated: 2026-12-15
sources:
  [
    apps/desktop/src/main.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/branch.rs,
    apps/desktop/src/project_page.rs,
    https://github.com/pitis/blockodile/pull/69,
  ]
---

# The sidebar

The window's left column: each project with its Board, its tickets' chats and its sessions (part of
[[wiki/decisions/2026-11-11-ticket-first-window|the ticket-first window]]).

## What it lists

- **Each project's first line is its Board** (`board_row`; `sidebar_lines` puts it after an
  unfolded project's header, tested): its page, as a click on its name shows it, lit while it shows
  (the name is lit instead only while the project is folded). It's no row: no number, no mark, and
  mod+number and the walks don't count it. The owner, 2026-11-23: "for each project, the first item in
  the list, is the board only. so then we only have the chats per ticket and sessions".
- **Only an item whose run started is listed** (`model::sidebar` and `Item::has_run`, tested):
  one with a `session`, or running now (`start` marks it running before the run writes its session,
  `autopilot.sh`), its chat. One that never ran (queued, paused, flagged, skipped, cancelled, or failed
  before its run began) is on the Queue page, and a project's ticket on its Board too, whose card says
  why it waits (`held_line`); a review, fix round or mention is on no Board. A Retry drops the
  session, and a fresh run the screen flags goes back to `flagged` without one: either leaves the
  sidebar until a run starts again. A ticket waiting on its first run has no Install chip (Settings
  and ⌘K keep Install) and no ⌘K "Ticket" row, which are the sidebar's: such a ticket is found with
  the Board's Find, or on the Queue. "Show N finished" counts only what it would
  bring back. The owner approved these from the mockup ("yes like its now").
- **▶ Start from a project's page follows the ticket only once its run starts** (`follow_started`,
  `has_run`): one that waits (no free slot, Blockodile not installed) has no row, so the page stays,
  its card saying why, and the selection goes to its row when it runs, if the page still shows.
- `Desktop::rows`, as (group, row), put together by `grouped` (tested): for each Herdr project, its
  tickets, reviews and fix rounds, then its sessions; last, under "Other tickets", the items of no
  project here. A project whose sessions are all a grid's hidden shells still lists its items, if
  one has run: with none listed, it has no header and no Board (only a group with rows is drawn).
- **Whose ticket it is** (`model::item_project`, tested): the first project whose folder's origin
  remote names the item's repository, compared without letter case as the Board does. Two projects
  on one repository (a second clone, a worktree): the first in Herdr's order takes all its tickets.
  The item's repository (`model::item_repo`) is a pull request's own, else the one a GitHub key names
  (`owner/repo#12`), else its first pull request's (`model::pr_repo`: GitHub's, Gitea's, GitLab's and
  Bitbucket's links). So a Jira or Linear ticket comes under its project once its run has opened a
  pull request, and sits in "Other tickets" until then, as does a repository with no project in the
  window. A project Herdr dropped (kept) takes its tickets too, after Herdr's own (#35: its group is
  `kept:<folder>`, `kept_group`; `homes` puts Herdr's projects first, tested), and keeps its Board row.
- **Each project's repository** is read once per folder, in the background (`read_repo_once`, the
  Board's own cache), when Herdr's projects are read, kept projects' folders included. Until a folder's read lands (at launch, or
  when a project is first seen) its tickets are under "Other tickets". The answer is kept while the
  window runs. When git couldn't say (no origin, not a repository, a folder on a drive that's
  away), its words are kept too: the project's Board shows them, and its Refresh reads every such
  folder again (`reread_repos`). A remote changed under an open window (a rename) is read again only
  after a restart, or when Show GitHub issues gives the folder GitHub's name.
- A finished item whose PR is over stays out until "Show N finished" is pressed (`model::sidebar`).
  One that never ran (its ticket closed while it waited) doesn't come back with it.

## One conversation per pull request (#68)

- **A ticket's run, and the reviews and fix rounds on each pull request it opened, are one row and
  one chat** (`model::threads`, tested with the #56/#67 sequence): `#56 Show disk use · PR #67`
  from the first run to the merge (`model::thread_name`; `· 2 PRs` for a ticket with two). A pull
  request no ticket here opened (a Review now, a review of someone's) is a conversation of its own,
  `PR #67 Title` (`Review #61 Title` for someone's). A mention keeps its own row, even on the
  ticket's PR, and its `prs` (the PR it answers on) never claim that PR's rounds: the engine lists
  items newest first, so a later mention comes before the ticket. The runs stay separate items in the engine: only the window puts them together.
- **Its identity is the repository's whole path and number** (`model::pr_id`, from the ticket's
  `prs` links; a round's own `url`, else its `repo` and `number`), compared without letter case:
  blockodile #67 and perch #67 are two conversations, and so are two tickets, and so are GitLab's
  `g/s/r!5` and `other/s/r!5` (not `pr_repo`'s last two names). The last route followed by a number
  is the PR's, so a repository named `pull` keeps its PRs.
- **The selection is the conversation's first item** (its ticket): a round picked on the Queue or a
  Board, or restored after a restart, selects its ticket's row (`thread_sel`, in `select` and after
  each read). **What it is about now is its active run** (`model::thread_active`): a run going
  or held in its tab (a done ticket taken over, `shows_tab`), else a round stopped for you (failed, blocked, behind, flagged), else one waiting to start, else
  its ticket. The row's words, mark and chip, the chat's message box, the run page, ⌘K's and the
  right-click menu's rows, Remove from list, the terminal block and its Herdr tab (Autopilot names
  each run's tab by its own id: `session_pane`) and Alt+↑/↓ on a queued round all go to that run
  (`selected_item`); Alt+↑/↓ moves the run picked on the Queue first (`picked`), as two PRs of one
  ticket can each have a round queued.
- **No "ready for you" while a round is pending** (`Item::rounds_pending`, set by
  `model::mark_rounds` when the snapshot is read): a ticket whose review or fix round is going,
  waiting or stopped has no Review chip, no lime mark and isn't counted in the Queue's reviews, and
  says `PR #67 is under review` (`row_says`; `A PR is under review` for a ticket with several); the round itself shows (or, stopped, is counted).
- **The chat shows each run under a header, by when each last started** (`model::chat_order`;
  `round_title`: `Ticket run · …`, `Review · …`, `Fix round · Fixes pushed`), each from its own
  transcript (`read_rounds`, `thread_lines`); the live run's is the one followed. A ticket's run
  resumed in its own session (sending findings) reads last, where the chat scrolls, and the earlier
  runs still show while the live run's transcript isn't written yet.
- Trap: **a round run twice keeps only its last session.** The engine writes one item per pull
  request's review (`findings-<repo>-<n>`) and fix round (`fix-<repo>-<n>`), anew for each round,
  so the chat shows each kind's latest run; an earlier round's transcript stays on disk, unlisted.

## A ticket's row

- Its name (`model::row_name`): `#<n> Title` under its project, `Review #<n> Title` or `Fix #<n> Title`
  for a pull request's, and its whole label in "Other tickets".
- What it is doing, in words that claim no more than its record says (`model::row_says`): "Waiting
  for your answer", "PR #<n> is ready for you", "Stopped: could not reproduce it", "Queued", or why
  the engine holds a queued one ("Waiting: Blockodile isn't installed on this machine"), a run's
  own line while it runs. Why a run stopped is short here; its page says it in full once its log is
  read ([[wiki/architecture/desktop-run-page|A run's page]]), and a run that left no reason says
  "Stopped: open it to see why" (a model Claude Code doesn't know reads so: only the log tells).
- What it needs from you, a chip at its end (`model::row_needs`): **Reply** on a blocked run and
  **Review** on a finished ticket whose pull request is open are the row's own click, which opens the
  ticket. A run that failed or is behind main has the action its page offers first
  (`needs_you_actions`): **Continue** while it has a session, else **Retry** (a listed failed row
  has one, but for the moment between its start and its session). That one runs at a
  click, once while it is in flight, as the page's button does. The card and the mockup said "Retry"
  for every stopped run; Continue keeps the work a run did. A flagged ticket has no chip: Approve
  comes after reading what was flagged, on its page.
- A finished ticket whose pull request is open has a mark of its own, the pull request icon in lime
  (`Mark::Review`, `model::ready_for_you`). It read as the green done dot: on 2026-11-11 perch had
  four of those, each waiting on the owner. A review's or a fix round's pull request waits on someone
  else, so those keep the dot.
- **"Open" is as far as the last check knows**: `prEnded` is written by `autopilot.sh ended`, once a
  minute while you are in the window, so a PR merged since reads as open until the next check. When
  that command can't run, or a PR couldn't be looked up (`ended` fails naming its
  ticket, and autopilot.log names it too), the footer says so ("Couldn't check which PRs ended:
  …"), once for each thing it has to say: a PR that never resolves doesn't bring it back every
  minute.

## What follows a picked ticket

- **The Board**: its project is the ticket's (`follow_project`). A ticket of no project here leaves
  the Board on the project it showed; with none shown yet (such a ticket picked at launch) it still
  says "Pick a project's session or ticket to see its tickets."
- Its project unfolds, as a picked session's does.
- Not the title bar and the right-hand panels: they read a picked ticket their own way
  (`selected_project` is a session's only).

## A project's + and its name

Both show the project's page, as its Board row does: its board, and a box where Claude adds or
changes its tickets ([[wiki/architecture/desktop-project-page|A project's page]]). While it shows, its Board row
is lit (its name, while the project is folded) and no other row is.

## What steps over the tickets

mod+↑ and mod+↓ land on a project's first session (`next_project`), and so do a double-click on a
project's name and a right-click on its header (`select_in`, `first_session`): each passes the
tickets that lead its group. With nothing selected the window picks a running item, else the first
session (`default_selection`). Numbers held with the modifier count every row, tickets included, so
a session's number moves when a ticket above it comes or goes.

## Traps

- **Show N hidden** under the rows: the tickets taken off the list with Remove from list
  ([[wiki/architecture/desktop-menus|the menus]]), back on it with a click. It counts those
  that never ran too: they come back to the Board and the Queue, not the sidebar.
- **A folded project hides what needs you in it**: its header shows only how many rows it holds. The
  sidebar's first row, Queue, says how many wait on you in every project, and opens
  [[wiki/architecture/desktop-queue|the Queue page]].
- **A session dropped on a ticket's row or a Board row does nothing**: the project's header and its
  sessions' rows take the drop.

## Unverified

The one-conversation row and chat (#68): unit tests only; the window wasn't captured for that PR.

On screen, the Board row. All the rest: unit tests only (which project takes an item, the rows' order, each row's
name, words, chip and mark, the walk past the tickets). The window was not opened for this card.
