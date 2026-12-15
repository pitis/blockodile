---
type: architecture
project: blockodile
tags: [desktop, palette, menus]
created: 2026-11-02
updated: 2026-12-03
sources:
  [
    apps/desktop/src/menu.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/branch_view.rs,
    apps/desktop/src/projects.rs,
  ]
---

# Right-click menus

blockodile.dev's docs (/docs/keyboard): "Right-click menus call the same commands, so mouse and
keyboard cannot drift", and Remove project is on the "context menu on empty row"
(/docs/keyboard/shortcuts, /sessions). Nothing more is specified, so the menus hold **⌘K's own
rows for what was clicked**, taken from the same list the palette ranks (`palette_all`), with
the same labels and chords. A menu adds no action of its own.

| Right-click on                          | Selected or focused first                        | Rows (`menu::holds`) |
| --------------------------------------- | ------------------------------------------------ | -------------------- |
| A session's sidebar row                 | the session                                      | New terminal, New: <launcher>, Rename session, Move session up/down, the title bar's Git rows (Copy branch, push, pull, its PR), an agent to start once its own left the shell; Copy path and Show in folder (its project's, and its own folder's when it works elsewhere); Close session |
| A project's header                      | its first session, unless one of its is selected | Open board, Rename project, New terminal, New: <launcher>, Move project up/down; Show in folder, Copy path, Open on GitHub; Remove project (closes its N sessions) |
| A project herdr dropped ("No sessions") | nothing                                          | Remove project: <name> |
| A ticket's or review's row              | the item                                         | its actions (Approve, Retry, Skip…), Move to <column>; Open ticket, Copy link, Copy branch, Show worktree in folder, Open pull request; Remove from list |
| A card of the ticket board (a project's page, or the Board tab) | the card (picked)                | Start, Open details, Move to <column>; Open ticket, Copy link |
| A block (header or body)                | the block (focus)                                | Fullscreen, Zoom in/out, Add Shell command, a shell's Restart and Change command; Remove focused block |
| The terminal                            | its block                                        | the block's rows and the session's |

## More rows, in groups

The owner: "right clicks need more settings, like removing a session, etc". So a stopped ticket can
be taken off the list, a project with sessions can be removed, and a board card has a menu.

- **Three groups, a thin line between** (`menu::section`, tested): what you do, what copies or
  opens, and what removes. The removing rows are red and ask once, as Close session does: each is
  `risky` in ⌘K, so a pick opens ⌘K armed on it.
- **Remove from list** (`hide_item`): the ticket leaves the sidebar,
  [[wiki/architecture/desktop-queue|the Queue]] (its counts too) and the menu bar (its icon and
  panel take `Desktop::listed`), and stays on its tracker and in Autopilot's state. Kept in
  `projects.json` (`hidden`: its id, with what its record said then, `model::hide_stamp`), so it
  stays gone across a restart and across Autopilot's checks.
- **Not a ticket a run is on or about to be** (`model::hide_refused`, tested): queued ("It's up
  next: skip it first…"), running, or a session you took over. Nor one with a command in flight
  (a reply being sent). Either would go on unseen.
- **It comes back by itself when it has news** (`model::hidden`, `model::back`, tested): a run of
  it is going or about to (a Retry from the menu bar's panel still reaches it), or it waits on you
  (an answer, a review, a stop) and its record moved since: a new status, a new run's times, a
  review's next round. A stopped ticket you removed stays gone; retried, or stopped again, it is
  on the list again, for good. **Show N hidden**, under the sidebar's rows (⌘K's Show hidden
  tickets), puts them all back, for good, and says how many.
- **Remove project** is offered for the selected session's project, not only one whose folder is
  gone, and its row says what closes with it: its sessions and the shells of their blocks
  (`model::remove_project_says`: "closes its 2 sessions and its 3 shells"). It closes the Herdr
  workspace and forgets the project (`close_project`). blockodile.dev's docs offer it "only for
  projects with zero terminals": the owner asked for more. Their queued TODO tasks go with
  the sessions, as for Close session.
- **A board card's menu** (`On::Card`, `card_palette`, `model::card_rows`, tested): the card is
  picked first, and its rows are ⌘K's while the Board shows: on a project's page, or on the chat
  block's Board tab (its right-click stops there, or the block's own menu would open over it).
  Not under the Queue, and not for a card a Find hides. Start only while the card can start.
  Move to <column> is a drop on that column (`move_ticket_to`), asked first as it writes to the
  tracker, and not offered for a ticket a run is on (Blockodile moves its card itself).
- **Open on GitHub** when the project's remote is on a host named like GitHub (`project_web`; a
  shortcut: an Enterprise host opens github.com too); links open only as web links (`open_web`).
