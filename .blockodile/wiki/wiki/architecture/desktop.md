---
type: architecture
project: blockodile
tags: [desktop, gpui, herdr, autopilot, traps]
created: 2026-10-30
updated: 2026-12-16
sources:
  [
    apps/desktop/src/main.rs,
    apps/desktop/src/instance.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/herdr.rs,
    apps/desktop/src/terminal.rs,
    apps/desktop/src/cli.rs,
    apps/desktop/src/grid.rs,
    apps/desktop/src/settings_view.rs,
    apps/desktop/src/setup.rs,
    apps/desktop/demo/run.sh,
    apps/desktop/demo/gh,
    apps/desktop/demo/claude-transcript.jsonl,
    apps/desktop/demo/blockodile-home/,
    apps/desktop/assets/dock-icon.swift,
    docs/branding/blockodile/blockodile-head.svg,
    autopilot.sh,
    hooks/protect-autopilot.sh,
    test/fakes/herdr,
    test/fakes/osascript,
    providers/tickets/jira.sh,
    providers/tickets/linear.sh,
    providers/tickets/github.sh,
  ]
---

> Historical architecture. The standalone app was retired. See [[wiki/architecture/herdr-console|Herdr]] for the current interface.

# The desktop window (`apps/desktop`)

**One instance per macOS user (#78).** Before GPUI starts, preview and installed builds
compete for an exclusive lock on `~/Library/Application Support/Blockodile Desktop/instance.lock`.
Here `~` is the home macOS registers for the real UID (`getpwuid_r`), so overriding `HOME`
cannot split the lock. Launch fails if the registered home is unavailable.
This private directory survives install replacements and is independent of `AUTOPILOT_HOME`
and `AUTOPILOT_STATE`. Keep the file in place so every launch locks the same inode.
A second `--hidden` launch exits quietly. A visible launch sets the file length to one byte.
Every 250 ms the primary checks for that request, acknowledges it by setting the length to
two bytes and restores the window as on Dock reopen. Concurrent requests can share one restore.
The visible launcher retries the lock every 50 ms for up to one second. It exits on acknowledgment
or becomes primary if the old process quits after its last poll. On timeout it leaves the request
queued. A new primary resets the length to zero to ignore stale requests. A visible launcher
still waiting sees that reset and posts again, even if a login launch won the lock.

A native Rust + GPUI window (first version): a sidebar of projects, each with its tickets and
sessions, and a grid of blocks: the
selected session's terminal, its chat, and shells of their own; every ticket Blockodile holds is on
[[wiki/architecture/desktop-queue|the Queue page]]. Its own Cargo project, not in the pnpm
workspace. `make desktop` runs it against the real Autopilot; `apps/desktop/demo/run.sh` against
demo data: Blockodile's own work, in a private
Herdr session it deletes on quit. Its project "blockodile" is a shallow clone of this repository on
a branch in sync with a local bare origin (so Branch, Remote, Files and Specs read real git), and
for the window only (`--no-app` prints them as a separate `env … cargo run` line, not in its
`export`) it sets `CLAUDE_CONFIG_DIR` (a demo transcript, found through the Claude pane's session
id), a `gh` stand-in on `PATH` (an open PR whose checks passed, its link alone for `-q .url`) and
`BLOCKODILE_HOME` (this Mac's rules, `rules.json`, and decisions as the hook writes them: kind `command`,
`file`, `secret`, rule the pattern, `files:…`, `secrets:…`). Herdr keeps a session id only when
reported with `--source herdr:claude`, and drops that source's agent once it sees no claude in the
pane, so the demo reports its own source first, then herdr's with the id, on a pane left idle (a
pane running anything takes neither; tried on the demo session). A message typed in the demo's
Chat reaches that pane's shell, in the temporary clone. A Herdr server the window restarts itself
would inherit the window's env. tests read the transcript and the policy through the real parsers; `make desktop-test` runs `cargo test` and clippy, and `make check` runs it only when
`apps/desktop` or `autopilot.sh` differ from `origin/main` and cargo is installed (it says why
it skipped). **Trap:** cargo keeps one build for every worktree there (the same package id), and
calls it fresh when this checkout's sources are older than the last build, which may be another
worktree's: `cargo test` in a worktree you didn't just edit can run that other worktree's tests
(seen 2026-11-11: 293 tests listed, none of the two just added). `make desktop-test` touches
`src/main.rs` first for that; by hand, do the same. Both build into one shared target dir, `~/.cache/blockodile/desktop-target`
(`CARGO_TARGET_DIR` overrides), so worktrees build gpui once.

