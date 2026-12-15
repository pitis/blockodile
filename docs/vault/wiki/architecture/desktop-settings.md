---
type: architecture
project: blockodile
tags: [desktop, settings, keyboard, health]
created: 2026-11-11
updated: 2026-12-15
sources:
  [
    apps/desktop/src/settings_view.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/src/setup.rs,
    apps/desktop/src/launchers.rs,
    apps/desktop/src/login.rs,
  ]
---

# Settings

`settings_view.rs`. mod+comma (`settings.open`) or ⌘K Open settings opens it over the window like
the palette; Escape, or a click outside, closes it; the palette can open over it and takes the keys
first. On screen **unverified** (no window was opened).

## A list of pages, grouped by scope

The owner, 2026-11-11: Settings is "very hard to navigate and understand if they are only for the
selected project". blockodile.dev's docs have tabs across the top (General, Keyboard,
Connections, Launchers). **The list is a deliberate difference from the docs.**

- **The list on the left** (`TABS`, `Tab::group`): **This Mac** holds General, Keyboard, Agents,
  Other machines and Browser extension; **Tickets and runs** holds Tracker, Runs, Reviews and Safety. Agents is the docs' Launchers and Other machines the docs' Connections, under
  plainer names (`Tab::Launchers` and `Tab::Connections` in the code, as their files are
  `launchers.json` and, one day, `connections.json`). **Projects** holds a page for each project in
  the window (below).
- **Every page says its scope** in a pill under its title (`SCOPE`): "This Mac, every project", or
  "Only <project>" on a project's page.
- **The keys** (`Page::step`, tested): they are on the list or in the page (`Page::inside`). On the
  list ↑↓ change page and Tab or ↵ go into the page; in it ↑↓ pick a row, ↵ chooses it and Tab goes
  back. Both stop at their ends. Other machines has no row, so nothing goes into it and its footer
  doesn't offer Tab (`Page::enters`); Keyboard is always gone into, for its search. A click on a
  row puts the keys in the page; a click on a page's name puts them on the list. The picked row is
  lit only while the keys are in the page; a lime bar marks the page's name while they are on the
  list. The footer says which keys apply, and a long page's "N more" note says "Tab, then ↑↓"
  while they are on the list.
- **A held ↵ chooses once** (`settings_key`, `is_held`): its repeats would take the Shortcut key
  round and round and switch the login item on and off.
- **The panel** is 860 wide at most (96% of a narrower window, the page giving way), at most 80%
  of the window's height, the list and the page each scrolling inside it where they are taller
  (a page per project makes the list as long as the window has projects), and at least 340
  tall (about General's own height, so the short pages don't make it jump and none needs a taller
  window than General), and as tall as what it shows above that (`items_start()`). A long page
  shows 12 rows around the picked one (`SHOWN`). The window has no least size, so a very short one
  cuts the long pages.
- **A problem with settings.json names the file** (`settings::set`, `read_autopilot`), so "fix it
  by hand" says where.

## General

- **Shortcut key**: one three-way choice, ⌘ Cmd, ⌃ Ctrl or Both. A click picks one; ↵ on its row
  takes the next (`after`, tested). Written to settings.json's `overlayModifier` by `settings::set`
  (the one field changed, the rest kept in the file's order, since gpui turns on serde_json's
  preserve_order; a file that isn't JSON is refused, not replaced; through a symlink the file it
  points to is written, a link to nothing is refused) and in force at once (the terminals' global
  too); written even when already in force, so a value the window didn't take ("super", read as
  Both) can be fixed.