- **A command is listed once in ⌘K** (`model::once`, in `palette_shown`): the picked card's rows
  and the selected ticket's can be the same commands. A menu takes its rows from the whole list,
  so a card's menu keeps the card's.
- **A menu holds its own rows only** (`menu::holds`, tested): a session's takes its project's
  folder rows and its worktree's, not a picked card's link; a project's takes its own folder, not
  the selected session's worktree.
- **Missing on the first right-click:** a ticket just selected has no Copy branch or Show
  worktree in folder until its worktrees are read, as a session's Git rows; Move to needs the
  board read, and is filtered by a Find left typed there.

**Not built, with why:**

- **Open conversation and Reply** on a ticket: a right-click selects the ticket, which is what both
  would do (its page, with the reply box, shows).
- **Restart agent** on a session: nothing here can stop a live agent safely. Once it has left the
  shell, the menu offers the agents to start there (the chat's own rows).
- **Assign to me** on a card: no provider has a command for it (`autopilot.sh` and its providers
  are guarded files; it is its own change).
- **Project settings**: a page of its own in [[wiki/architecture/desktop-settings|Settings]].
- **A menu on a Queue row**: a right-click selects first, which would leave the Queue.

- **Selecting first** is what makes the rows the right ones: ⌘K's rows act on the selection and
  the focused block, as a left click would make them. The layout's own rows (Reset layout, Layout:
  …) aren't in a block's menu: they aren't about the block.
- **A pick is a click on that row in ⌘K** (`Palette::press`): most run at once; a risky one
  (Close session, Remove project, a Git push) opens ⌘K armed on it, and ↵ runs it; a rename turns
  the row into its field. So the confirmations are ⌘K's, not a second set.
- **Drawn by gpui** (`deferred(anchored())` at the pointer, kept inside the window), not an
  AppKit `NSMenu`: a native menu runs its own event loop inside gpui's event handling, and would
  need an Objective-C target for its items. A click outside closes it, and so does any key (the
  key does nothing else). Web modules' pages hide while it is open, as under ⌘K: a native view
  would draw over it. A web page's own body keeps WebKit's menu: its header gets the block's.
- **The menu holds the keys** as ⌘K does (`focus_block` and render's refocus wait while it's
  open): right-clicking a session not selected selects it, and its terminal took the keys on the
  next frame, so Esc reached the agent (interrupting Claude) and the menu stayed.
  Closing gives them back to the focused block, unless the window had them before (a TODO line or
  comment being typed keeps its draft).
- **The click that closes it does nothing else** (a left click outside is swallowed, as a native
  menu does: it would otherwise push from the title bar's chip); a right-click elsewhere opens
  that menu. In ⌘K a double click is one press, so a risky row armed by a pick right under the
  pointer can't be clicked through unread.
- **A pick runs only while ⌘K still has that row** (the menu's rows are a snapshot; a poll may
  have taken one). A project's menu opens only once one of its sessions is selected (its rows act
  on the selected session's project). Ctrl-click isn't a right-click here (gpui reports it as a
  left click with Control).
- The rows are read when the menu opens, launchers and modules re-read first as ⌘K does: the title bar's Git rows of a session just selected
  show once its branch is read (they're missing on the first right-click of a new selection).

Tested: which rows each menu holds and their groups (`menu.rs`), a card's rows, the hidden rule
(`model.rs`), `hidden` in `projects.json` (`projects.rs`). On screen **unverified**.