**Agent icons** (ThinkRail's sidebar, the owner, 2026-11-02): each session's row shows its
agent's logo (Claude, Codex, Gemini, Cursor: LobeHub's monochrome icons, MIT,
`assets/icons/agents/LICENSE`), Lucide's robot for another agent, its terminal for a plain shell
(`dock::agent_icon`, from herdr's `agent`); a ticket's row keeps the column empty.

**Logo**: Blockodile's crocodile is the title bar's mark (in `apps/desktop/assets/`) and the Dock icon (made here, below) (`web::dock_icon`: a bare binary has no icon of its own). gpui's `svg()` draws in one colour, so it is a PNG drawn with `img`; the title bar's is a 44 px copy drawn at 22 pt (one device pixel each on Retina), since gpui keeps no smaller versions: a 128 px picture at 16 pt looked jagged, a 32 px one at 22 pt soft. The Dock's (`blockodile-512.png`) is drawn the way macOS draws app icons, made by `assets/dock-icon.swift`: on the icon grid (full-bleed, it looks bigger than every other app's), a dark tile with a light top rim (the owner: "a normal apple logo and with the logo in it") and the crocodile at about seven tenths of it, like Brave's lion. The crocodile there is `docs/branding/blockodile/blockodile-head.svg`: the brand art unchanged without its green tile's fill (the tile's clip stays: it shapes the neck's bottom), moved up 9 to centre it. A shortened body, to close the head off, took too much from the neck: the whole head, smaller, is what the owner wanted.

**Look**: blockodile.dev's palette, sampled from its demo picture: neutral near-black greys
(window `#0a0a0a`, sidebar, title bar and block headers `#121212`, blocks and the terminal
`#0e0e0e`, lines `#232323`, selection `#232323`, text `#d0d0d0`) and one lime accent `#b4ee35`
(the selected session's name and icon, the focused block's border at 44 %, buttons, marks, the
terminal's cursor; `#34440f` olive under it). The owner, 2026-11-02: "make blockodile a
little bit more like" ThinkRail. So the chrome is in the system's UI font (gpui's `.SystemUIFont`,
13 px) and only terminals, a file's text and a spec's text are monospace; corners are 6 px on rows,
columns and buttons, 8 px on blocks and the message box, pills fully round. The sidebar has its
Queue row ([[wiki/architecture/desktop-queue|the Queue page]]), then a
"Projects" header with its New project +, then ThinkRail's tree (the owner: "folders on the left
more like in thinkrail, more visible"): each project a chevron, a filled lime folder and its name
(13.5 px, medium, bright) with its +, its tickets, then its sessions, under it in the same columns (`TREE_LEAD`,
`TREE_ICON`, `TREE_GAP`: a session's mark under the chevron, its agent icon under the folder, its name
under the project's), each two lines (its name, then its detail, when it has one). A session's
number, while the overlay modifier is held, takes its mark's place (there's no number column); a session row's pencil, on hover, lies over the row's end and
takes no width from the name. Dim text is `#808080`, not the picture's `#666666`:
at the window's 11–12 px that fails WCAG AA (3.3:1 on the sidebar); on the selected row it is
`#a8a8a8`. Amber and red stay for waiting and failure. The terminal's 16 ANSI colours keep their
hues (a green prompt stays the old green); their greys went neutral. Until 2026-10-31 it was forest,
green and mint, a deliberate difference the owner reversed. On screen **unverified**.

## What it talks to

