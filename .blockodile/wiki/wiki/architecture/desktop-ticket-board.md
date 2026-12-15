---
type: architecture
project: blockodile
tags: [desktop, tickets, board, autopilot]
created: 2026-11-07
updated: 2026-12-14
sources:
  [
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/main.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/branch.rs,
    providers/tickets/github.sh,
    providers/tickets/jira.sh,
    providers/tickets/linear.sh,
    autopilot.sh,
  ]
---

# The ticket board

The chat block's **Board** tab, the first of its header's tabs, with the selected project's tickets
in the tracker's columns. The same board shows on a project's page, with a box where Claude adds or
changes its tickets ([[wiki/architecture/desktop-project-page|A project's page]]). The owner, testing the first version in a corner of the Queue block: "shouldnt i
see the board just for the project im in?", then "a better way to showcase the board like a jira
board", then the tabs ("where it writes Chat shell"). Chosen from a clickable mockup with their real
tickets. Not the task board ([[wiki/architecture/desktop-board|The task board]], mod+shift+b), which
holds tasks written here: the two aren't joined.

## What it reads

- `autopilot.sh board all`: every status, where plain `board` is what can start. Each line adds
  `ready` (▶ can start it) and `done` (finished, whatever the tracker calls that). GitHub: every issue
  on the boards, then for a repo with no card its open issues and last 30 closed. An open one with a
  PR that closes it (`closedByPullRequestsReferences`) is In Review with no ▶, and a check doesn't take
  it: the owner saw issues in To do with their PRs open. A card's status on a Project
  board is left as the board says. Jira: To Do, then in
  a second read what's going and what got done in 14 days, so those can't crowd To Do out of the page;
  a project's own Jira project is a search of it (Claude Code's connection has no board API).
  Linear: what's not finished, and what finished in 14 days. Fixtures only, both.
- **The reads go at once** (2026-12-14): every tracker (`board_all`), Jira's two reads, and GitHub's
  open and closed issues of the repos on no board. On the owner's Mac `board all` went from 16–17.5 s
  to 5.6–7.2 s (16–18.7 s before, five runs each over an hour), the same 188 tickets: Jira through Claude Code's connection was two `claude -p` calls
  of about 5 s each, GitHub's `gh project item-list` 3.4 s then each issue list in turn, all one after
  another. A Jira read through the connection is still about 5 s on its own. Every source in
  use is read (`board_all`): one that fails says why on stderr and in autopilot.log and its projects'
  Boards are empty, the others' still come; only none answering fails the read. A ticket two sources
  list shows once, as the first says it (`test/run.sh`, "a tracker per project").
- Read when the tab or the panel opens (when a project's page opens, only if a read is due:
  `open_page`), by **Refresh** in the tab's header, by Check GitHub, after a
  move, and once at the first selection so it's there before it's opened (the panel's To Do count). What's on screen stays until the new
  read lands. Asked for during a read, that read's good answer is dropped and it reads again
  (`BoardReads::again`): its answer may predate a move, and would put the card back with nothing
  saying so. Its failure still lands (below).
- **Also while the tab or a project's page is in front of you, when tickets may have moved**:
  you came back to the window, or a ticket's run started or finished (`read_board_if_due`). With the
  window away, or neither showing (no page, and a grid with no chat block), what moved waits: reading for nobody would spend the budget below. The owner merged four PRs in the browser and
  the board kept showing them In Review, as it had only read when it opened: "maybe we put a refresh
  button? or are there webhooks?". Webhooks can't reach a desktop app: GitHub needs a public address.
- **It isn't polled, and those reads wait 2 minutes after the last one** (`BOARD_GAP`, at most 30 an
  hour). One `board all` on the owner's three repos cost 103 of GitHub's 5,000 GraphQL points an hour
  (`gh api rate_limit` either side, 2026-11-07), shared with everything else using that gh token:
  once a minute would spend more than the limit.
- **A failed read leaves tickets on screen** and says so in the footer (`board_landed`): a rate limit
  or a dropped connection says nothing about them. It's tried again when due, and a good read takes
  the message away (`board_said`). Another error in the footer stays. Unsetting the tracker takes the
  tickets away, as what they show would be from a tracker nobody set. A failed move puts its card back
  itself (`place_ticket`), as the read after it can fail for the same reason.
- **A read that doesn't land ends anyway** (#19). `autopilot.sh board all` is stopped after 3 minutes
  (`BOARD_LIMIT`, `Cli::autopilot_within`; about 20 s is usual) with what it started: it runs in a
  session of its own and its whole group is killed (`wait_within`), at the limit and after a normal
  end too, else a hanging provider and its `gh` stayed behind at every read. The stop says the
  engine's last stderr line ("…so it was stopped. It last said: …"), the only trace of it, as the
  window writes no log. Its stdout is waited for only until the limit: something outside the group
  still holding it makes the call an error ("it ended, but what it started still holds its output"),
  not a call that never returns. A stderr still held (a daemon it left) gets a second, then the
  answer comes without it (`wait_within`, shared with the box's Claude). 3½ minutes in (`BOARD_GIVE_UP`), the window gives the read
  up whatever became of it, saying the engine's own stop didn't come back either (`board_answered`).
- **Each read has a number** (`model::BoardReads`): whichever of its answer and its limit comes first
  ends it, and the other is dropped, so a late answer can't replace a newer read's. A read asked for
  during one (Refresh, a card move: `start` gives None, `again`) follows it: the first one's good
  answer is dropped, as it may predate a move and would put the card back, but a failure still lands
  and says why (`board_ended`), on a first load too. When the read ends, the spinner stops and the
  footer says why it failed; the tickets on screen stay.
- **The likely cause of #19, not proven.** `board_all` sends each provider's stderr through
  `2> >(tee -a "$STATE/autopilot.log" >&2)` (`autopilot.sh`). `tee` keeps the window's stderr pipe open
  until everything writing to it has exited. A provider that runs `claude -p` passes that stderr to the
  MCP servers `claude` starts, and one of them can leave something running. Then `tee` outlives
  `autopilot.sh`, and the old `Command::output()` waited for the end of stderr for good: no board
  process (`tee` isn't one), no read running, the flag set. The group kill after a normal end now
  takes `tee` with it (`what_an_engine_call_leaves_running_is_stopped_when_it_ends`). Nobody
  reproduced it on the Mac where #19 happened: the window had been closed, and no stray `tee` was left.
  What would confirm it: a stuck window (an older build) whose stderr pipe a `tee` still holds
  (`lsof -p <window pid>`, then `lsof` on that pipe). Before, the flag was cleared only by the read's
  own answer: on 2026-12-13 the owner's Board said "Reading…" for 16 minutes with no read running, and
  only quitting the window freed it. A panic in a GPUI task aborts the process, so it wasn't one.
- **Refresh keeps its name while it reads**, the spinner turning before it (`refresh_label`), and is
  never greyed: a grey "Reading…" read as the button gone. A click during a read reads once more after
  it, so a ticket filed meanwhile shows.
- **A window whose app changed on disk says so** each time you come back to it, until it's restarted:
  its binary's modified time at launch against now, a binary gone counting as changed
  (`install::newer_app`): "This window's app changed on disk since it started: quit it (⌘Q) and open it
  again". Only for a binary in an app bundle: a checkout's window runs the build folder every worktree
  shares. It fades, and never replaces an error line: a Board failure is what's wrong now, and the
  notice comes back. A read given up or a late answer dropped is logged nowhere: a window started from
  Finder writes no log of its own (its stderr reaches `~/Library/Logs/Blockodile.log` only when the
  login item started it).
- **A ticket's PRs:** on the card and in its details (`ticket_prs`): GitHub's closing PRs on a loose
  issue (`prs` in `board all`), then what its run reported. The owner: "i should have had a way to see
  the PR link directly". A card on a Project board, or a PR that links without closing, shows only what
  a run reported: `gh project item-list` doesn't say, and asking costs more reads.
- **A ticket picked in the sidebar picks its project**: the Board follows the project whose
  repository the ticket is in ([[wiki/architecture/desktop-sidebar|the sidebar]]). A ticket of no
  project here, picked at launch, gets "Pick a project's session or ticket to see its tickets." over
  empty columns.
- `branch::read_repo`: the project's folder's origin remote, once per folder, tells which tickets are
  this project's (`model::ticket_in_repo`, tested). A ticket of a project's own Jira project or Linear
  team carries that project's repository (`repo`, autopilot.sh's `tagged`) and shows only there;
  GitHub's keys name a repo; the Mac's own Jira or Linear tickets name none and show in every project
  without a tracker of its own (`trackerByRepo`), never in one with its own
  ([[wiki/decisions/2026-12-09-tracker-per-project|a tracker per project]]). A repo renamed since the clone reads as having no tickets until its
  remote is updated: **unverified** whether that happens to the owner. Show GitHub issues asks GitHub
  for its name and keeps that for the folder, so a renamed repo's tickets match after a click. When
  git can't say (no origin, not a repository, a folder away), the Board shows git's words in place of
  "no repository", and Refresh reads the folder again.

## Turning a project's issues on

The owner, on hush with no tracker set: "why cant i see the github issues from hush? and why is the setup
for issues so hard to see?". The tab said "set TICKETS in config.env": a file, not a place in the app,
and only one of the two settings GitHub needs (repos showed only after that was fixed).

- **Mine | Everyone** on the header (`mine_switch`): Mine, as every project's Board starts, shows
  what's assigned to you (each provider's `mine`: Jira by your account, GitHub by your login,
  Linear by its `isMe`) and what Autopilot has, as you started it (`model::yours`, tested); an
  engine that doesn't say `mine` shows all. The owner asked for "only my tickets, or a switch, like
  in Jira" (2026-12-09). Kept per project while the window is open, not saved.
- **Show GitHub issues** (`issues_card`) stands in for the board when the project's origin is on GitHub
  (`branch::on_github`: the host after any `user:token@` says github, so an ssh alias counts), the setup
  is missing (`model::issues_off` on the project's own tracker, else the Mac's: none, or GitHub's without
  the repo in repos), nothing of it is
  on the board, and no approval waits (`model::issues_offered`). A read that failed for another reason
  says that instead. No tracker with the repo already in repos (reviews only) gets it too.
- **The tracker and repos come from bash:** `autopilot.sh json` says `tracker`, `repos` and
  `trackerByRepo` as it sourced them, and the click writes from what is in force (`in_force`:
  settings.json's where set there, else those). The window's `config_value` misreads `export REPOS=`, `REPOS+=` and values over several lines,
  harmless for a chip but not for a write.
- The click asks GitHub for the repo's own name first (`branch::github_name`, `gh repo view`): the
  provider's `key` compares REPOS with letter case, and a hand-typed remote (`Pitis/Hush`) would leave ▶
  refused with the card gone. It also fails, writing nothing, when gh can't read the repo. GitHub's
  name then stands for the folder's repo (a rename's tickets carry it). Then a fresh `autopilot.sh
  json`, so nothing goes by a stale snapshot, and **it refuses while an approval waits**: bash applies
  none of a settings.json awaiting approval, so its repos would be config.env's alone, and a second
  click (or one right after a Settings edit) would write repos without the ones waiting there; Approve
  would then trust the loss.
- It writes settings.json's `autopilot` object once (`set_tracker`, `model::tracker_on`, as the project
  page's GitHub chip does): the project's own `trackerByRepo` entry `owner/repo=github`, never the Mac's
  `tickets`, and the repo added to `repos`, a list kept a list. With no repos in settings.json, what Autopilot
  read comes along, as settings.json's would hide config.env's. Both set already writes nothing. Then the Approve strip (a guard): Autopilot stops until then, and the message says
  so. The board reads after the approval. The card hides while a read runs, so it doesn't come back
  between Approve and the read that follows. From then on repos live in settings.json, where config.env's
  don't count: the card says so when config.env had some.
- **Show and start** was the owner's choice: ▶ needs the repo in repos (the provider's `key`), and an
  empty repos means every repo. So the card says, while repos is empty, that Autopilot then reviews and
  works only in the repos listed, and with no tracker that it starts the issues assigned to you while
  it's on. The other choice, the board reading each project's repo without repos and no ▶ there, was
  about three times the change.
- "Jira or Linear? Settings → Tracker" opens that page at `tickets`. Where the card can't show (a host
  that doesn't say github), the empty board keeps "add it to repos in Settings → Tracker". The menu bar
  panel's Tickets tab still says "set TICKETS in config.env".

## What it shows

- `model::board_lanes`: the tracker's other statuses (Needs decision), then To do, In Progress, In
  Review and Done, which always show. A status in another case is the same column (Grownite's "In
  review"). A ticket Autopilot is on is In Progress before the tracker hears. A `shortcut:` puts every
  other status first: a team's QA comes before To do.
- A card: short key, assignee, title (3 lines), labels, or what Autopilot is doing (its mark and
  "Claude working 4m"). ▶ Start shows on hover or when picked, only on what's `ready` that Autopilot
  has no record of: a loose issue stays open after its run, and ▶ would run it again.
- Each column scrolls up and down, and the row scrolls sideways once they don't fit at 280 pt, as a
  Jira board does. Done was a narrow count that opened on a click, as in the mockup, until the owner saw
  it: "the done is not complete, i should be able to scroll to the right". Neither takes the other's
  gesture (`own_axis`, gpui's `restrict_scroll_to_axis`; without it a vertical gesture pans the row and a
  sideways one scrolls the column). An arrow key keeps the picked card in view (`reveal_ticket`).
- A click opens the details over the columns' right side (`autopilot.sh ticket-text`), with Start,
  Open session while a run has one, and Open.
- **Open session goes to the Chat tab,** where the conversation carries on. The owner, on the terminal
  strip it opened under the board: "it should have sent me to the CHAT, instead of the small terminal".
  A session nothing is driving is resumed there (`takeover`, `model::takes_over`), so the message box
  reaches it. A running one is only read: `claude -p` takes no input, and taking it over would pause it.
  A ticket picked in the sidebar shows its conversation too, and ↵ in its box resumes it (with
  something typed, as a reply to its run). What's typed
  while it opens waits in the ticket's own draft. `takeover --if-idle` leaves a run started since the
  window's last read alone: without it, Open session right after Continue stopped the run.
- **Open session shows the ticket's terminal** (`show_tab`): the resumed session is
  Claude's own screen there. Under a chat laid out above it (Chat + terminal),
  the terminal still folds by hand (`set_folded`, `fold_room`): the block above gets its room, per
  selection, for as long as the window runs; a click on the bar brings it back, and so does a prompt
  only it can answer. The bar doesn't draw the terminal, which would tell Herdr a size it's never
  shown at; it stays connected.
- Keys, while the block is focused: ←→↑↓ pick, ↵ details, ⌘↵ start, / find, Esc close; the footer says
  so. Full is the grid's ⌘⌥F.
- A drag moves a card (`autopilot.sh move <key> <status>`): shown at once, read again after, so a
  refusal puts it back and says why in the footer. A dropped card gets the tracker's own name for the
  column (`Lane.status`): the status named for it, else the only one seen; with several (Won't Do and
  Duplicate) the drop is refused rather than guess. A card Autopilot is on refuses: its run moves it.
  GitHub issues with no board refuse: they have no columns to move between. A card dragged to To do
  and assigned to you is one the next check can start, while Autopilot is on.

## A start you asked for

The owner ▶ Started three hush tickets with the switch off: one ran, two sat at "queued" in In Progress: "we
should be able here to have multiple sessions, no? especially since autopilot is closed".

- A start waits for "tickets at once" like any other (1 by default; [[wiki/architecture/desktop-queue|the Queue page]]'s Off / 1 / 2 / 3).
  `run` (▶ Start,
  Start now, Start copied ticket), `next` (Run now), `unpause` and `continue` mark the item `manual`, and
  with the switch off a freed slot goes to those only; anything queued without you, a review included,
  still waits for the switch. `unpause` and `continue` refuse an item whose session you took over.
- **The mark lasts until you queue it some other way:** it stays through the run and through the
  automatic re-queues (an API error, a guard change), so those pick up again; Retry and Approve clear it,
  as they queue without starting. Only a queued item's mark counts.
- **What frees a slot moves the queue on:** a run that finishes, Cancel, Pause, and an at-once
  change; after Approve too, since nothing starts while a guard change waits (`continue_queue` returns,
  or `work()` would only put it back). `unpause` and `continue` under a session you took over are refused
  before they touch the item: marked and queued, it would resume headless once your session ends.
- A queued card says why (`model::held_says`): "Waiting: Blockodile isn't installed on this machine"
  while the engine holds every run, "Waiting: 1 of 1 running · tickets at once", "Waiting:
  tickets at once is Off", or "Waiting: starting by itself is off (the Queue's switch, or Start now)"
  for one queued without you.
  Other statuses read "Blockodile: done".
- Not changed: Fix on My PRs queues a round that waits for the switch.

## Traps

- **The chat's keys:** `key_down` asks `ticket_key` first and doesn't reach `chat_key` while the tab
  shows, or what's typed lands in the hidden draft.
- **Autopilot's stops:** `move` and `ticket-text` go through the trust gate like `board`. Runs are
  denied `autopilot.sh move`: with it, a run could set any ticket's status with the tracker's token,
  which it doesn't hold. The hook still lets a run call other `autopilot.sh` commands (`approve`,
  `resume`): an older gap, **open**.
- **A ticket's chat doesn't ask Herdr for its session.** Herdr's `agent_session` is null without its
  Claude hook (`herdr integration install claude`, not installed on the owner's Mac), and the chat then
  only says to install it. `chat_session` falls back on a ticket's record. A sidebar session still needs
  the hook, and without it a `/clear` in a ticket's session leaves the chat on the old transcript.

## Unverified

The tab on screen beyond the owner's test build; Show GitHub issues on screen and on a real
settings.json (unit tests only); a real card moved by drag or ▶ on a real ticket; Jira
and Linear live (fixtures only).
