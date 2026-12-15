---
type: architecture
project: blockodile
tags: [desktop, queue, autopilot, tickets]
created: 2026-11-11
updated: 2026-12-15
sources:
  [
    apps/desktop/src/queue_page.rs,
    apps/desktop/src/project_page.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/layouts.rs,
    apps/desktop/src/dock.rs,
    autopilot.sh,
  ]
---

# The Queue page (the Queue panel since #31)

**Since #31 it is no longer a page: it is the right panel's first tab** (`Panel::Queue`, the list
icon, first on the rail and first in the column; `queue_panel`). The sidebar's Queue row, the
footer's count and ⌘K's Open queue open it (`open_queue`); its ✕ or rail icon closes it. It is one
line, time running down it (`model::timeline`, tested on the demo data):

Since #45 it is drawn as the mock-up linked from #31 ("The Queue as a timeline"), element by element
(the owner, 2026-12-15, on the panel #33 built: "how tf did it get to this?"). Each row is a gutter
(a time, a place number, Now or Next), a rail with its mark, then the row (`tl_row`). Under the
header (Queue, Check GitHub): the start switch, "Starts work by itself" or "Starts nothing by
itself", and the tickets at once. The at-once chips, Run now and ▶ Start copied ticket left the
panel: they are in Settings → Runs and ⌘K.

- **Earlier**: what ran, oldest at the top: over (done, cancelled, skipped), stopped (✕, red) or a
  PR waiting for your review (lime). Quiet lines, no buttons: its finish time, its title, then its
  key and what came of it ("merged as PR #49", "stopped: …"; `model::earlier_says`, tested); a click
  opens it. The newest 3 that are over show (`EARLIER_SHOWN`), "Show N earlier today" opens up to 30
  (`EARLIER_MOST`, a `shortcut:`), "Show less" folds them. **A stopped run or a PR for your review is
  never folded** (`model::earlier_shown`, tested), so nothing the sidebar counts goes out of sight.
- **Now** (lime, the clock on a hairline): what runs, as a card (its minutes against its limit,
  what it's doing, a bar of the time used: `model::run_time`, tested; Open session and its
  actions), then the sessions asking in their terminals, then what's held on you (amber card: why,
  and its buttons): a question, a flagged ticket, main moved, or a status the window doesn't know.