- **Autopilot, only through its CLI**, argv only: `autopilot.sh json` every 2 s for state,
  `autopilot.sh <command> [<id>]` for actions (`approve`, `continue`, `retry`, `skip`, `run`,
  `unpause`, `pause`, `resume`, `takeover`, `next`; `run` also takes a ticket link), without any inherited `HERDR_*` (with `HERDR_ENV`, autopilot.sh
  would run a command in the window's process instead of sending it to Herdr). Found at
  `AUTOPILOT_HOME`, else the installed engine, else the one the app bundle carries
  (`install::bundled_engine`: in the installed layout, so its config and state are in your home;
  it asks your install's CLI, so runs wait until you install),
  else two levels above the crate, for a window run from a checkout (`cli::paths`, `Cli::with`).
  `make app` doesn't pin `AUTOPILOT_HOME`: a pin would keep the window on a repo copy after
  Install moved the queue out.
- **Installing** (`install.rs`, `install_blockodile` in `settings_view.rs`): as you, no password
  (since 2026-12-06), `<node> <bundle> apply` on the login shell's PATH (where it finds your
  agents), without `BLOCKODILE_HOME`/`BLOCKODILE_ROOT`: the Node first on that PATH, checked for
  24+ and run as the binary it names (`process.execPath`: a shim needs HOME) (the owner,
  2026-11-15: the Mac's own, not one shipped in the app, which would be 112 MB) and the CLI the
  app bundle carries (`Contents/Resources/lib/blockodile.mjs`, the engine beside it in
  `lib/agent/`; run from a checkout: its `apps/cli/dist` build). An install that isn't what the
  app carries, file for file, shows in Health as "Installed from an older build: Install updates it"
  (`install::outdated`). The bundle, the window's PATH at start and the release:
  [[wiki/decisions/2026-12-06-brew-install|brew install]]. Safety's **Lock** (`run_as_root`) is the one that asks: `osascript`'s `do
  shell script … with administrator privileges` runs `/usr/bin/env -i PATH=<login PATH>
  SUDO_USER=<you> SUDO_UID=<uid> <node> <bundle> apply --lock` (or `--unlock`), the env emptied
  (the window's could carry `NODE_OPTIONS` or `BLOCKODILE_ROOT` to a root node; the name from
  macOS's user record, never `$USER`; `do shell script` sets no `SUDO_USER`, which `apply` needs
  to find your agents). Then, as you, the installed `blockodile agent
  install --from <the repo copy>` moves the queue and config in, and the window drives the
  installed engine (`Cli::after_install`, which ignores an inherited pin) without a restart; an
  Open at login item is rewritten to it (`login::env` always pins the engine it's given, never one
  it inherited). Cancelling the Lock's dialog changes nothing and says nothing; the Lock waits
  for a current snapshot with nothing to approve, as root would run your CLI; Install waits only
  on changed guard files (`unapproved`). A failure shows `apply`'s own words; what
  `apply` and `agent install` left alone, changed in your settings or didn't find ("no agents found",
  "kept …", "not changed …", "turned disableAllHooks off …", Codex's trust note) rides on the footer. Health's Install row shows only where Install ends what it found (`install::offers`):
  not installed, not applied, an older build, `disableAllHooks` on; a broken `rules.json`, no agent, or a status that
  fails each get their own words. If `apply` worked and `agent install` didn't, the footer says
  the hook is installed and that `~/.local/state/blockodile` may hold this queue's copy, to delete
  before trying again (the copy is merged, never over what's there). Refused in the demo. The Lock's root runs your install's own `node` and bundle, guard files:
  the same trust as typing `sudo node … apply --lock`, and refused while a guard change waits. **Unverified** on screen and
  with a real password: nobody types the owner's password.
  Which status gets which action lives in `model.rs`, the tested part, shared with the menu bar
  panel ([[wiki/architecture/desktop-menu-bar|the menu bar]]). **A blocked item gets no Continue** (Retry, Skip,
  Open, and its page's reply box, which resumes it with your words:
  [[wiki/architecture/desktop-run-page|A run's page]]): `continue` resumes with a stock message, so the answer the owner gives on the
  ticket would never reach the agent. Continue is for a failed item with a session.
  A button whose command is in flight is disabled until a state read made after the command
  finished lands, so a double click runs it once. A failed command's footer line (its last
  stderr line) stays until the next action or a click; a success's goes after 5 s.
- **▶ Start copied ticket** (the Queue page's header, and ⌘K's row) reads the clipboard: one `https://` link, trimmed
  (`model::copied_link`), goes to `autopilot.sh run <link>` as the `run` action; other text gets
  "Copy a Jira, Linear or GitHub issue link first", and a link autopilot.sh refuses shows its
  reason in the footer. The button is never dimmed; a second click on the same link while it runs
  does nothing (`Pending`). No text field: gpui 0.2.2 ships no ready-made input (only
  `EntityInputHandler` and an example to build one from).
- **Board** (the chat block's tab, [[wiki/architecture/desktop-ticket-board|the ticket board]])
  shows the selected project's tickets: `autopilot.sh board all`. It asks the tracker, so it isn't
  polled. Plain `board`, described here, is what can start, with `ready` and `done` on each line; `all`
  adds every status. ▶ Start is the `run` action with the ticket's link: a run like any other (its
  Herdr tab, the worktree the run makes, the caps). A ticket Autopilot holds shows its status (`model::holding`, by the item's `key`: its id is the key made safe for a file name,
  `acme/web#4` → `acme-web-4`). **Jira**: `JIRA_BOARD` (the number in the board's link) and the
  agile API: `/rest/agile/1.0/board/<n>` for its type, then `…/board/<n>/issue` with `statusCategory
  = "To Do"`, plus `AND sprint in openSprints()` on a board with sprints (whose list would take in
  its backlog and future sprints, per Jira's API docs): type `scrum`, or `simple` (a team-managed
  board, per Atlassian's JSWCLOUD-20591) that answers `…/board/<n>/sprint?state=active`; Kanban is
  not cut. By rank, the first 50. Failing to read the type stops the read. Jira's error message,
  else "check JIRA_BOARD and JIRA_TOKEN", is what the tab shows. A board the user can't see may come
  back empty. All of it **unverified** on a live Jira (checked against a fixture and fake board
  types; whether a team-managed Kanban board refuses the sprint list, and the tab and its clicks on
  screen, are unverified too). **Linear**: `LINEAR_TEAM` (the team's key, ENG in ENG-123,
  upper-cased: `eq` is case-sensitive): the team by key, then its issues whose state type is
  `unstarted` (Todo), in its active cycle (Linear's sprint) when one runs, a page of 250 (Linear's
  most; it can't order by the board's order, so the page comes by creation date) sorted by
  `sortOrder`, the board's order: a team with more Todo than that may miss some at its top.
  **GitHub**: the open issues of each repo in `REPOS` with no card on any board (status "Open", after
  the cards; a repo with no Project still shows), and `GITHUB_PROJECT`, one board or several,
  space separated (the owner has one per repo), which also puts the provider in projects mode (its `list` then reads the projects and those repos' issues assigned to you, not
  `GITHUB_ISSUES_QUERY`): each project's issues in `GITHUB_PROJECT_STATUS` (default Todo), anyone's,
  in the order named and the board's own order within each, a card on two boards once; in
  `REPOS` when set (▶'s `key` reads REPOS' issues only; with REPOS empty every ▶ says to set it);
  while an iteration runs on a project (an item value with `startDate` and `duration` whose days,
  counted in UTC, include today), that project's issues in it only, else all (a break between
  iterations, or one long ago, would otherwise empty the board). One project that can't be read
  fails the whole read, naming it. A status move tries every board with the card, then fails naming
  the boards it couldn't move on; Autopilot logs that, and a failed move to review also goes at the
  front of the item's note. Reads ran against the owner's real boards; a real move across boards is
  **unverified**. The window keeps each project's own (`model::ticket_in_repo`). Apart from those reads, both checked
  against fixtures only: live, Linear's `teams(filter: {key})`, `activeCycle` and `sortOrder` as the
  board's order, and the shape gh gives an iteration value, are **unverified**.
- **Take over** (a headless run can be continued as a live session, resumed from its agent
  session id): ⌘K's "Take over · <item>" for any item with a session (↵
  twice) runs `autopilot.sh takeover <id>`. A running or queued item is paused first (and stays
  paused). It opens a tab labelled with the id in the Autopilot workspace (`run_tab`), whose shell
  runs `autopilot.sh _resume <id>`: `cd WORKSPACE` (where runs start) and `claude --resume
  <session>` as a child, so `run_tab`'s wait for autopilot's own command line holds. That shell's
  pid becomes the item's `pid`: `start`'s "already running" guard then refuses the item (Unpause,
  Continue, a tick), so nothing resumes the session headless or closes your tab; `_resume` clears
  it when claude ends, after a failure waits for Enter. A take-over already open (pid alive) is
  brought forward; a finished run's tab lingering on (no pid: `finalize` drops it) is closed and
  a new one opened. Only a UUID session id goes to claude's argv (a run can write it). The session
  is yours, unguarded: no run hook, denied tools or permission mode (README, Safety). The window
  shows an item's tab while it runs or a pid holds it, so a lingering finished tab doesn't hide the
  summary. Tested in test/run.sh (fake Herdr and claude) and `its_tab_shows_while_…`; live
  **unverified** (it would start the real `claude`).
- **`run <link>`** becomes `run <id>` before `via_herdr` (which refuses `:` and `/`), so Herdr only
  gets the id. `link_item` asks the provider named in `TICKETS` (`key <link>`) for the key; the
  provider's refusal is the message. A ticket new to Autopilot gets the record a scan writes (rank
  0), whether or not `list` offers it, written as `put` writes and never over a record a tick wrote
  meanwhile; an item it has is started as it is. Links each provider reads: Jira `/browse/KEY`,
  `/issues/KEY` (also under a path) or `?selectedIssue=KEY`, on `JIRA_URL`'s host only; Linear
  `linear.app/<ws>/issue/KEY` in the API key's workspace (`organization { urlKey }`; checked against
  the fake only, **unverified** on a live Linear); GitHub `/<owner>/<repo>/issues/N` only in `REPOS`
  (case counts), since anyone can open an issue in a public repo. The same key in another site or
  workspace is another ticket, which is why the host and workspace are checked. A GitHub Projects
  card link is not read. The run is screened and capped like any other.
- **Herdr** (0.9.5, `brew install herdr`) owns the terminals. The window shows Autopilot's session:
  every call runs with `HERDR_SESSION` from Autopilot's `config.env` (default `autopilot`; the demo
  writes `blockodile-demo` into its scratch config) and without any inherited `HERDR_*` variable
  (`HERDR_SOCKET_PATH` and `HERDR_CLIENT_SOCKET_PATH` outrank the session), so the owner's own
  Herdr is never touched.
  The window polls `herdr api snapshot` (workspaces, tabs, panes with `agent_status`) and starts
  `herdr server` for that session when the answer is `server_not_running` (by code, or by its
  wording), retrying after 10 s, 30 s, then every minute. It keeps the child to reap it; the
  server's stderr goes to `$TMPDIR/blockodile-herdr-<session>.log`, and a failed server shows
  "herdr server exited: <its last line>". The server outlives the window like any Herdr session.
- **Finished items whose PR is over leave the sidebar** (the owner's ask): `mark_ended` checks
  every linked PR. When all are merged, a held ticket becomes done and pending review or fix prompts
  are skipped. A closed, unmerged PR never completes held work. A finished run records `prEnded`
  once all its PRs end. Running sessions and retries are left alone. Autopilot's
  check (`prune_closed`) runs it, and the window runs it too (`autopilot.sh ended`, once a minute while
  you are in the window and no approval waits, `mark_ended_if_due`): **Autopilot's check doesn't run while Autopilot is off**,
  nor at all without `install`'s launchd timer, so on its own it may mark nothing.
  A waiting review or fix round dropped for its PR, or a `behind` ticket
  Continue finds merged, gets it too. Retry and a finished run clear it, so a retried ticket shows.
- **A ticket closed while its run waits is dropped, never run again**: each tracker's `done`
  asks the ticket's state alone (a closed GitHub issue, Jira's Done status category, a completed or
  cancelled Linear issue). `prune_tickets` skips a held ticket whose ticket is done, with Autopilot off too
  ([[wiki/architecture/herdr-console|Herdr console]]), unless a session you took over holds it (its pid, your shell); `work` does too right before
  a run, which matters with starting by itself off (no tick then), and then tells you and lets
  queued work take the slot. The item gets `ticketClosed`: its row says "Skipped: its ticket is
  closed" and it counts as over (`Item::is_over`), out of the sidebar like one whose PR ended;
  Retry takes the mark off. A tracker that can't say keeps it. Without this, a ticket a merged PR
  closed stayed queued, its card pinned to In Progress (`board_lanes` puts a ticket there while a
  run of it is held), and would have run again.
  `Item::is_over` (finished and `prEnded`) rows are hidden by default; "Show N finished" at the end
  of the sidebar lists them, for this run only. A done item whose PR is still open stays.
- **The sidebar**: each project with its tickets and its sessions, and what a ticket's row says
  ([[wiki/architecture/desktop-sidebar|The sidebar]]).
- **Projects**: New project, the projects herdr dropped, Show in folder and Copy path
  ([[wiki/architecture/desktop-projects|The window's projects]]).
- **Errors aren't swallowed**: both sources' poll errors show in the title bar at once, and the
  rows and blocks of a source whose read failed are dimmed (its data is the last good one).
- **The terminal block**: Herdr's stream, keys and paste
  ([[wiki/architecture/desktop-terminal|The terminal block]]).
- **A running Autopilot item**, or one you took over (`Item::shows_tab`: running, or a `pid` set), is its own Herdr tab (below): the window streams the pane of
  the first tab named after the item id in any workspace labelled `Autopilot`, and never opens or
  closes run tabs. Until a snapshot lists the tab, the summary says "Waiting for tab <id> in Herdr
  session <s>".
- **Monospace font** (terminals, file and spec text): the first installed of JetBrainsMono Nerd
  Font Mono, JetBrains Mono, MesloLGLDZ Nerd Font Mono, then Menlo; a Nerd Font draws prompt icons
  that Menlo shows as boxes.

## How Autopilot runs in Herdr (`autopilot.sh`)

- `start` opens a tab labelled with the item id in the session's `Autopilot` workspace (made when
  there is none, its root tab renamed), types `exec <bash> autopilot.sh _work <id> --linger` into
  its shell and records that shell's pid (`pane process-info`'s `shell_pid`: `exec` keeps it), so
  `reap` works as before. The run sleeps `WINDOW_LINGER` (180 s) after it ends, then the tab
  closes itself; Herdr closes a workspace with its last tab. A new start of the item closes such
  a lingering tab first, and refuses an item whose pid is alive (closing its tab would kill it).
- Commands that may start runs (`tick`, `next`, `run`, `resume`, `unpause`, `continue`,
  `_continue`) go to a `ctl` tab, so they never run in launchd's or a menu app's process, unless
  they already run inside a Herdr pane (`HERDR_ENV`) or with `AUTOPILOT_IN_HERDR=1`. Background
  work from a run's tab (`detach`) goes to a `ctl` tab too, else `nohup`.
- `herdr_` drops every inherited `HERDR_*` and sets `HERDR_SESSION`; `herdr_ready` starts
  `herdr server` in a session of its own (stderr in `.state/herdr.log`) when the session doesn't
  answer, and waits 5 s. On macOS runs inherit the permissions of whatever started the server:
  `autopilot.sh herdr` gives them the terminal's only when no server runs yet (else
  `herdr session stop <s>` first, which ends any run in flight). `focus <id>` brings a run's tab
  forward. Only the terminal calls it: the window focuses tabs itself (`herdr tab focus`).
- `run_tab` waits up to `SHELL_WAIT` (30 s) after `pane run` until the tab's shell pid runs
  `autopilot.sh` (a pid already gone counts as started); otherwise it closes the tab and fails, so
  `start` leaves the item as it was and `tick` isn't reported as sent. Its reason goes to
  `.state/herdr.log`.
- Tested in `test/run.sh` against `test/fakes/herdr` (first on PATH; its server is a file), and
  stand-ins that log `notify`'s `osascript`, `terminal-notifier` and `notify-send` calls. The suite
  stops unless each resolves to `test/fakes`: with the real ones, every `make check` put each test's
  notification on the owner's screen (finished runs and flagged screens through `terminal-notifier`
  with their link, the guard pause, starts Herdr refused: "not started, Herdr didn't run it" is the
  `tick` whose tab's shell never runs it). It checks a refused start's notification reaches the
  stand-in. Also tested
  end to end on herdr 0.9.5 with fake providers and a slowed fake `claude`: a run started from
  the window's Start opened its tab, streamed live, lingered, was replaced by a re-run, and
  closed itself with its workspace.

## Traps

- **A panel centered in a full-window overlay runs to the window's bottom unless something stops
  the stretch**: a flex row stretches a child with no height of its own to the row's height
  (taffy's default, gpui 0.2.2 leaving `align_items` unset). Settings' and ⌘K's overlays set
  `items_start()` for it: without it, Settings' General tab filled the top third of a panel that
  ran on, empty, to the window's bottom (the owner's screenshot, 2026-11-03). The fix on screen
  **unverified**.
- **gpui needs the Metal toolchain at build time** unless built with `runtime_shaders` (it is):
  this Mac's Xcode had no Metal toolchain (`xcodebuild -downloadComponent MetalToolchain`).
- **gpui-component 0.8.1 builds against `gpui-pre 0.3.10`, not `gpui 0.2.2`**: plain gpui
  elements only.
- **Every notify re-renders and re-lays out the whole window.** A per-frame spinner animation
  pegged a core in a debug build; spinners tick at 10 Hz (measured: ~30% of a core in debug,
  ~10% in release), and `make desktop` runs the release build.
- **An occluded window is App-Napped**: its main queue can run seconds late. Harmless for the
  window; it made the screenshot harness time out until the harness held an activity assertion.
- **`screencapture` fails without Screen Recording permission** for the calling terminal
  ("could not create image from display"). A process may capture its own windows without it
  (`CGWindowListCreateImage` on its own window number), which is how the screenshots were taken.
- **Herdr answers errors on stderr** (JSON, exit 1), results on stdout: reading only stdout hid
  `server_not_running`, so the window never started its server. `herdr::response` reads both.
- **`herdr pane run` answers nothing when it works** (exit 0, empty stdout and stderr). Read as
  "herdr gave no answer", it made every run's open fail and close its own tab; `response` takes
  the exit status for that reason.
- **`autopilot.sh json` reaps**: a running item whose `pid` is dead turns `failed`, decided under
  its lock so a run that just finished isn't ([[wiki/architecture/desktop-run-page|A run's page]]). The demo
  points `BLK-142`'s pid at its live Herdr tab's shell for that reason.