- **Open at login**: a switch (`crate::switch`, the Queue's too), the login item of
  [[wiki/architecture/desktop-menu-bar|the menu bar]]. Its line names another copy's path only
  when another copy is the one that opens at login. A click anywhere on its row switches it, as on
  Health's row and the install row; the Shortcut key's row takes clicks on its three buttons only.
- **Health** (`setup.rs`, after /docs/troubleshooting; checked when Settings opens, by Check again
  and by ⌘K Check health again, which say what was found): **Terminals** (`herdr --version`, off
  the UI thread, at least 0.9.0), **Terminal server** (the Herdr server) and **Ticket runner**
  (Autopilot), the last two as the poll last found them. A row says "Running" or "Answering", or
  what is wrong. Check again puts
  Terminals back to "Checking" until herdr answers. With herdr missing or too
  old, a fourth row copies the docs' install command (`curl -fsSL https://herdr.dev/install.sh |
  sh`) to paste into a terminal: a button doesn't pipe a remote script into a shell unseen. Not
  here: Restart herdr server (closes every pane; nothing to test it against) and Apply herdr
  display settings (the window streams pane contents, never herdr's own chrome).
- **Policy hook** (`install::health`): the installed CLI's `status --json` (your own
  folder's), "Applied", "Applied and locked", "Applied; the Lock is from an older build: Lock again
  in Settings → Safety", "Not applied", "disableAllHooks is on in ~/.claude/settings.json: Install
  turns it off", "Installed from an older build: Install updates it" (your install isn't what the app
  carries, `install::outdated`), or "Not installed". While Install would end it, a row after herdr's fix offers
  **Install Blockodile** (no password), as do the sidebar row of a continued run waiting on it (an
  amber Install chip, `Needs::Install`, for the waits an apply ends: not installed, an older
  install; a ticket waiting on its first run has no row) and ⌘K. See [[wiki/architecture/desktop|the window]], "Installing".

## Keyboard

The table's commands, each with its id and chord or "unbound" (`Keys::catalog`, named in
`settings::commands`).

- **Search** (`Page::search`, `found`, tested): what is typed on the page filters the
  commands by name or id, in any case; typed from the list, it puts the keys in the page. ↑↓, ↵,
  Tab and Escape are never typed, and a key with ⌘ or Ctrl held is a chord, not text, but for ⌘V,
  which types the clipboard's first line. Changing page clears it. A click on it ends a recording.
- ↵ or a click on a command records: the next keystroke is its chord, written to `keybindings` in
  the docs' language (`settings::written`: `mod` for the key the overlay means, Both taking ⌘ or
  Ctrl alone; arrows and comma by name); Escape unbinds it (`null`) and ends only the recording,
  but for Open command palette, which something must open (the window would put ⌘K back and
  complain at every launch). The command is the picked row of what the search found
  (`Page::command`, tested).
- It reads the file first, so a hand edit since the window opened counts; after a write, only a
  refusal that write brought is said, not the file's older ones. `Keys::check` refuses a chord that
  is typing (no mod, cmd or ctrl), the session digits, ⌘Q, or one another command holds ("⌘N is New
  terminal's: unbind it first"), and nothing is written then; hand-bound `add:<module>` chords
  aren't listed.

## The other pages

- **Agents**: each launcher a row, `Name = command`, and + Add an agent
  ([[wiki/architecture/desktop-terminal|the terminal block]]). The file's path shows only while
  the file has a problem, which is said as "launchers.json: …".
- **Other machines**: this Mac only; sessions on another machine over SSH aren't built.
- **Browser extension**: the folder Chrome loads it from (`install::extension_dir`: the app
  bundle's `Resources/extension`, else this checkout's build), whose one row copies it; whether
  it's built and whether `apply` registered Chrome's host (its manifest exists); the three steps
  to load it. [[wiki/architecture/extension|The browser extension]].

## Tracker, Runs, Reviews, Safety

Autopilot's settings in settings.json's `autopilot` object
([[wiki/architecture/autopilot-settings|Autopilot's settings]]). Chips and switches keep typos out:
a `runModel` typed `opus-5.5` stops every run.

- **Each key is on one page** (`AUTOPILOT`'s fourth column, `settings_of`, tested: 23, 12, 10 and 4).
  - **Tracker**: where the tickets and the code are, the repositories, how often it checks, then
    each tracker's own keys (GitHub's first). Its last line says tokens stay in config.env.
  - **Runs**: the model, the effort (and a kind of run's own, `Kind::Efforts`: checked against
    `RUN_KINDS` and `chat::EFFORTS`, a test holding both to autopilot.sh's pattern), how long a run may go (and a project's own limit), a project's wiki folder (`wikiDirByRepo`,
    `Kind::WikiDirs`: checked as the engine checks it, `wiki::pair`), the
    branches' prefix, the workspace, the context window, `maxTickets`, `talk`.
  - **Reviews**: whose PRs, the reviewers its PRs ask, the review rules (and a project's own), a
    project's review skills, the fix rounds a PR's own review may start (`reviewRounds`) and the
    lowest priority it keeps (`reviewPriority`: chips P0, P1, P2), PR screenshots, `githubOwner`,
    `maxReviews` ([[wiki/architecture/auto-review|the automatic review]]).
  - **Safety**: the permission mode, the tools allowed and refused, the screen with a small model,
    then **Lock with admin password** (`lock_row`, after the settings): `apply --lock`, or
    `--unlock` when it's on, **Lock again** when an older build's (`lockCurrent` false), as root
    behind macOS's dialog, with your installed bundle and its own `node` (so the Lock is your
    build, and root runs nothing outside the folder the guards watch). It waits while Autopilot's
    files wait for Approve (`unapproved`); so does Install when files changed since the last
    approval, which it would trust unseen. A cancel says nothing; Health is read again after.
- **Chips for a setting with a few choices** (`Kind::Pick`): `tickets` and `codeHost` (a test
  holds them to the files in `providers/tickets` and `providers/code`), `runEffort` (Claude Code's
  five, `chat::EFFORTS`), `runModel` (Claude Code's aliases fable, opus, sonnet, haiku; a test
  holds them to the chat chip's `chat::MODELS`) and `permissionMode` (auto, acceptEdits). A click
  on a chip writes its word. The last chip is always "config.env's" (writes `null`). `runModel` and
  `permissionMode` also have **Other**: its field takes any other word (a model's full name;
  `bypassPermissions` is typed, never one click), and the chip then shows what was typed.
- **Only the word a click writes lights a chip** (`chip_of`, tested). Anything else that is set (a
  word that is no chip's, an array, `""`, which Autopilot reads as "off") shows in amber before
  the chips, or as Other's label, and "config.env's" is lit only for a key that isn't set.
- **↵ on a row with chips opens its field, holding the value in force**; it never writes a chip's
  next choice. A stray ↵ would change the tracker, the model or the permission mode, and stop runs
  for an approval nobody meant to ask for (the review's ruling). Typed
  where no Other is offered, a word must be one of the chips' ("One of jira, linear, github").
- **A switch for an on/off setting** (`prScreenshots`, `screenWithClaude`): on, off, then
  config.env's again (`next_flag`, tested). Not set, the switch is dim, with "config.env's" beside
  it: the window can't read config.env, and both are on unless switched off. A value that is
  neither on nor off shows in amber.
- **Everything else is typed in its row** (while one is typed in, Escape ends the
  typing, not Settings, and the palette's chord is ignored). A held ↵ doesn't save the field it
  has just opened. A save that fails keeps the field and what was typed.
- **A chip clicked while another row is typed in is refused** ("↵ saves what you're typing, Esc
  leaves it"): the text would go unsaved under a write that says saved.
- **The same value again writes nothing** (`unchanged`, tested): a click on the lit chip, or on
  "config.env's" for a key that isn't set. A write says what the key is now (`saved`): "runModel
  is opus now. Autopilot stops until you approve the change".
- **An `autopilot` that isn't an object is said** on the page (`read_autopilot`), not drawn as 38
  settings left to config.env.
- **Each page opens with one line**: "A change on this page pauses runs until you approve it at
  the top of the window." The approval itself is unchanged
  ([[wiki/decisions/2026-11-07-approval-in-the-window|approval in the window]]).
- **The Queue's own controls sit above that line**, as they need no approval: on Runs the start
  switch (`start_row`) and Tickets at once, on Reviews Reviews at once (`at_once_row`, without Run
  now). The line then says "A change below". They are clicked, not reached by the keys, as on
  [[wiki/architecture/desktop-queue|the Queue page]]; while Autopilot's last read failed they are
  dim, with why under them. `maxTickets` and `maxReviews`, further down, say the limit above wins
  once it is clicked.
- **The window's messages name the page**: a model Claude Code doesn't know and a run out of time
  say Settings → Runs; an empty board's link and "add it to repos" say Settings → Tracker and open
  it on `tickets`; the panel's Trust authors opens Reviews on `reviewAuthors` (`open_setting`,
  `page_of`).
- **Not built:** the card's "More" fold on Runs (its eight rows all show, the common ones first),
  a list for the time limit (it is typed, in minutes).

## A project's own page

`project_settings.rs`. The owner couldn't tell whether Settings were "only for the selected
project": this page is the one that is.

- **One page per project in the window**, under Projects in the list, in the sidebar's order
  (`settings_projects`: the live Herdr workspaces; one Herdr dropped has no page). Its title is
  the project's name and its pill says "Only <project>". `Tab::Project` with `Page::project` (the
  workspace); the arrows reach them after Safety (`Page::walk`, tested). A project's right-click
  menu and ⌘K open it: **Project settings** (`Cmd::ProjectSettings`).
- **Nothing new is stored.** Each row reads and writes a setting of Autopilot's that is kept by
  project, so a change waits for the approval as any of them does, and the page says so above
  those rows.
  - **Folder**: Show in folder.
  - **Repository**, as read from the folder's origin: Open on GitHub. A folder whose repository
    isn't GitHub's shows only its folder and says why; one still being read, or that git couldn't
    read, says that instead (`repo_read`).
  - **<project>'s tickets from** (#6, [[wiki/decisions/2026-12-09-tracker-per-project|a tracker
    per project]]): chips GitHub · Jira · Linear · Off (`SOURCES`), the one lit where its tickets
    come from now (`source_of`, tested): its own entry in `trackerByRepo`, else the Mac's
    `tickets`; GitHub's lit only with the repository in `repos` (github.sh reads issues from
    there). GitHub and Off write at once; Jira and Linear open the next row's field. Every choice
    goes through `set_tracker` (the Board's Show GitHub issues too: one at a time, the chips dim
    meanwhile): GitHub's own name for the repository, then `model::tracker_on` (tested) writes its
    one entry, in its place, the others' kept, and lists the repository in `repos` for GitHub, or
    for Jira and Linear where a list is set. The Mac's `tickets` is never touched. Off stops its
    tickets only: its reviews go on. ↵ on the row takes the next chip.
  - **Jira project / Linear team**: the key its tickets are scoped to (`LS` in LS-12), typed in
    capitals (`typed`, `model::tracker_key`, tested); ↵ writes `owner/repo=jira:LS`. Under the
    Mac's whole Jira or Linear it says so; under GitHub or Off, choose one first.
  - **Time limit for one run**: the project's pair in `runMinutesByRepo` (`owner/repo=60`), typed
    in minutes; empty is the same as Runs, 0 shows as "No limit".
  - **Review rules**: the project's entry in `reviewRulesByRepo` (`owner/repo: the rules`, entries
    apart by ` | `), typed on one line; a ` | ` in it, or at either end, is refused.
  - **Review skills** (#16): the project's pair in `reviewSkillsByRepo` (`owner/repo=skill,skill`),
    picked by a click on a chip under the row: every skill Claude Code has installed on this Mac
    (`skills::installed`), lit when chosen. The row takes no typing, except when a skills folder
    or the plugins' list is there and couldn't be read: the page then says why, and ↵ takes names
    checked by their shape only (`skills::chosen`).
- **The other projects' entries are kept**, each in its place (`entries`, `own`, `with_own`,
  tested): the lists are cut where bash cuts them (pairs at any blank, rules at ` | ` and at a
  line's end), and only this project's entry is set or taken out. A test cuts `settings_shell`,
  `project_of`, `run_limit` and `review_rules` out of autopilot.sh and runs them on what the page
  writes: a run gets the value written, another repository whose name it starts doesn't.
- **The same value again writes nothing** (`change`, tested), wherever the entry is listed.
- **config.env's entries come along.** A setting in force is settings.json's when it is set there,
  else what Autopilot sourced (`in_force`): `autopilot.sh json` says `runMinutesByRepo`,
  `reviewRulesByRepo` and `trackerByRepo` beside `tracker` and `repos` (the snapshot's fields;
  `test/run.sh`). Tickets from writes from the same (`set_tracker`), so a change waiting for
  approval is written on, not refused; another project's entry Autopilot can't read (a hand-typed
  config.env one) is refused rather than copied into settings.json, where it would stop Autopilot
  (`model::tracker_on`, tested).
- **While config.env isn't sourced, nothing is written from it** (`sourced`, tested): before the
  first approval, and while config.env itself waits for one, `json` reports its lists as empty,
  and a write would hide its other projects. The page says "Approve Autopilot's changes first"
  for a key that isn't in settings.json. A change waiting on settings.json alone doesn't block:
  config.env is still read then. The same goes for an autopilot.sh that doesn't say the two
  settings yet (`Option` in the snapshot), a read of Autopilot that failed (its error shows), and
  a settings.json with a problem.
- **A project's entries go by the name `repos` has for it** (`name_in`): Autopilot matches a
  project letter for letter against GitHub's own name, which a clone's remote needn't have (a
  rename, another letter case), and choosing its tickets' tracker writes GitHub's. A repository that
  isn't in `repos` can't have a time limit or rules of its own yet, and the rows say so. A name
  holding anything but letters, digits and `._-/` is refused (it could read as another pair).
- **Under the Mac's whole Jira or Linear** the two rows say they are for the repository's reviews
  and fix rounds: a ticket's run goes by its project key (`project_of`), on Runs and Reviews. A
  ticket of the project's own Jira project or Linear team carries its repository, and goes by it.
- **A row clicked while another is typed in is refused**, as a chip is on the four pages.
- **Not built:** the card's GitHub project board row (`githubProject` is a list of boards, each
  holding any repository's cards: it isn't one project's, and stays on Tracker) and Remove from
  Blockodile (it is in the project's menu and ⌘K, where it asks first).
- **Off stops its board's cards too.** A GitHub key of a repository whose own tracker isn't
  GitHub's is dropped from every list and board (autopilot.sh's `ours`, in any letter case;
  `test/run.sh`), and `providers/tickets/github.sh`'s `list` takes a GitHub Projects board's cards
  only of the repositories in `repos` when it is set.
- **A new project opens a sheet** (#6): New project (sidebar, ⌘K, Welcome) opens the project's
  page as a sheet (`Page::setup`, `rows(_, true)`) once Herdr made its workspace (`open_project`'s
  `ask`, `ask_tickets`): "New project: <name>", Tickets from and its key, Later and Save and
  approve; a kept project's + doesn't. Any other page drops it (`Page::open`, tested). Its chips
  only pick; Save and approve (or ↵ in the key) saves. Saved, it offers Open its Board and More
  settings (the whole page). Its save is approved at once only when nothing waited before it was
  written, and then only while settings.json's Autopilot entry is all that waits, nothing dropped,
  and the file still holds exactly what it wrote (`model::approvable`, `approve_own`, tested);
  else the strip at the top asks, as for any change. PR #11's review found the first version
  would have approved a run's own settings.json change written back with it. The owner, retesting: "idk how i can select the
  jira from MAY" with the board's link in hand, then asked for an easier onboarding (2026-12-09).
- **The key takes a link** (`model::key_in`, tested): ABC, ABC-12, a Jira board's or ticket's link
  (…/projects/MAY/boards, …/browse/MAY-12), a Linear team's or issue's. While it's typed its chip is
  lit and Tickets from says what ↵ will save.
- **Every tracker but Off is read before it's saved** (`check_then_set`, `autopilot.sh check
  <tracker> <repo>`): the page says "Jira's ABC: 14 to do, 3 of them yours", or why it couldn't be
  read, and then nothing is saved. On the owner's own Jira project through Claude Code's
  connection: about 14 s (2026-12-09). One read at a time (`Check::Busy`); an answer the page no
  longer waits for (Later, another page) saves nothing; ✓ only once `set_tracker` wrote. While an
  approval waits it saves unread: Autopilot refuses `check` then, and a refused command pauses it.
- **Two projects on one repository share its entries**, and the Repository row says who else is
  on it: the settings are the repository's.
- **Known limit.** A `repos` typed by hand in another letter case than GitHub's is taken as it is.