- **Next** (a dashed line; "Drag a row, or Alt ↑ ↓, to change what starts first"): queued and paused by `[queued, rank, id]`, the order `ids_where` starts
  them (id breaks a tie: a scan's reviews share a second and have no rank) (`model::up_next`; a paused one keeps its place), numbered, each a quiet row (a grip, its title, its key and kind or why it's held). A queued row moves by its ↑/↓
  (shown on hover, with Start now, or Unpause on a paused one), Alt+↑/↓ on the selected item, or a drag onto another row
  (`model::places_to`, tested), each one `autopilot.sh order <id> up|down <places>` (`reorder`, one
  at a time per row, 30 s at most), so the next start goes by the new order (`test/run.sh` "# up
  next, reordered"). The engine takes one lock for the whole move and gives every queued item the
  queued time of its new place and its place as rank, so a move among items tied to the second is
  one place, and two moves at once can't each write from the order the other changed. Up next is
  one list of every lane; tickets and reviews still start in their own slots (`MAX_*`), and an
  automation's run in a third lane of one ([[wiki/architecture/automations|Automations]]), so a
  ticket moved above a review starts no sooner (a ruling of the review of #33).

The rest of this page describes what the panel kept from the page: its top (start switch, at-once
limits, ▶ Start copied ticket, Check GitHub), its rows' buttons and the sidebar and footer counts.

Every ticket, review and fix round Blockodile holds, in every project (part
of [[wiki/decisions/2026-11-11-ticket-first-window|the ticket-first window]]). The
owner: "we can see a real queue of all the tasks". Before, they were spread over the sidebar, the
Needs you and Queue blocks (added from ⌘K) and the menu bar panel.

## Getting there

- **The sidebar's first row**, "Queue", with how many wait on you ("7 need you", amber; "Nothing
  needs you"), lit while the page shows (`queue_link`).
- **The footer's left**, which says the same in words: "1 question, 4 pull requests to review, 2
  stopped" (`model::footer_says`, tested). It took the place of "Herdr session autopilot".
- **"Nothing needs you" is said only of a state that was read** (`model::nothing_waits`, tested):
  "Loading…" before the first read, "Status unknown" when it failed, "Needs your approval" while
  Autopilot's files wait for one, "Runs wait" while the engine holds every run. Both are dimmed
  while the last read failed.
- **"Runs wait: Blockodile isn't installed on this machine"** starts it, amber, while the engine
  holds every run (`model::engine_wait`: the `wait` that autopilot.sh's `json` gives each queued item,
  `policy_why`'s reason, cut to its first clause; `runs_wait`). "Needs your approval" stays beside it,
  "Nothing needs you" never. Not the item's "Waiting: " note: only a start clears that one, and a
  resumed item keeps its own. `json` asks the CLI again only while a wait was told (`once/policy-wait`),
  and clears the notes once runs may start (`policy_tell`). Tested in `model.rs` (the reasons read
  from `policy_why` itself) and `test/run.sh` "# the policy". Why: on 2026-11-15 two tickets sat
  as "Queued" for hours while the reason was only in their records.
- **"· starting by itself is off"** ends the footer's sentence while the switch is off: the title
  bar said "Autopilot · Stopped" at all times, and a queue that never moves would otherwise look
  quiet.
- **⌘K's Open queue.**
- It is `Page::Queue`, the second page beside [[wiki/architecture/desktop-project-page|a project's]]:
  the grid's chords do nothing under it, the Board tab of the grid it hides takes no key, Escape
  leaves it, and picking any row of the sidebar or the page shows the selection again. Opened from a project's page, that page is left first, so its board
  goes back to the selection's.

## Its groups

`model::queue_groups`, tested: every item `autopilot.sh json` lists is in exactly one
(`model::queue_group`), and a group with nothing in it isn't drawn.

| Group                   | Holds                                                                    | In the order                |
| ----------------------- | ------------------------------------------------------------------------ | --------------------------- |
| Waiting for your answer | blocked runs, and sessions whose agent asks in its terminal              | as listed                   |
| Ready for your review   | finished tickets whose pull request is open (`ready_for_you`)            | as listed                   |
| Stopped                 | failed, behind main, flagged, and a status the window doesn't know       | as listed                   |
| Running                 | running                                                                  | as listed                   |
| Up next                 | queued, then paused                                                      | Autopilot starts them in    |
| Done                    | done (not ready for you), skipped, cancelled, with "Today · n done · $"  | newest first, the last 30   |

- **Done is not on the card**, which names five groups and asks that every item be in one: the
  finished ones go there, with what the Queue block's Done tab had.
- **A status the window doesn't know is Stopped**, with its word as its line: seen, not filed away.
- **Flagged is Stopped too**, and counted as stopped: it never ran, and waits for you to read it.
- **Done draws its newest 30** (`model::DONE_SHOWN`, a shortcut: Autopilot never deletes an item,
  and the page is drawn at every frame a terminal prints); "N earlier aren't listed" says the rest.
- **With Autopilot unreadable** the page says why in place, and still lists the sessions asking in
  their terminals.
- **What waits on you** is the first three groups' count (`Desktop::waiting`): the sidebar's number
  and the footer's sentence.
- **A ticket taken off the list** (Remove from list, [[wiki/architecture/desktop-menus|the menus]]) is in
  no group and no count until it has news for you.

## A row

Its mark (`row_mark`), its project (its repository's name when no open project has it), its name as
the sidebar has it (`row_name`), one line saying why it is there (`model::queue_says`, tested), and
its buttons.

- **The line:** a blocked run's question as it asked it; what was flagged, in the screen's words;
  why a queued one waits (`model::held`: first the engine's own wait, `engine_wait`, then an approval
  waiting, its lane's at-once limit, or "starting by itself is off"); a finished one's time, its cost when it has one, and what it said
  it did; else the sidebar row's (`row_says`). A review also says whose pull request it is.
- **A Now card's buttons** (`model::queue_buttons`, tested), in the mock-up's order: what carries
  it on, lit (Approve, Continue); then Reply, Review or Read it, which opens the ticket as its
  sidebar row does (a run: Open session); then Skip, or a run's Pause. Take over and Retry are on
  its page and in ⌘K (`model::item_actions`); Retry stays on a card with no other way on. Each
  runs `Desktop::act`, once while it is in flight (`action_button`).
- **A flagged card has Approve** (#45, as the mock-up draws it; #33 had left it off so nothing was
  approved unread). The card says why it was flagged, and the engine asks again in a macOS dialog
  that shows the title and what was flagged, Cancel its default (`confirm_approval`).
- **The left of a row opens it** (`select`). A session asking in its terminal has Open.
- No ticket link in the browser from a row: its page and its chips have it.

## Its top

One block, as the mock-up's (`queue_header`): Queue and **Check GitHub** (`autopilot.sh refresh`),
then the start switch (`start_switch`: `autopilot.sh pause` and `resume`), "Starts work by itself"
or "Starts nothing by itself", and the tickets at once. No ✕: the dock's icon closes the panel.
While the Queue is in the dock the dock is 400 wide, the mock-up's panel, else 320 (`dock_view`).

- Tickets at once / Reviews at once, Off to 3, and ▶ Run now are in Settings → Runs
  (`at_once_row`, `start_row`); ▶ Start copied ticket is ⌘K's (`start_copied`).
- **Differs from the mock-up, on purpose:** the switch is the window's own (olive track, lime
  knob), as Settings and the website's film draw it; the running dot doesn't pulse.
- The Queue block's Log button is ⌘K's "Open Autopilot's log".

## What left

- **The Needs you and Queue blocks**, their ⌘K rows (Add Needs you, Add Queue) and the built-in
  layout Terminal + Autopilot. A saved layout that held them opens without them
  ([[wiki/architecture/desktop-layouts|layouts]], `version: 4`).
- **The title bar's Autopilot state, its switch and ▶ Start copied ticket**
  ([[wiki/architecture/desktop-title-bar|the title bar]] keeps search and Settings).
- **The menu bar panel is unchanged** (`bar_panel.rs`): its own lists and controls.

## Not built

The mockup's keys (↑↓ to pick a row, ↵ to open it, R to reply or review): rows are clicked. A row
has no right-click menu: its ticket's sidebar row has ([[wiki/architecture/desktop-menus|the
menus]]), once its run started. One that never ran has its Board card's menu (no Remove from
list: ⌘K's, with it selected), and a review that never ran none.

**Unverified:** on screen. No window was opened for this change.