- **Launched from inside Herdr**, inherited `HERDR_*` would aim calls at the owner's own server.
  Every child goes through `cli.rs`'s helpers (`autopilot_command`, `herdr_command`), which drop
  them (tests check `get_envs()`), and autopilot.sh's `herdr_` drops them again.
- **A tab's shell is the owner's login shell**: its PATH comes from their rc files, not from
  whoever started the run. With an older bash first on it, autopilot.sh refuses to run (bash
  3.2), so every command typed into a tab names `$BASH`. Providers still start through their
  `env bash` shebang. A check with fake tools needs `ZDOTDIR` pointing at a sandbox rc, or the
  owner's `~/.local/bin/claude` comes first.
- **Herdr closes a tab when its process exits** and a workspace with its last tab; a `--cwd`
  that doesn't exist falls back to `$HOME`.
- **A Herdr server dies with the Herdr pane that started it**, and every run with it (herdr
  0.9.5; ignoring HUP doesn't help, nor does a process group of its own). Both starters give it a
  session of its own: autopilot.sh through `perl -MPOSIX -e 'POSIX::setsid(); exec @ARGV'`
  (macOS has no `setsid` command), the window through `libc::setsid()` in `pre_exec`
  (`setsid` fails in a process-group leader, so not with `process_group(0)`).
- **A tab's shell can swallow the typed command**: one held at a prompt of its own (an update
  question in an rc file) never runs it, and its live pid would keep the item running for good.
  `run_tab`'s `SHELL_WAIT` check is for that.

