---
type: architecture
project: blockodile
tags: [desktop, gpui, herdr, grid]
created: 2026-10-31
updated: 2026-12-03
sources:
  [
    apps/desktop/src/grid.rs,
    apps/desktop/src/layouts.rs,
    apps/desktop/src/modules.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/src/palette.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/herdr.rs,
    apps/desktop/src/terminal.rs,
  ]
---

# The window's grid

The desktop window's blocks: how they tile, the keys and the ⌘K palette, how they move, and the
grid each session keeps. The rest of the window: [[wiki/architecture/desktop|Desktop window]].

- **Model** (`grid.rs`, no gpui): the window's blocks are rectangles on a 12×6 grid that always tile
  it, no gap and no overlap; `focus` is always a block's index (`focus_at` refuses others: a click
  may name a block that went since the frame was drawn). A split cuts the focused block in two,
  side by side when it is at least as many cells wide as tall, else one above the other, the old
  half keeping the odd cell; the new half is focused and fullscreen ends; a 1×1 block isn't split.
  Focus and swap go to the neighbour sharing most of the edge on that side, a tie to the top or
  left one; a swap trades places and sizes. Removing a block grows the neighbours on its first side
  (left, up, right, down) whose edges lie within its edge and cover it whole, so closing a split's
  new half gives the old half its place back. After closes a pinwheel can leave no such side; then
  the top-left block, which always has one, takes the closed block's place and its own place goes.
  Every block but the last can be closed. A corner pull (`Grid::drag_corner`, the docs' "Resize is
  the mouse's job") moves the block's two edges at that corner a cell at a time toward a grid
  point; each step takes or gives a clean slice off the neighbours on that side (`nudge`): every
  one lies within the block's edge and none gets thinner than a cell, else a neighbour would be
  cut through the middle and that axis keeps its last good size. Only the pulled block and the
  neighbours it touches change: a border drag that moved the whole grid line would resize blocks
  further along it, which the docs' rule refuses. Fullscreen draws the focused block alone and keeps the layout; closing the focused
  block ends it. **Zoom** (`Grid::zoom`, the docs' mod+alt+I / O) is a view onto the grid, three
  levels: the whole grid, the half (left or right) holding the focused block's centre, widened to
  hold the whole block, then the block; a level that shows the same cells as the last one is
  skipped (a block as wide as the grid goes straight to itself), zoom out lands on the lowest level
  showing the next view, so the overview is 0. The level stays as focus moves, so the view slides to
  the block focused; zooming ends fullscreen; a split steps out until the view holds both halves; a
  grid saved before zoom reads back at 0. The grips and the pull follow `Grid::zoomed` (the view
  is less than the grid), not the level: a level-1 view of a block as wide as the grid is the
  overview. **Move** (⌘K `move <block> <zone> [WxH]`, the docs' "move files top right 4x3"): the
  nine zones sit against the grid's edges or centred (rounded down); without a size the block keeps
  its own. "If something is there already, the two swap rects" is read the gapless way: only a block
  filling the target rect exactly trades rects with it (`Grid::move_partner`), so a move onto part
  of a block, onto several, or onto itself doesn't land, and the row says why. Focus stays put. Tests: 300 seeded walks of 399 splits, focus moves,
  swaps, closes, corner pulls and fullscreen toggles keep it tiled, focus valid and every block but the last
  closable; the pinwheels the reviews found are cases of their own.
- **Blocks**: Session (the selected session's terminal), Chat, and Shell (Needs you and the Queue
  are a page of their own: [[wiki/architecture/desktop-queue|the Queue page]]): a Herdr tab
  labelled `block` (`herdr::BLOCK_TAB`), opened in the selected session's workspace and grid
  (`tab create` without `--cwd`: which folder Herdr starts it in is **unverified**), streamed like
  the terminal. Until Herdr answers, its place is a slot (`Block::Opening`, "Opening a shell…");
  the shell fills it in whichever grid holds it by then, and a slot closed meanwhile gets its shell
  closed. The sidebar and the Queue leave out the tabs any grid holds, not every `block` tab: one
  no saved grid knows (quitting closes none, so programs in them keep running) is listed like any
  session, to be selected and closed. Closing a shell's block closes its tab (a tab
  already gone counts as closed; one Herdr won't close is said and stays in the sidebar). A shell
  that exits leaves the grid within a poll or two (one whose block isn't drawn, when it's next drawn:
  until then it has no stream to drop); a dropped stream shows "Disconnected" in its
  block and connects again while the pane is there. Default (the owner, 2026-12-15): the session's terminal alone; Pane's terminal over
  a plain shell, the default from 2026-11-09 until then, is Layout: Terminal + shell, and
  ThinkRail's chat over the terminal, the one before, Layout: Chat + terminal.
- **Modules** (command and web: found, added, shown, the SDK):
  [[wiki/architecture/desktop-modules|The window's modules]].
- **settings.json, as blockodile.dev documents it** (/docs/keyboard/shortcuts; `settings.rs`):
  `~/.config/blockodile/settings.json` (or `BLOCKODILE_SETTINGS`), read when the window opens:
  `{"version": 1, "overlayModifier": "both", "keybindings": {"palette.open": "mod+k", "pane.rename":
  null}}`. `overlayModifier` (cmd, ctrl or both, the default) is what `mod` means; `keybindings`
  maps a command id to a chord or null (unbound); unknown ids are left alone. Chords: tokens joined
  by `+`: `mod`, `cmd`/`ctrl`/`alt`/`shift` (`super`, `meta`, `win` are cmd), the named keys
  `escape`, `comma`, `backspace`, `space`, else one key in any case (`k`, `1`, `arrowleft`). The
  docs name `palette.open`, `pane.close`, `pane.rename` and `add:<module>`; the window's other ids
  follow their style: `settings.open`, `sidebar.toggle`, `project.next|prev`, `session.move.up|down`, `project.move.up|down`, `block.remove`, `block.focus.left|right|up|down`, `block.swap.*`,
  `block.fullscreen`, `block.zoom.in|out`, `add:shell`, `layout.reset`, `pane.new`, `project.new`, `board.open` and the task board's `board.*` ([[wiki/architecture/desktop-board|The task board]]), `autopilot.board` (the Team board, palette only) (no
  `session.jump.*`: the docs' numbers are the overlay, not bindings). **Defaults, the docs' table**
  for what the window has: `mod+k` palette, `mod+comma` settings, `mod+b` toggle sidebar, `mod+w`
  close session (`pane.close`: it opens ⌘K on "Close session · <name>", and ↵ twice closes, like the
  palette's other risky rows, so a Ctrl+W, a shell's delete-word with mod as both, then ↵ to send can't
  close an agent; the docs close at once; the selection moves to the next session, `after_close`),
  rename session (`pane.rename`, unbound as in the docs; ⌘K also has Rename project; also a
  double-click on a session's row or a project's name, and a session row's pencil, shown on hover, the
  owner: "we need a way to name the sessions/agents"; the key, the double-clicks and the pencil go
  through `start_rename`, ⌘K's and the menus' rows press the same `Cmd::Rename`): the palette
  gives way and the sidebar row, or the project's header, becomes the field (`Naming`, the mode
  Save layout's titlebar field already used); a session's starts from its label (empty with none,
  its agent's name dim, so an unchanged ↵ doesn't pin that name), a project's from its name, and
  the row's detail gives way to the field. With the sidebar hidden, its project folded or the row gone
  the field is the titlebar's. ↵ sends it trimmed on herdr's socket (`pane.rename` / `workspace.rename`: herdr's CLI
  keeps a `--` in the label, so no argv marks where a name starting with `-` begins), Esc cancels.
  A blank session name clears its label (the row names its agent again); a project name can't be
  blank (herdr would take it) or "Autopilot" (`project_label`'s reason: its sessions would be
  taken for Autopilot's runs); control and bidi characters are refused (`modules::hides`). No
  double-click gesture: the docs name none,
  `mod+arrowdown` / `mod+arrowup` next / previous project (`next_project`: the next project's first
  session, wrapping; a project's tickets are stepped over, and "Other tickets" is no project),
  `mod+shift+arrowup` / `arrowdown`
  move session (`session_move`: herdr's `tab.move` within its project; past its top or bottom
  `pane.move` into the next project as a new tab, first in it going down, which gives the pane a
  new id that its grid and the selection follow, `pane_moved`; the grid's shells stay in the old
  project, and a project left with no tab is closed by herdr; a session sharing its herdr tab with
  another pane, a split made in herdr, isn't moved: `tab.move` would take both), `mod+shift+pageup` / `pagedown`
  move project (`workspace.move`); both step over Autopilot's workspace and projects with no
  sidebar row, keep the order in herdr (every client sees it, the docs), and show in ⌘K only with a
  session selected. A move is worked out from the last read, so the next waits (`moving`) until a
  read started after it has landed, as `pending`'s buttons do: a quick reverse would otherwise move
  from the old order, and a held chord's repeats would too. `pane.move` hands herdr's focus to
  another tab of the old project, so a moved session on screen is focused again (`mark_seen`). The herdr CLI has no command for `tab.move` or `workspace.move`: the window
  sends them on herdr's socket (`Cli::herdr_request`, one JSON line each way, the path from `herdr
  status server`; herdr counts `insert_index` within the project and before the item is taken
  out, so one down is the next one's index + 1, all tried on a scratch herdr 0.9.5 session). Drag works too (the docs: "drag in the sidebar"; gpui's `on_drag`/`on_drop`, so a click
  that doesn't move 2 px still selects): a session's row dropped on another session's row takes its
  place, as a list's drag does (after it when it came from above in the same project, else before
  it, into that row's project), on a project's header goes last in that project (`session_drop`);
  a project's header dropped on another's takes its place (`project_drop`). The row or header under
  the pointer turns lime, the name follows the pointer (`Ghost`), and a drop waits for `moving`
  like the chords. Tickets and reviews don't drag. `mod+backspace` remove block, `mod+alt+arrows` focus,
  `mod+alt+shift+arrows` swap, `mod+alt+f` fullscreen, `mod+alt+i` / `mod+alt+o` zoom, `mod+n` new terminal (in the selected
  session's project), `mod+shift+n` new project, `mod+shift+b` the task board, `mod+shift+t` new board task, mod and digits the session
  overlay (below); Add Shell command and Reset layout are palette-only (`mod+alt+n` is the docs'
  "new window for a connection"), and there is no resize chord (the docs: drag). With `mod` as both,
  ⌘ or Ctrl works (not both at once), so the shell loses the Ctrl chords the window binds: Ctrl+K,
  Ctrl+N, Ctrl+Backspace (it removes the focused block, a shell's tab and program with it),
  Ctrl+Comma, Ctrl+B, Ctrl+W, Ctrl+↑, Ctrl+↓, Ctrl+Shift+↑/↓, Ctrl+Shift+PageUp/PageDown, Ctrl+Alt+F, Ctrl+Alt+I, Ctrl+Alt+O, Ctrl+Shift+N, Ctrl+Shift+B, Ctrl+Shift+T, Ctrl+Alt+arrows, Ctrl+0–9 (Ctrl+C and Ctrl+D stay the
  shell's: nothing binds them). The docs' choice; `"overlayModifier": "cmd"` gives them
  back. `mod+backspace` is the docs' remove, though ⌘⌫ is also a terminal's delete-to-line-start:
  ⌘⌥⌫ was weighed for that reason; the docs win (**owner's call** if a habitual ⌘⌫ closing a shell
  bites). Terminals pass every bound chord on to the window (the keys are a gpui global), as the
  docs say shortcuts work while typing. Refused, said in the footer at start (the first, "(and
  more)"): a chord without mod/cmd/ctrl (it would type), the overlay modifier and a digit alone (the
  session numbers'; `ctrl+1` stays bindable when the overlay is ⌘ only), any ⌘ chord with Q (the
  window quits on those), a shifted symbol (gpui sends it as its character), one chord for two
  commands (the earlier in the table keeps it; the message names who has it), not a chord, a bad
  `overlayModifier`. Nothing left opening the palette: `mod+k` does again, taken back from a command
  the file gave it to (named). The footer's key line and the palette's hints show the chords in
  force (`key_line`, tested). Settings → Keyboard records a chord into the file
  ([[wiki/architecture/desktop|Desktop window]], Settings).
- **Jumping sessions, as blockodile.dev documents it** (/docs/keyboard/sessions): while the overlay
  modifier is held alone (⌘ or Ctrl per `overlayModifier`; `Keys::mod_held`, from gpui's
  modifiers-changed event on the window's root, so it works with a terminal focused), every sidebar
  row shows its number, in sidebar order across all projects (not shown otherwise). Typed digits
  (`Keys::is_mod_digit`, taken before any binding and passed on by terminals) narrow the numbers
  (the rest dim; a key's auto-repeat is ignored, or a held 1 would become 11) and `jump_step`
  decides: a number that can't begin a bigger one (2 with 12 sessions) jumps at once; one that could (1
  with 12) waits for the next digit, the modifier's release, or 700 ms (`JUMP_PAUSE`), and any
  release with digits typed lands (gpui's mac layer can drop a press it takes for a repeat); 0 or
  past the last does nothing. Leaving the window (⌘Tab sends ⌘'s release to the app switcher) clears
  the numbers and anything typed; coming back reads the modifiers as they are
  (`observe_window_activation`). Opening ⌘K drops typed digits, so none lands under the palette.
  Tested (`jump_step`, `mod_held`, refusal of mod+digit chords). ⌘K lists the docs' "Jump to session
  N" for every session, 10 and up too, followed by its name and project, with `⌘<n>`; not
  rebindable, as the docs say: a `mod+1` binding is refused. On screen **unverified**.
- **Keys**: the chords are settings.json's (above). A click focuses a block. Each corner of a block
  with an inner edge on either side has a 10 px grip (invisible, a diagonal resize cursor; none
  under fullscreen or zoom): pulled, the corner follows the pointer to the nearest grid point
  (`pull_corner`, `on_drag_move` on the grid gives its bounds; `Grid::drag_corner`, above). A pull
  moves no focus: the grip takes the click and not the wheel (`block_mouse_except_scroll`), and
  the block's `capture_any_mouse_down` fires only on its own hitbox (gpui 0.2.2 `div.rs`).
  Fullscreen or zoom mid-pull pauses it (gpui keeps a drag until mouse-up). The terminal block is
  the docs' singleton: Remove focused block takes it off the grid (its session keeps running, and
  a habitual ⌘⌫ in it does this too, undone by Add Terminal), and ⌘K's Add Terminal, offered only
  while it's off the grid, splits the focused block for it. Without it nothing streams the
  selected session (`target`), and the selected session isn't on screen (`on_screen`) unless the Chat block shows it: its agent
  finishing gets the blue answered dot like any other. The grid can be empty (the docs' Empty): it shows "No blocks: ⌘K,
  then Add Terminal, …", the first block added takes all of it, and fullscreen and zoom do
  nothing (`Grid` tested). Keyboard focus follows the focused block's terminal view, else the
  window; a view replaced or gone in a poll gets it back on the next frame
  (`refocus`). The focused block has a lime border unless its stream dropped (dark red). On screen
  **unverified**.
- **Paste into terminal**: ⌘V, the focused terminal's own
  ([[wiki/architecture/desktop-terminal|The terminal block]]).
- **⌘K palette** (`palette.rs` ranks and picks, `palette_entries` lists, both tested). Each entry is
  a short label, its kind and its key (dim, on the right). An empty query lists Add Shell command, New
  terminal (once a session says which project), with a session selected Close session · <name>,
  Rename session · <name> and Rename project · <name>, Remove focused block and Fullscreen block (or
  Leave fullscreen) while there is a block, Reset layout, Zoom in / Zoom out (only the
  ways the zoom can still go), Add Terminal / Add Chat when one is off the grid
  (split into the focused block), the selected ticket's or review's actions (`item_actions`:
  Approve, Continue, Retry and Skip, Start now, Unpause, or Pause while
  it runs, which stops the run until Unpause; as "Approve · BLK-142"; after the grid's commands, so
  ⌘K ↵↵ with nothing typed opens a shell rather than acting on the ticket), each module's Add
  <name>, New project… (a folder panel, then a Herdr workspace), Team board (the chat block, then
  its Board tab), Open queue, Start copied ticket, Start/Stop Autopilot (`resume`/`pause`, once its state was
  read), Quit, Focus / Swap block left, right, up, down (the docs' Blocks group, only toward a
  block that is there, late so their eight rows don't fill an empty query; "focus" or "swap"
  finds them), the Layout rows (below); then every sidebar row as "claude · blockodile" or "BLK-142 · its title" with ⌘N for
  the first nine. Commands come first so a long sidebar can't hide them. A query is matched against
  a row's number, the label and the kind ("4" finds row 4, "ticket" lists them): characters in order
  anywhere, case and whitespace ignored; a word start scores 3, a run 2, every character skipped
  costs 1. A query starting `move` is read instead (`move_entries`): a row for each block and zone
  its words so far begin, the one typed in full first, ahead of the matched ones; blocks are named
  as their headers (Terminal, Chat, a module's name, Shell; two of one name labelled
  "Shell at 9,4", found by either form). Zones that give the same move (a full-height block's top,
  middle and bottom) are one row: the pick is a command, and ↑↓ stopped at the first copy. At most 12 shown, "+N more: type to narrow" beyond. ↑↓ or Tab pick, ↵ or a click runs (a
  risky entry: the first ↵ or click arms it, the second runs it), Esc, ⌘K or a click outside closes,
  ⌘V pastes the clipboard's first line. The pick is an entry, not a place: a poll can change the
  list, and ↵ then runs nothing rather than whatever took its place. Remove focused block, Quit, Stop
  Autopilot, Start copied ticket, every action on the selected item and adding a module take ↵ twice
  (an armed entry a poll takes away is disarmed, and ↵ then runs nothing) ("↵ again to run: …"): ⌘K
  is a terminal's "clear", and a habitual ⌘K then `ls⏎` runs whatever `ls` matches first (Fullscreen
  block, which isn't risky and ⌘⌥F undoes). Look (after
  blockodile.dev's, in our colours): a 620 px panel near the top with a hairline border, rounded
  corners and a shadow, the window behind lightly dimmed, fading in over 140 ms once per opening. No
  text field: while it is open the window takes every key itself (`palette_key`; dead keys and ⌥
  letters type their raw characters), and `focus_block` waits until it closes, so a shell Herdr
  opens meanwhile doesn't take the keys. An action already running says so. Keys and look on screen
  **unverified**.
- **Motion** (after blockodile.dev's video): `grid::Glide` keeps where each block is placed, keyed by
  what it shows (so a swap is a move), and where the running glide started. Each frame `render`
  hands it `Grid::placed`, parts of the grid's area as the zoom shows each block (the fullscreen
  block last, over the whole area); a change (split, swap, resize, close, fullscreen, reset, a shell that went) starts a 170 ms ease-out glide from where the blocks
  are drawn at that moment, so a second change mid-glide doesn't jump, and a block with no old
  place fades in. The window drives it (`glide_t`, `request_animation_frame` while it runs), not
  gpui's animation element: an element id that changed per glide reset every list's scroll. Under
  fullscreen the others stay drawn beneath while it grows (leaving uncovers them), then aren't
  drawn; zoomed, a block the view doesn't reach isn't drawn at all (`Grid::in_view`): gliding out
  past the grid's clipped edge, a terminal settled at a scaled size it is never shown at, and Herdr
  resized the program for nothing. So the block left behind vanishes and only the
  one coming into view slides; gliding in is shorter than a size takes to settle (a compile-time
  check on `GLIDE` and `SETTLE`), so it tells Herdr nothing. Each block occludes, so a click reaches the top one, and clips: a shrinking terminal still
  draws at its old size until the new one settles, and spilled onto its neighbours (seen on screen:
  growing looked smooth, shrinking didn't). A terminal tells Herdr its size only
  once the size has held 180 ms (`Size` in terminal.rs; the first one too): a glide passes through
  several, and each one told made the pane's program redraw. The stream itself opens only once the
  layout's size has held, at that size: opened at a made-up 100×30 and resized at once, every
  connect redrew the shell at two widths, and powerlevel10k's prompt piled up garbled
  on Herdr's screen (seen: Herdr's own frame held the mess, so the fix is not telling it the wrong
  width). The first size waits too: a Session block glides in from the last session's size. What's
  typed before it opens is written once it does. A block that isn't drawn (behind a fullscreen or
  zoomed one, or the board) doesn't stream at all. What's already on a pane's screen stays until it's cleared. Tested: `Glide`, `between`,
  `placed`, `Size`. On screen **unverified**.
- **Layouts** (templates, a grid per session, saved layouts, the default Terminal + shell, its tabs and fold): [[wiki/architecture/desktop-layouts|The window's layouts]].
- **Checked by tests** otherwise: the keys and clicks on screen are **unverified** (no screen
  capture on this laptop), and so is whether gpui reports each chord's key as `settings.rs` expects (read from gpui's source).

