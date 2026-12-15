---
type: architecture
project: blockodile
tags: [desktop, gpui, herdr, grid, layouts]
created: 2026-11-02
updated: 2026-12-15
sources:
  [
    apps/desktop/src/layouts.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/chat_view.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/grid.rs,
    apps/desktop/src/herdr.rs,
  ]
---

# The window's layouts

The layout templates, the grid each sidebar session keeps, and how they're saved; moved out of
[[wiki/architecture/desktop-grid|The window's grid]] when that page passed 300 lines.

- **Layout templates, as blockodile.dev documents them** (/docs/keyboard/tiling, /palette;
  `layouts.rs`, tested): ⌘K's Layout group has `Layout: <name>` (applies it to the shown grid), `Pin
  layout: <name>` (every session seen for the first time starts from it; the pinned one isn't
  offered), `Save layout as template` (the docs' titlebar name field appears in the window's own
  titlebar while the palette hides; keys go through the palette's: ↵ saves, Esc cancels, a name it
  can't have keeps the field with its reason in the footer) and `Delete layout: <name>` (yours only;
  a pinned one unpins; asked first). Built-ins: Terminal only (`DEFAULT` since 2026-12-15, every
  session's start while nothing is pinned: the session's own terminal, so Claude's real screen once
  it runs there, and nothing under it; the owner: "remove the shell bar completely"), the docs' Terminal + monitor (the
  docs' btop module, `monitor_module`: "Needs btop installed", w4 h6), Terminal + two commands (two
  plain shells), Empty (no block: applied, it closes the grid's shells, asked first), and the
  window's own: Terminal + shell (`TERMINAL_SHELL`, Pane's, the default from 2026-11-09 until
  2026-12-15: the terminal over a plain shell, which folded to a bar; now a layout to pick, its
  shell a block like any other),
  Chat + terminal (`CHAT_TERMINAL`, ThinkRail's, the default until 2026-11-09), Chat + shell
  (`CHAT_SHELL`, a Claude session's start from 2026-11-02 until 2026-11-09). Terminal +
  Autopilot (the default until 2026-11-02: terminal + Needs you + Queue) went with those two blocks:
  a pin on it is a pin on nothing, so the default.
  Pin layout offers every template but the pinned one. Close session closes the session's plain shells with
  it (`close_plain_shells`: a hidden shell left behind would come back as a sidebar row once its
  grid is pruned); a module's shell stays, as for a session gone any other way. The chat counts as
  showing the session (`on_screen`), so a reply read there never gets the answered-unseen dot. The session's shell is the grid's plain
  shell slot: a hidden `block` tab in the session's workspace like every grid shell (not a split
  of the agent's tab, which would stop the session moving in the sidebar: `SharesTab`), opened in
  the session's folder. Every plain shell opens there (`shell_args` passes `--cwd`), Add Shell
  command's included (a folder gone, as a removed worktree's, is left out: Herdr's default then).
  **Tabs** (Pane's, `chat_tabs`, `show_tab`, `header_tabs`): the terminal's header has one, Chat
  for a Claude (Terminal for another agent or a shell: `claude_shown`), while the chat block isn't
  on the grid, and the chat's header the terminal's tab while the terminal isn't (named Terminal
  while the chat view's own Chat tab is beside it); a tab's block takes the shown one's place (`swap`), and
  with that one not on the grid, or already on it, it's focused or split in (`show_block`).
  **No Board tab on a session** (the owner, 2026-12-07: "you already have a board button in the
  project", over 2026-11-11's "the board should be the first tab in any new session"): the
  sidebar's Board row is the way to it. ⌘K Team board still shows it in the chat block, its tab
  there only as its own label (`tab_shown`). After its Chat tab a running Claude's own pane has its
  model chip (`claude_chip`: the message box's, with its menu) in place of its name and LIVE ("it
  already says claude live… i would have imagined you can see faster the model and effort"), once
  its model or effort is read (`header_status`): before a session's first reply, after `/clear`,
  and without Herdr's Claude hook, the name and LIVE stay. A ticket's run and a DISCONNECTED pane
  keep theirs beside the chip; another agent and a shell have no chip (`header_says`). A pane the
  window started Claude in counts as a Claude's only until Herdr names an agent there
  (`started_claude`), so a Claude quit is a Terminal again. For the chip the transcript is read
  while a Claude runs in the session shown, chat block or not (`sync_chat`), each time one is
  shown: measured 2026-12-07 in a release build, that read of this Mac's three largest (33 to 54
  MiB, a 16 MiB tail of each) takes 29 to 41 ms. Not checked: what Herdr does with a prompt half
  typed in Claude's own input when a chip row types `/model` there. The chat view (`chat_block`) has
  no tab of its own: Claude's own screen is the chat (the owner, 2026-11-09, on the first build of
  this, whose sessions all showed a bare shell prompt and a Chat tab with the old view: "I TOLD YOU
  THE ISSUE IS THE CHAT ITSELF, ITS NOT THE NORMAL TERMINAL ONE"); it shows a Chat tab only while
  it's on the grid as the chat (⌘K Add Chat, a layout with it). ⌘K Team board goes the same way,
  and the board's Open session to the terminal's tab. A chat in the terminal's place says when
  Claude waits on a prompt ("answer it in its terminal").
  **Claude started at a session's first show** (Pane's, `start_claude_once`): the first time this
  run a session is shown with nothing running in its terminal (no agent named, the login PATH
  read, none starting), the first installed default launcher (`claude` on this Mac) is typed into
  it, as the chat's ↵ does (`start_agent`: only with the shell at its prompt, after Ctrl-U sent as a
  key with `pane send-keys ctrl+u`; inside `pane run`'s text Herdr types it as a literal ^U, so the
  first build ran `^Uclaude`, tried on a scratch Herdr session). Decided
  once per pane (`shown_once`, moved with a pane that `pane.move` gives a new id): one with an
  agent already, or /exit'ed later to use its shell, is left alone, and so is one typed or pasted
  into before it's decided (`TerminalView::typed`: its line would be cleared for Claude, e.g. typing
  at launch before the login PATH is read); a pane the window opens itself (New terminal, New:
  Claude, a board task's) counts as shown. A new project's first shell isn't one: it gets Claude,
  as a new Pane does. Started on its own, a busy terminal (a dev server, vim) is left unsaid
  (`start_agent`'s `auto`: no "Starting…", no error). Decided per window run: a relaunch decides
  again (keeping it across runs, by Herdr's `terminal_id`, was weighed and left). Nor in
  a session whose folder is gone (not a folder, or in `~/.Trash`, `in_trash`): a folder deleted in
  Finder goes to the Trash and its shells' folder follows it there (seen on the owner's
  ux-review-toolkit, 2026-11-09: its panes' cwd became `~/.Trash/ux-review-toolkit`, and the first
  build started Claude there). **The fold** (`fold_room`, `folded_in`, per
  session for as long as the window runs, `folds`; tested): the terminal under the one block above
  it folds by hand (its header's chevron) to a bar on the bottom edge, its room the block above's,
  and a prompt only it can answer brings it back. **A shell never folds** (since 2026-12-15; until
  then a plain shell under the terminal or the chat was a bar until clicked). A grid chord that leaves the
  keys on the fold's bar (focus, or fullscreen or zoom left with it focused) opens it, as a click on
  it does (a terminal opened only for a prompt and clicked into stays open); selecting a session,
  or its grid shown again, never leaves the keys on a folded bar: the block above takes them
  (`keys_off_fold`; they'd go to a block not drawn). A folded block's terminal
  isn't drawn (it would tell Herdr that size).
  Once, reading a `layouts.json` from before it (no `version`) with nothing pinned, a grid still
  exactly the old default was never laid out by hand: it goes, and the session starts over from
  the default (Terminal only since 2026-12-15; `from_json`; not counted as left out). Once more, from a file before `version: 3`
  with nothing pinned: a grid still exactly Chat + terminal starts over from the default, and
  in one still exactly Chat + shell (its plain shell open) the terminal takes the chat's place, the
  shell kept there (that is Terminal + shell, so the `version: 5` rule below then closes it). Files are written with the current
  `version`, so a layout applied on purpose later stays (left at the old version, every take would
  check it again and undo it). **`version: 5`** (2026-12-15): with nothing pinned, a
  grid still exactly Terminal + shell in an older file was the default nobody chose: `from_json`
  names its session (`Layouts::bars`, tested, never saved), and at the first Herdr read the window
  takes the shell off the grid and closes its tab (`close_shell_bars`), only while Herdr lists
  that pane in that tab as a block's shell (`Snapshot::own_shell`, tested: ids are handed out
  again) and no other grid holds the tab. Until that read the file is still written as
  `version: 4`, so a window quit before Herdr answered finds them again. Each closed tab shows as
  a sidebar row for a poll, as any closed block's does. A command running
  in that shell ends with it. A module's shell, a grid laid out by hand and one made after the
  file was written at version 5 are kept. **`version: 4`:** Needs you and the Queue are
  [[wiki/architecture/desktop-queue|a page]], no block. A file that still names them is read without
  them (`without_gone`, tested): in every grid and template their neighbours grow into their places,
  a grid that doesn't tile is left out as before, and one that held nothing else goes, so its
  session starts over from the start template rather than empty. Anything else wrong with such a
  file is the error said. A pin on the removed built-in is dropped. The old default, read so, is the terminal alone:
  that is what the first rule above now looks for. Reset
  layout gives any session Terminal only, not the pin (a chat goes; its shells split back in) and
  the keys to the terminal. A template saved by you before Empty was a built-in and named
  "Empty" is left out on read (a built-in's name), the file moved aside as below; if it was
  pinned, new sessions then start from the built-in Empty (none existed in the owner's state dir). A name
  (`name_ok`) is trimmed, 1–40 characters, hides nothing (`modules::hides`: control, bidi,
  zero-width), not a built-in's; the same name replaces yours. Saved in `layouts.json` as
  `templates` (each block a `Part`: Terminal, Chat, or Shell with the module it ran then,
  command included, so a module folder changed later doesn't change what a template runs) and
  `pinned`; the one start layout saved before templates is read back once as the pinned template
  "Saved layout". Applying (`fit`) keeps the shown grid's shells that have a slot (same module, in
  order; one still opening takes a plain slot), closes the rest and opens shells for the slots left;
  it's asked first, saying what it does ("closes 2 shells; runs …"), when it closes a shell or runs
  a command that isn't `trusted` (none, or the built-in monitor's). **A planted `layouts.json` runs
  nothing unseen**: runs can write the state dir, so a new session's slots run only `trusted`
  commands (others open as plain shells, and the footer says which and that Layout: … runs them),
  Layout: … shows any other before it runs, and its row carries the template it shows (a second
  template of the same name could look harmless and apply the first). On read a template is
  left out if its name isn't one `name_ok` gives, repeats an earlier one, or a module in it is one
  the modules dir couldn't hold (`modules::sound`). Layout rows sit before the sidebar rows
  (`before_rows`). A layout applied to a ticket says its shells can't open (no workspace). On screen
  **unverified**.
- **A grid per session** (`layouts.rs`, tested; after blockodile.dev's "a layout per terminal"):
  every sidebar row has its own grid. Selecting one puts the shown grid away and brings the selected
  one's back; only the shown grid's shells stream, the others' keep running in Herdr. A session
  shown for the first time starts from the pinned template (above; none: Terminal only), its shell slots filled with
  shells of its own in its workspace (a ticket has none: its slots close). Reset layout (⌘K) is
  still the default layout. A session gone from a read that worked (its pane closed, its item gone
  from `autopilot.sh json`) takes its grid with it. Its shells aren't closed: one may run a
  program, and closing a workspace's last tab closes the workspace. They aren't hidden then: they show in
  the sidebar. Under Terminal + shell (the default until 2026-12-15) every session shown got a plain shell, one
  idle shell each; Terminal only opens none.
- **Ids handed out again** (Herdr 0.9.5, tried): ids survive a clean restart and aren't reused
  while a server runs, but a workspace closed before a restart, a tab lost to a crash and a session
  made anew have theirs handed out again. So after each good read a saved shell whose tab Herdr
  lists under another label, or whose pane in another tab (`Snapshot::foreign`), leaves its grid
  unclosed; one not listed is left alone (it may be newer than the read).
- **Saved layouts**: `layouts.json` in Autopilot's state dir (`AUTOPILOT_STATE`, else `.state`
  beside autopilot.sh; the demo's is its scratch dir), written whole (`<name>.part`, synced, renamed; a link a run planted at the `.part` name is removed first, never written through) each
  poll the grids changed, on each template change and when the view is released (quitting, by ⌘Q
  or the Dock's Quit, drops it past any quit observer; closing the window only takes
  it off screen). A failed write is retried each poll and
  said once. On launch a grid that doesn't tile or has a block twice is left out (one without the
  terminal block, or with no block, is kept), and so is a shell still opening at quit; a file unreadable or with a grid left out is
  first moved to `layouts.json.unreadable`, and the footer says so. A session the window opens (`new_pane`) that the
  first read to land doesn't list keeps the old grid until one does, so its slots get shells. A
  planted file (runs can write the state dir) can at most hide `block` tabs or show them as shells,
  add templates, and pin one whose shells open plain (above). Checked in the demo by its files and
  Herdr's tabs, before the review fixes: a saved grid came back with its shell, a gone pane's grid
  went, a new session started from the start layout with its own shell. Switching by hand and the
  templates on screen are **unverified**.