## Status marks

Each sidebar and Queue row, and a Board card Autopilot is on, starts with a mark (`model::Mark`, drawn by `mark`; a sidebar row of a finished ticket whose pull request is open has the pull request icon, [[wiki/architecture/desktop-sidebar|the sidebar]]):
a spinner working, `?` waiting on you (an agent's approval or question, a blocked run), `‖` paused,
`✕` failed, `!` needs approval (flagged), a green `●` done, a blue `●` an agent that answered while
another terminal was shown, `○` queued, `–` skipped or cancelled, nothing idle (a plain shell, a
Board ticket). The dots and the empty idle are the docs' (blockodile.dev/docs, /docs/troubleshooting:
"an idle agent shows nothing"). herdr keeps a seen state: a finished agent reads `done` until an
explicit focus marks it seen, then `idle`, and one that finishes in herdr's focused *tab* reads
`idle` at once (tried on a scratch herdr 0.9.5 session with `pane report-agent`: `tab focus` and
`agent focus` both turn `done` into `idle`, for every pane of the tab). Selecting a session runs
`herdr tab focus <its tab>` (`mark_seen`, the owner's "seen when it's been clicked", 2026-11-01):
its dot goes at the next read. herdr's focus then stays on that tab while the window shows a
ticket or a new terminal, so the blue dot is `herdr::answered` over both: a pane not on screen
whose status turned `done`, or turned `idle` from working or blocked in herdr's focused tab (the
snapshot's `focused_tab_id`), kept while done or idle until it is selected or busy again (the
focused tab's finishes read `idle`, and would lose their dot). The first read marks nothing
(what was seen is unknown), and the pane just left is forgotten until the next read, so one that
finished while on screen isn't marked. The window and autopilot.sh pass every
herdr command an explicit target, so moving herdr's focus redirects nothing. Marks are characters,
not coloured squares: as squares, amber and red each meant two things and read as folders, and a
project's header has no `▢`. All are plain Unicode; `‖` is in neither MesloLGLDZ Nerd Font Mono nor Menlo, so CoreText draws it
from Monaco, a little thinner than the bold others (kept: it reads as pause, a single bar doesn't).
Mapping tested in `model.rs` and `herdr.rs`; the look on screen **unverified**.

## The grid

Blocks, keys, the ⌘K palette, motion, a grid per session and saved layouts:
[[wiki/architecture/desktop-grid|The window's grid]].

## Settings

A list of pages on the left, grouped by what a setting applies to; General's Shortcut key, Open at
login and Health; Keyboard with its search; Agents, Other machines and Autopilot:
[[wiki/architecture/desktop-settings|Settings]].

## Autopilot's settings in settings.json

How Autopilot reads its own settings from the window's settings.json, and how they stay guarded:
[[wiki/architecture/autopilot-settings|Autopilot's settings]].

## Not built yet

In Settings: General's agent skill and herdr session, and Connections (SSH); **runners and SSH (the owner's next important feature, 2026-10-31; needs a Herdr machine to test against)**.
The modules library (blockodile.dev's /modules) was skipped by the owner on
2026-11-02. The rules feed is the dock's Rules panel:
[[wiki/architecture/desktop-dock|the dock]].
