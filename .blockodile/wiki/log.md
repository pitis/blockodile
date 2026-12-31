# Log

Append-only. `## [YYYY-MM-DD HH:MM] <op> | <title>`

## [2026-12-03 09:00] init | Blockodile, a local agentic IDE

The repo holds the desktop window (`apps/desktop`), the policy hook and the `blockodile` CLI
(`apps/cli`, `packages/core`), Autopilot (`autopilot.sh`), and the website (`apps/web`).
Everything runs on your Mac. The vault starts from `index.md`.

## [2026-12-03 09:00] feature | The browser extension

`apps/extension`: the menu bar panel in Chrome, talking only to `blockodile` through Chrome's
native messaging. The owner dropped the AI-site guard the spec planned, and asked for heroui-vue at
HeroUI's own look with a lime accent. Settings → Browser extension shows how to load it,
and the app bundle carries it. [[wiki/architecture/extension|Browser extension]].

## [2026-12-06 03:30] feature | Install without sudo, with an opt-in Lock

`blockodile apply` runs as you into `~/Library/Application Support/Blockodile`, merging the hook into
each agent's own settings; Autopilot's runs carry it in `--settings`, and your sessions without it are
a warning, not a wait. The old root install is Settings → Safety → Lock with admin password.
[[wiki/decisions/2026-12-06-install-without-sudo|Install without sudo]].

## [2026-12-06 04:10] decision | What the hook can't parse is a warn in your own sessions

Installed on the owner's Mac, the hook prompted on every command it couldn't parse. In an attended
session such a command is now a warn (logged, no prompt); what may be a blocked command or a protected
file still asks, and runs still block all of it.
[[wiki/architecture/cli|the CLI]].

## [2026-12-06 06:30] fix | PR #8 review: loose reading, managed settings, the install in runs

Five reviewers on PR #8. Fixed: a command the hook can't parse is read loosely, so a protected file
or blocked command in it asks (`cat .env; case …` had been a warn); `hooksLocked` comes from Claude
Code's managed settings whoever wrote them (IT's `disableAllHooks` let runs start unguarded); a run
may not touch Blockodile's install, its PATH link or the other agents' hook files, nor start
`claude --setting-sources`; a re-apply leaves unchanged files untouched (a chmod moved node's ctime
and paused runs); `apply` says "no agents found" and why a settings file couldn't be opened; the
Lock waits for a current snapshot. [[wiki/architecture/cli|the CLI]].

## [2026-12-07 15:10] fix | `**/name` in a command no longer asks in an ordinary repo

`rg --glob '**/package.json'` asked ("files:glob") in a 4,500-file repo: the walk that checks what
a glob word matches read every folder afresh for each reading, went through `node_modules`, and
stopped at 10,000 per word. Now a word has 50,000 more to draw on, listings are kept for the
decision, and a `**` with one part after it looks one level into an install. Four reviewers; what
the shortcut does not see, the timings and what still asks:
[[wiki/architecture/cli|the CLI]], Traps.

## [2026-12-07 15:35] feat | A session's header: Chat and its model, no Board tab

The owner, on a Claude session's header ("Board 6 · Claude · claude LIVE"): the board has its row
in the sidebar, "Claude" is said twice, and the model and effort would say more. Now the header is
one Chat tab and the model chip (once a model is read; the name and LIVE until then); the Board's
tab shows only over a board asked for by ⌘K. The transcript is read while a Claude runs in the
session shown, 29 to 41 ms each time one is shown on the largest here:
[[wiki/architecture/desktop-layouts|the window's layouts]], Tabs.

## [2026-12-07 23:30] fix | An ln can't plant a way round the install shortcut

The owner would not take the install shortcut as it stood. Tried on the branch's build: `ln -s
../../../../secret/key node_modules/a/b/c`, then `cat **/c`, read a file a path rule protects
(`main` blocked the second). Now a symbolic `ln`'s own names are read from the folder its link
may go in, as the system reads a relative target, so the first is blocked. Five reviews in three
rounds: the first build read every word of the command from there (a `cat` beside an `ln` into
`~` was blocked, eleven links asked); the second walked the `ln`'s wildcards from the link's
folder and took 2.8 s on one `ln` of 280 names; the third looked each read up on disk (2.7 s for
44 deep names) and missed `ln -{s,f}`. Now the names before a name, by their text, from that
name's folders, under a cap, with a hidden flag counted as there. What still plants a link unseen, and two older gaps found on the way (a folder-wide search
follows a planted link; a `cd` to a wildcard folder):
[[wiki/architecture/cli|the CLI]], Traps.

## [2026-12-08 18:50] fix | `~+` and `~name` are read as the shell reads them

A fourth review, of the `ln` rule's last form, found `ln -s ../../../.ssh/config
~+/node_modules/a/c` allowed. The cause was older than the rule: the hook expanded `~`, `$HOME`
and `$PWD` only, so `cat ~+/../.ssh/config` and `cat ~dev/.ssh/config` were allowed on `main` and
read the key. Now `~+` is the cwd and `~name` the folder beside the home, in every word, `cd`
target and link folder. The same review timed 175 names 500 deep at 1.5 s under the `ln` cap: a
deep folder now counts for more, and the rule adds at most about 0.15 s. Limits:
[[wiki/architecture/cli|the CLI]], Traps.

## [2026-12-08 20:30] fix | A brace, a name said twice and a program's `-C` are read as they run

A second review of the `ln` rule found two plain `ln -s` it missed: a brace in the target (`ln -s
../../../.ss{h,}/config node_modules/a/`), which the shell expands before `ln` runs, and a folder
said twice, so that it came before its target. Both are read now, with a folder named `-` or like
a flag after `--`, and a quoted `~` target after a `cd`. The review also found an older gap, on
`main` too: `env -C ~ cat .ssh/config` and `tar -C ~ -czf d.tgz .ssh` were allowed. A program's
`-C`, `--chdir` and `--directory` now give a folder to read the command's words from, as a `cd`
does. Limits: [[wiki/architecture/cli|the CLI]], Traps.

## [2026-12-09 02:25] feat | brew install: the app carries the CLI and the engine

Part 3 of the local-IDE spec, built and not released. `scripts/bundle-app.sh` puts the CLI and the
engine in the app as `apply` installs them, and the window takes its CLI and engine from there
and its PATH from your login shell; Health says when your install is older than the app; Welcome has an "Install Blockodile"
step; `make release` zips the app onto GitHub Releases and writes the cask in
`pitis/homebrew-tap`. Found while checking: `apply` fails with Homebrew's own Node (a copy of it
can't start), which the cask depends on. Open, the owner's call:
[[wiki/decisions/2026-12-06-brew-install|brew install]]. The PR's review found that before
Install the app's engine took brew's plain wrapper for the hook: it now asks your install's, so
runs wait; and that an engine-only release went unnoticed: Health now compares every file.

## [2026-12-09 14:55] build | A tracker per project

Each project's tickets come from its own tracker (`trackerByRepo`, the project page's Tickets from
chips and Jira project / Linear team key), else the Mac's `tickets`; the owner's ask after a change
for a work project changed blockodile's too. Jira works without a token through Claude Code's own
Atlassian connection (`providers/mcp.sh`). Each Board shows only its project's tickets; New project
opens its page on Tickets from (#6). [[wiki/decisions/2026-12-09-tracker-per-project|The decision]].

## [2026-12-09 16:10] review | A tracker per project (PR #11)

Five reviews; fixed: one failing tracker no longer empties every Board, a Jira note with no time
from the connection says so instead of taking the Mac's (which could resume a run with its own
note), a connection call gets one turn and says why it failed, waiting tickets are asked about at
most once an hour, a GitHub issue of a project not on GitHub has no tracker (one already queued is
dropped, saying so), and Linear keys take `_`. Choosing GitHub still lists its repository in an
empty repos list (GitHub's Board needs it), now saying so on the page.

## [2026-12-09 18:40] feature | New project's sheet, and Mine on the Board

New project opens a sheet: where its tickets come from, the key read from a pasted board or ticket
link, checked before it's saved ("Jira's MAY: 14 to do, 3 of them yours"), and Save and approve.
Each Board starts on Mine (assigned to you, or Autopilot's), with Everyone beside it.
[[wiki/architecture/desktop-settings|Settings]], [[wiki/architecture/desktop-ticket-board|The ticket board]].

## [2026-12-09 19:00] review | New project's sheet and Mine (PR #11)

Two reviews of the sheet. Fixed: Save and approve could approve a run's settings.json change
written back with its own (now only what it wrote, alone, still in the file); a check in flight
raced a second choice and said ✓ before the save; the sheet's chips saved on a click; a link's
workspace (acme-2) read as its key; `check` while an approval waits paused Autopilot; a Board
whose who-you-are failed was empty. Run on the owner's own Jira project through the connection:
it read, with their tickets marked; the first who-you-are call flaked once, then was kept.

## [2026-12-12 04:00] fix | The connection's long answers, and a repo on another tracker (PR #14)

On a real setup both sources failed and the Board was empty: Claude Code named a long answer's
file in a `<persisted-output>` block that `mcp.sh` didn't know, and GitHub's read asked for the
issues of a repo whose project is on Jira, whose issues are turned off, failing github.sh's whole
board. `mcp.sh` reads both forms (the path from the first two lines, where Claude Code names it,
never from the preview) and says so when the block is in words it doesn't know; `github.sh` asks
GitHub for the issues of only the repos whose tickets come from GitHub. Issue #12, worked by the
agent itself. [[wiki/decisions/2026-12-09-tracker-per-project|The decision]].

## [2026-12-12 20:30] fix | The engine under macOS's old bash (issue #13)

The extension's popup said "autopilot needs bash 4.4+" on a Mac with Homebrew's bash: Chrome starts
the native host with a bare PATH, so `#!/usr/bin/env bash` found macOS's 3.2. Under an old bash,
`autopilot.sh` now runs itself again under `/opt/homebrew/bin/bash` or `/usr/local/bin/bash` when
one is 4.4+, and starts its providers with its own `$BASH` (their `#!/usr/bin/env bash` found 3.2
under launchd's tick too: Linear's and Jira's `${x,,}` failed there). `env -i HOME=… PATH=/usr/bin:/bin blockodile status` read the agent after the change
and couldn't before. [[wiki/architecture/extension|The extension]].

## [2026-12-13 02:00] fix | A jq filter in a command no longer asks (#18)

`.a[] | [.b]` made the hook ask `files:glob`: bash's reading of the `[.` that never closes
couldn't be told. A class the readers (bash, zsh/git, BSD fnmatch) close in different places is now
read each way and judged like any glob; past three such classes the word still asks, and that ask
says in plain words what Blockodile can't tell. [[wiki/architecture/cli|CLI]], "Traps".

## [2026-12-13 02:31] fix | Bracket readers corrected after review (#18, PR #20)

The first model let through words that reach a protected file (`.ss[[.h.][.]/id_rsa` is
`~/.ssh/id_rsa` in bash 5.3 and `find`): an element opener that never closes is plain characters
and the class goes on. A class with an opener is now read as ending at every `]` of its part and as
a literal `[`; the plain-words prompt is only on that ask. [[wiki/architecture/cli|CLI]], "Traps".

## [2026-12-13 02:40] feat | The popup has a Projects tab: queue a project's tickets, see yours

Issue #17: a fourth tab lists every repo the agent works in with its tickets (Can start, Mine), a search,
and Queue (`run <link>`); the host answers `board` and `queue`. The last read stays in `storage.local`.
[[wiki/architecture/extension|Extension]], "How the popup reaches Autopilot".

## [2026-12-13 03:10] fix | The Projects tab's kept read survives Chrome, and a finished ticket gets no Queue

PR #21's review: store the plain board (Chrome keeps a proxy's arrays as objects), drop a kept read
that isn't usable, mark each ticket with the agent's item status from the whole snapshot, Mine as
`mine !== false`, and four tabs that fit 400px. [[wiki/architecture/extension|Extension]].

## [2026-12-13 12:00] fix | The Board's Refresh can't stay on "Reading…" with no read running

#19: a board read is given up past its limit (the engine call stopped at 3 minutes, the window's
own limit 30 s later), its late answer dropped; Refresh keeps its name with a spinner; a window
older than the app on disk says to quit and reopen. The cause of the stuck flag wasn't found.
[[wiki/architecture/desktop-ticket-board|Ticket board]].

## [2026-12-13 14:00] fix | The Board's reads: a failure before a queued read is said, the call returns by its limit

PR #22's second review: a failed read that another follows still says why (`board_ended`), the
queueing rules live in `BoardReads` (`Ended`), `wait_within` waits for the pipes only until its
limit, the stop keeps the engine's last stderr line, and the changed-app notice comes back at each
activation. The likely cause of #19 (a `tee` outliving `autopilot.sh`) is written down as not
proven. [[wiki/architecture/desktop-ticket-board|Ticket board]].

## [2026-12-13 18:12] fix | The hook reads a bracket class as every reader does (#23)

The reviews run after #20's merge found words the hook allowed and a reader expands to a protected
file (`.s[/s]h/id_rsa`, `.ss[^]/id_rsa`, `.ss[.\]h]/id_rsa`, `.ss[[.h{],]}/id_rsa`): 13 by hand,
5 of them opened by #20. A word is now read bash's way and the wide way (a class may hold a `/`,
zsh's `[^]`), an unquoted word's braces are expanded first, and a class that closes after an
escaped `]` is `?`. Past a cap the word asks, and what was read is judged. The plain-words ask is
for a quoted word only, and gives way to any other ask. Two sentences of the #18 entries above
were wrong: an opener that never closes matches nothing in macOS's `find`, and bash 3.2 takes the
`[` literally only for `[.`. [[wiki/architecture/hook-bracket-classes|How the hook reads a
bracket class]].

## [2026-12-13 19:40] fix | What the review of #26 found in the fix (#23)

Five reviewers on PR #26's first commit. Three holes: past the forks cap a word whose one-way
reading was itself skipped the ask (`cat .[[.e.][[.n.][[.v.].[[.l.]ocal`, new in that commit);
past 256 brace alternatives nothing asked when a widened class took a brace with it (older); a
search glob with an opener and no closed class (`k[[.1.]`) no longer went to Node's matcher (new).
And asks main did not have: a quoted regex's `{2,}` read as braces, and a class with an escaped
`]` forked, so five everyday regexes asked. All fixed; the generated comparison now also runs with
files protected by name and with four to six classes a word, which the first one could not reach.
The fixes' own review found two more: reading a class with an escaped `]` one way missed macOS
`find`, which ends it there once a member matched (`find -name '.[e\]n[v]'` is `.env`), and a
quoted word's braces were no longer expanded where a class takes one with it.

## [2026-12-14 10:00] update | The popup's board read lands though it closes, and a tracker that failed says so

Issue #24, the review of PR #21: the service worker reads the boards into `storage.local`; the
host passes a failed tracker's stderr lines as `failed` and checks the engine's output against
core's new `panelBoardSchema`; Mine adds the agent's held tickets; a refused Queue gives every
tracker's line. [[wiki/architecture/extension|extension]].

## [2026-12-14 15:30] fix | What the review of #29 found in the popup's board read (#24)

- An older CLI's board (no `failed`) is still a board: core's schema defaults it to `[]`, so a
  new extension beside an old install, and a read kept from before, still show.
- The worker's read ends at `READ_LIMIT` (the port is closed, Chrome stops the helper), and
  always clears `boardReading`; Chrome's start clears one a stopped worker left. A read that
  can't be kept says why. "Native host has exited." reads as the helper sending no answer.
- With no tracker answering, each tracker's line shows, not only the first. A message the
  helper couldn't read is "Blockodile's helper failed", no longer "older than this extension".

## [2026-12-14 14:05] update | A quoted filter, regex or body its program reads as no glob is not a pattern (#25)

`architecture/cli.md`: `BODIES`; the jq, gh --jq, curl -d and sed shapes that asked now allow,
and so do grep and rg regexes with a class like `[^/]*` that blocked in a folder holding a
protected dotfile ([[wiki/architecture/hook-bracket-classes|bracket classes]]).

## [2026-12-14 15:40] fix | What the review of #30 found: awk, find -regex and more stay patterns

`architecture/cli.md`: awk and `find -regex` are no bodies (awk runs sh, `-regex` picks files);
jq with `--arg`, a redirect's target, `./jq`, a function or `PATH=` keep every word a pattern; a
clustered `curl -od` is no `-d`. Each was a block on main the first version allowed.

## [2026-12-14 16:30] fix | Bodies count only in a command of plain, known programs (second review of #30)

`architecture/cli.md`: after a second hunt found more ways to make `jq` run something else (a
startup file, an exported function, zsh's tables, `read PATH`, a gh alias), a command with any
program outside `BODIES` and `PLAIN` has no bodies; sed is out (its `e` flag runs sh); curl's `-d`
counts only when it isn't another option's value; an unnamed long option keeps its value a pattern. A third hunt found `jq -rn '"upload-file=…"' | curl -K -`: curl takes
its config from stdin and expands braces there, so a curl with any option outside a short list, or a `PLAIN` program
with any option (`sort --compress-program`), means no bodies.

## 2026-12-14 · pitis/blockodile#31 (part): the queue's order is the engine's

`autopilot.sh order <id> up|down` moves a queued item one place in the order runs start (`[queued, rank]`): it trades
both with the nearest queued item that way, so a paused row keeps its place; two queued in the same second at the same
rank get the moved one's rank nudged past. The native host takes `{type: act, action: order, id, to}` (core's
`hostRequestSchema`) and runs it; `places` moves it that many at once (a drag). The popup's Queue tab replaces
Tickets, Reviews and Done with one timeline (Earlier, Now, Up next, My open PRs; `extension.md`). The window's Queue
page became the right panel's first tab, the same line (`desktop-queue.md`); `model::queue_groups`, `GROUPS` and
`DONE_SHOWN` went with the page.

## [2026-12-14 17:10] fix | Review of #33: moves among tied items are one place, nothing waiting is folded away

`architecture/desktop-queue.md`, `architecture/extension.md`: the engine, the window and the popup order Up next by
`[queued, rank, id]`; `order` renumbers every queued item under one lock (a three-way tie jumped two places, two
moves at once lost a queued time); the window's Now holds everything that waits on you and Earlier opens 30 at most.

## [2026-12-14 17:30] decision | Your own ticket text isn't screened, and an install you run asks right then (#28)

`decisions/2026-12-14-own-text-and-install-approval.md`: the trackers head your own unedited ticket text "--- your
comment:" and screening drops it, as for PR text; `apply` in a terminal asks to trust the guard files it changed, in
the approval dialog. `architecture/cli.md` and `decisions/2026-11-07-approval-in-the-window.md` say so.

## [2026-12-14 19:00] fix | Review of #34: a NUL can't fake your header, and an install says what it trusted

`decisions/2026-12-14-own-text-and-install-approval.md`: `esc`/`line` drop NULs; `apply` in a terminal always asks the
engine (a Node upgrade changes a guarded file `apply` didn't hash); `trust-guards --ask` says "trusted" only when it
trusted; Jira and Linear tests for your own comments.

## [2026-12-14 18:30] fix | Every project in the sidebar keeps its Board and its own tickets (#35)

`architecture/desktop-sidebar.md`, `architecture/desktop-projects.md`: a project Herdr dropped (no session open) was
drawn as a header and "No sessions" only, and its running ticket sat in "Other tickets". Now it has its Board row
(a click opens the project again and shows its board) and its tickets under it.

## [2026-12-14 19:40] feature | Each kind of run can have its own model (#39)

`architecture/autopilot-settings.md`: `runModelByKind` (`RUN_MODEL_BY_KIND`), `kind=model` pairs as `runEffortByKind`'s,
checked in `settings_shell`, by `MODEL_PAIR` before it reaches `--model`, and in the window's Runs page. A new kind, `ci`
(a red CI's fix round), for effort and model. Default `ci=sonnet mention=sonnet`; tickets and reviews stay on `runModel`.

## [2026-12-14 21:00] feature | Usage per project (#38)

Each ended run is a line of the engine's `usage.jsonl`; `autopilot.sh usage`, `blockodile usage` and
the window's Usage page (sidebar, ⌘K) sum runs, PRs opened and merged, run time and cost at API
prices per project, over 7 days, 30 days or all, with runs per day and Export CSV.
[[wiki/architecture/usage|Usage]].

## [2026-12-14 23:50] perf | The board reads its trackers at the same time

`architecture/desktop-ticket-board.md`: `board all` took 16–17.5 s on the owner's Mac, every read waiting for the one
before (Jira's two `claude -p` connection calls, GitHub's board and each repo's issue list). Now the trackers, Jira's
two reads and GitHub's open and closed issue lists go at once: 5.6–7.2 s (16–18.7 s before), the same 188 tickets.

## [2026-12-15 00:50] feature | Remove project and delete its tickets

`architecture/desktop-projects.md`: Remove project only closed the Herdr workspace; the project's unfinished tickets
stayed in the Queue and its repo in Autopilot's settings, so its tracker was still read. ⌘K now has "Remove project and
delete its tickets: <name>" beside it: `autopilot.sh forget-repo` deletes the repo's tickets that aren't done, and the
repo leaves `repos`, `trackerByRepo`, `runMinutesByRepo` and `reviewRulesByRepo` (approved at the top).

## [2026-12-15 02:10] fix | The Queue panel is drawn as its mock-up

The panel #33 built (rows as bordered cards with every button, the at-once chips on top, Earlier
cards with Take over, a second line that showed only "…") is redrawn as #31's mock-up: one rail
with a gutter, quiet Earlier lines, Now cards, numbered Next rows with their moves on hover. A
stopped run and a PR for your review moved from Now to Earlier, as the mock-up has them, and are
never folded. Checked against the mock-up's own source: one header block (no ✕), a flagged card
has Approve, Read it, Skip, a Next row's moves lie over its end, the dock is 400 wide with the
Queue in it. [[wiki/architecture/desktop-queue|The Queue]].

## [2026-12-15 03:05] fix | A merged ticket's GitHub card moves to Done by default

With no `githubMergedStatus` set nothing moved a card out of In Review once its PR merged; a refresh now
moves it to Done. Jira and Linear stay opt-in. [[wiki/decisions/2026-11-11-merged-moves-ticket|A merged PR moves its ticket on]].

## [2026-12-15 03:50] fix | No shell bar: a session starts as its terminal alone

The default layout is Terminal only, a shell never folds to a bar, and a session still on the old
default (Terminal + shell) has that shell closed once, at the first Herdr read after the upgrade.
The owner: "remove the shell bar completely". [[wiki/architecture/desktop-layouts|The window's layouts]].

## [2026-12-15 04:06] feat | Each project gets a living wiki in its repository

`autopilot.sh wiki <owner/repo>` (and `blockodile wiki`) queues a run, in the tickets' lane, that writes the
repository's wiki into `docs/wiki/` and opens its PR; every ticket run's PR updates the pages its change touched.
The window's Wiki tab waits for the owner's yes on the mock-up (#37). [[wiki/architecture/project-wiki|A project's wiki]].

## [2026-12-15 04:20] feature | A readiness score per project

`blockodile readiness [<folder>]` scores a repository from its files: a level of five (80% of a
level's criteria reach the next), nine pillars, 27 criteria each with a reason and a fix, its last
200 runs kept so the level has a history. A project's page shows it on a Readiness tab beside its Board.
Handing the failing list to the agent is not built. [[wiki/architecture/readiness|Readiness]].

## [2026-12-15 04:30] feat | A PR Autopilot opened is reviewed by itself

A ticket's run that opens a PR queues a two-pass review (again on new commits, not for a draft);
its findings carry P0 to P2, start fix rounds on the PR's branch (`reviewRounds`, 2), and one
summary comment is kept up to date. Rules also come from `.blockodile/review.md` on the base
branch and each project's `reviewSkillsByRepo`; the Changes tab shows state, outcomes, focus and
Edit. #16, first PR; no real run tried. [[wiki/architecture/auto-review|The automatic review]].

## [2026-12-15 04:30] feature | Automations: a prompt of yours on a schedule

Ticket #48. The engine keeps each automation in a folder of its own beside its config, the tick queues a run
when a scheduled time has passed (missed ones made up once), and a run is an item of kind `automation` in its
own lane. `blockodile automation …` and the window's Automations page are the engine's commands.
[[wiki/architecture/automations|Automations]].

## [2026-12-15 05:10] feat | The wiki is an autowiki, and the window has its Wiki tab

The wiki's shape (index, log, pages by kind, frontmatter, traps), the record of each generation in the
index, incremental runs from the recorded commit, a ticket run sent back once when its PR left the wiki
alone, and a per-project folder (`wikiDirByRepo`; this repository's is `docs/vault`). The window's Wiki tab
reads it from the checkout. [[wiki/architecture/project-wiki|A project's wiki]],
[[wiki/architecture/desktop-wiki|The Wiki tab]].

## [2026-12-15 05:40] fix | The automatic review only reaches the agent's own PRs, and screens what it is given

A security review of the branch: the review and its fix round go only to a PR you opened, on a
branch Autopilot made, not a fork's; the findings and the repository's rules file are screened
(a hit holds the item for Approve); the rules file no longer overrides the engine; secret shapes
are redacted from the summary and the kept findings. [[wiki/architecture/auto-review|The automatic review]].

## [2026-12-15 07:30] fix | The automatic review says when it didn't happen, and reads GitHub's errors as errors

PR #52's review: the real `gh api` prints an error's body on stdout, so a repository without a rules
file got GitHub's 404 as its guidance and a failed edit posted a second summary (the fake now fails
the same way). A review that ends without a result is said on the PR and in the window, and tried
once more; "being fixed" is read from the fix item; a round that pushed nothing is said; a later
review reads the branch's own commits only; a reworded finding near a dismissed one stays out.
[[wiki/architecture/auto-review|The automatic review]].

## [2026-12-15 09:30] fix | Automations: what a run can't change, and what no longer fails silently

The review of PR #51. A run can't change an automation: the engine refuses its six changing commands inside
a run, the hook lets it write only its own `reports/` and `memory/` (every compared path in small letters,
which closes #53), and an automation that changed while a run was going is paused until you've read it. A
blocked run holds its schedule; a broken record is listed and said once; `put_file` gives up instead of
hanging the tick; a starter is added paused. [[wiki/architecture/automations|Automations]].

## [2026-12-15 09:40] review | Readiness after PR #50's review

A folder inside a repository is scored as the repository; a git failure, an unreadable file and a
link are each said as what they are; a kept file that doesn't fit loses nothing without a word
(`note`); Level 5 takes the agent's own runs (a ruling, the owner's to change); a file under an
end-to-end folder is not a unit test; the window keeps a report through a failed Refresh and checks
Node's version. One fixture holds the CLI's JSON and the window's parser together.
[[wiki/architecture/readiness|Readiness]].

## [2026-12-15 12:00] fix | The automatic review's summary is posted by one check at a time

PR #52's second review round: a finishing review, a tick and a Refresh could each post a first
summary comment at once; a per-PR lock now covers the read of `comment` and `posted` to their
write. A failed post is kept in the findings file (`postFailed`), not the review item's note,
so the "did not finish" line quotes only the run's words. [[wiki/architecture/auto-review|The automatic review]].

## [2026-12-15 12:05] fix | The wiki's review round: checked runs, a send-back that keeps its turn, a tab that reads once

A wiki run is done only with its PR and a record on the default branch; none starts from a run or over an open wiki PR;
the engine never fetches a run-writable clone; the ticket check reads the pushed branch of the run's own worktrees and
keeps the first turn's DONE line, PRs and cost. The Wiki tab stays inside the checkout, says what it couldn't read, works
the tree out once per read and names a PR only when a page made the last change. Every PR adds a log line (the owner's
ruling, `docs/vault/CLAUDE.md`). [[wiki/architecture/project-wiki|A project's wiki]], [[wiki/architecture/desktop-wiki|The Wiki tab]].

## [2026-12-15 12:30] fix | Automations: the after-the-run check covers state and memory

A security review of PR #51: the check that pauses an automation changed during a run now also
compares its state and another automation's `memory/`, with the engine's own pauses and resumes
noted as they happen; the run hook lets only `automation list|log|starters|check` through and
refuses a command that unsets or sets `BLOCKODILE_RUN`. Text checks narrow, the check after the
run is the backstop. [[wiki/architecture/automations|Automations]].

## [2026-12-15 12:42] fix | The wiki checks read the branch of the PR the run named

The wiki run's check and the ticket run's check read the branch of the PR named in the DONE line, from the code host
(`pr-head` in each code provider), so a stale `-pages` branch or an earlier run's worktree is never read in its place.
The ticket check reads the branch as pushed (`origin/<branch>`), whatever its upstream. The Wiki tab drops a read that
lands for another project and shows the engine's error when its snapshot never loaded. [[wiki/architecture/project-wiki|A project's wiki]],
[[wiki/architecture/desktop-wiki|The Wiki tab]].

## [2026-12-15 14:00] fix | Automations: the engine knows a run by its callers, and each run keeps its own note

The second security review of PR #51. `automation add|edit|run|pause|resume|remove` is refused when a
caller is a running item's process (a run's child can't unset that, as it can `BLOCKODILE_RUN`); resuming
one paused for a change during a run, or a starter not read, takes a dialog's click; each run keeps its
own note of the automations (`autosums.d/<run id>`), leaving out memory of automations whose own run
overlapped it; a queued run doesn't start on a definition that changed; a link in `memory/` keeps an
automation from running; the menu bar panel lists automation runs on Tickets; a run held in the Queue
is `held`, with no Resume. [[wiki/architecture/automations|Automations]].

## [2026-12-15 14:25] fix | Claude terminal header

A connected Claude pane no longer repeats its name and LIVE while waiting for model data or beside Chat. [[wiki/architecture/desktop-layouts|Window layouts]].

## [2026-12-15 15:30] fix | Wiki on the project page and in default sessions

Open [[wiki/architecture/desktop-wiki|Wiki]] without changing layouts or starting a session. Hidden Board commands stay inactive.

## [2026-12-15 16:43] feature | Project processes

Moved the vault to .blockodile/wiki and added [[wiki/architecture/project-processes|Project processes]], review configuration and readiness checks.

## [2026-12-15 17:12] feature | Project review providers

Added the Claude, Codex and Both selector to [[wiki/architecture/project-processes|Processes]]. Blockodile selects both for its own [[wiki/architecture/auto-review|PR reviews]].

## [2026-12-15 18:18] feature | Native PR review tools

Added the Claude PR Review Toolkit and Codex native review choices to [[wiki/architecture/project-processes|Processes]]. Both are selected in this project. See [[wiki/architecture/auto-review|review execution and verification]].

## [2026-12-15 18:33] fix | Session Wiki tab

Opening [[wiki/architecture/desktop-wiki|Wiki]] keeps the existing session tabs and grid layout.

## [2026-12-15 12:00] feature | One chat per pull request

A ticket's run and the reviews and fix rounds on its pull request are one sidebar row and one chat
(`#56 Show disk use · PR #67`), grouped by the PR's repository and number; its status is the active
run's, and a ticket isn't "ready for you" while a round is pending (#68).
[[wiki/architecture/desktop-sidebar|The sidebar]]. https://github.com/pitis/blockodile/pull/69

## [2026-12-15 20:00] fix | One chat per pull request: review fixes

A mention's `prs` no longer claim a ticket's rounds; GitLab subgroups keep their whole path in a
PR's identity; the terminal block and Alt+↑/↓ follow the conversation's active run; a ticket says
"under review" while a round is pending; the chat orders runs by their latest start and shows
earlier runs while the live transcript is missing (#68).
[[wiki/architecture/desktop-sidebar|The sidebar]]. https://github.com/pitis/blockodile/pull/69

## [2026-12-15 19:40] feature | Disk use by project and ticket

Added `disk` and `disk clean` to the engine and the CLI: [[wiki/architecture/disk-use|Disk use and a safe cleanup]] (#56, https://github.com/pitis/blockodile/pull/67).

## [2026-12-15 21:30] fix | Disk cleanup after review

[[wiki/architecture/disk-use|Disk use]]: worktrees found by every item using them (folder or branch), ownership checked against the clone's repository, `disk.lock` shared with starts, untracked files never hidden, and unknown or partial sizes kept as such (#67).

## [2026-12-15 20:25] config | Codex reviews Blockodile PRs

Blockodile uses Codex `/review` alone. The Claude toolkit remains available in [[wiki/architecture/project-processes|Processes]] for projects that select Claude or Both.

## [2026-12-15 21:00] fix | One chat per pull request: second review fixes

A repository named `pull` keeps its PR's identity; a ticket with several PRs says "A PR is under
review" rather than naming its first; Alt+↑/↓ moves the round picked on the Queue; a done ticket
taken over stays its conversation's active run, its tab in the terminal block (#68).
[[wiki/architecture/desktop-sidebar|The sidebar]]. https://github.com/pitis/blockodile/pull/69

## [2026-12-15 22:10] feature | Sync before merge

Merge in the Changes tab and on the board checks the head and the base branch's current tip at the click, and syncs a stale branch you own before a new click merges it. CLAUDE.md and the processes say the same for this repository. [[wiki/architecture/sync-before-merge|Sync before merge]] (#71, https://github.com/pitis/blockodile/pull/72).

## [2026-12-15 21:30] feature | QA and a human Merge on a ticket's pull request

The Changes tab gets Run QA. The checks come from the default branch's `.blockodile/qa.json` and
run on the PR's head in a disposable checkout, with scratch state. Each result is passed, failed,
unavailable or stale, tied to that head, with its log and evidence kept on this Mac. Merge waits
for required checks and, on a ticket with several PRs, for a pick. Blockodile's own QA:
`test/run.sh` and the window's `cargo test`, now with a GPUI test-harness scenario.
[[wiki/architecture/qa|QA]] (#73, https://github.com/pitis/blockodile/pull/75).

## [2026-12-16 00:57] fix | Reopen during desktop shutdown

Visible launches wait up to one second for acknowledgment and retry the
[[wiki/architecture/desktop|instance lock]] in case the primary has stopped polling.
Hidden launches never request focus. The marker uses at most two bytes (#79).

## [2026-12-16 12:34] feature | Astra queue delivery

See [[wiki/architecture/autopilot-settings|Autopilot settings]] for model selection and single-review delivery.

## [2026-12-16 13:00] feature | Project Workflow (#81)

The [[wiki/architecture/desktop-project-page|Workflow tab]] brings repository worker and delivery settings, review previews, default-branch QA definitions and machine-wide queue controls together. Board drafting and Processes document editing remain separate.

## [2026-12-16 13:15] fix | Workflow review (#81)

The [[wiki/architecture/desktop-project-page|Workflow tab]] refuses to overwrite an unknown inherited repository list. Keyboard users can move through enabled controls and activate the focused choice in each section.

## [2026-12-17 01:11] feature | Continuous Codex sessions and project worktrees

The [[wiki/architecture/desktop-project-page|Workflow tab]] lets each project choose a Codex helper. Implementation and repairs share one session. New [[wiki/architecture/disk-use|worktrees]] live in the project folder, and older shared trees remain discoverable.

## [2026-12-17 01:48] fix | Worktree access and bounded corrections (#90)

Claude receives access to the selected external worktree directories on launch and resume. The [[wiki/architecture/desktop-run-page|run page]] discovers managed clones when repositories are unrestricted. Codex can request changed files separately when a correction exceeds the source view.

## [2026-12-17 02:38] feature | Native Codex ticket worktrees

Codex searches and edits the ticket worktree directly. The [[wiki/architecture/autopilot-settings|worker]] checks policy before launch and validates the diff before review. Source size, caching and turn settings have been retired.

## [2026-12-17 03:01] fix | Isolate ticket checks

The [[wiki/architecture/autopilot-settings|ticket worker]] now isolates project commands, checks ignored files and nested build paths, accepts bracket routes and times policy checks against the ticket deadline.

## [2026-12-17 03:38] feature | Run Blockodile in Herdr

The [[wiki/architecture/herdr-console|Herdr console]] opens Board, Queue and Reviews on the existing engine and shares the window's QA and merge gates. The terminal installation needs no app bundle.

## [2026-12-17 04:00] fix | Herdr review safeguards

The [[wiki/architecture/herdr-console|Herdr console]] verifies PR authorization and ready results, scopes workspaces to the selected settings and disambiguates review files.

## [2026-12-18 22:00] fix | Check curl's local URL and upload patterns

The [[wiki/architecture/cli|hook]] checks quoted curl file URLs and uploads against protected paths and recognizes explicit glob disabling (#32).

## [2026-12-19 02:30] plan | One agent configuration for every agent

A proposed plan for `blockodile sync`: one copy of a repository's instructions and skills, linked into the place each agent reads (`docs/superpowers/plans/2026-12-19-agent-config-sync.md`). `AGENTS.md` is now a link to `CLAUDE.md` instead of an `@CLAUDE.md` import, which only Claude Code expands. The [[wiki/architecture/cli|CLI]] imports the linked instructions once. The sync command remains proposed.

## [2026-12-19 03:16] chore | Check Blockodile's own readiness

The [[wiki/architecture/readiness|readiness]] integration test checks Level 4 and the saved report. Added macOS CI, core coverage, Rust formatting and a toolchain pin, contributor templates, ownership, Dependabot and a TypeScript dev container.
The guard fixture in `test/run.sh` now copies just the installed engine files so local worktrees and dependencies stay out of the temporary directory.

## [2026-12-19 03:41] feat | Remove clean managed worktrees after merge

The engine's PR checks now revisit [[wiki/architecture/disk-use|managed worktrees]] after merge. The code host confirms the PR head, and the engine checks for local work and active runs under the cleanup lock before removal.

## [2026-12-19 03:57] fix | Move linked GitHub issues after merge

[[wiki/decisions/2026-11-11-merged-moves-ticket|Merge sync]] reads GitHub closing links even when PR titles have no issue key. Verified #32 and #78 as Done through the installed engine's board command.

## [2026-12-19 04:36] feature | Run Board, Queue and Reviews in Herdr

[[wiki/architecture/herdr-console|Herdr]] replaces the standalone window. The CLI installs
the headless PR helper and registers the [[wiki/architecture/extension|Chrome host]].

## [2026-12-19 04:43] fix | Isolate CLI timing tests in CI

The [[wiki/architecture/cli|CLI]] tests use one Vitest worker in CI. The wrapper fixture checks
library search paths without injecting an absent library into the system shell.

## [2026-12-19 05:54] fix | Verify merged worktrees across hosts

[[wiki/architecture/disk-use|Merged worktree cleanup]] checks GitLab subgroup paths and
Bitbucket object prefixes and delays repeated lookups when it has to keep a checkout.

## [2026-12-20 03:50] feature | Restore project tools in Herdr

The [[wiki/architecture/herdr-console|native tab]] includes Readiness, a searchable Wiki and Settings.

## [2026-12-20 12:26] maintenance | Refresh workspace, terminal helper and CI dependencies

Combine Dependabot #98–104. Keep saved QA fingerprints compatible with sha2 0.11 and synchronize the automation resume test with the fake worker.

## [2026-12-20 13:29] maintenance | Run independent test suites in parallel

The engine tests use isolated state per suite. Run one with `test/run.sh reviews`, list them with `test/run.sh --list`, or set `TEST_JOBS=1` for serial execution. CI checks the engine, workspace and Rust helper independently.

The commit and push hooks reuse successful workspace tests for matching Turbo inputs, runtime and CI mode. Use `pnpm test` to force a fresh run.

## [2026-12-21 01:42] change | Review latency (#108)

Configured reviews in `autopilot.sh` share a diff and run independent Codex and Claude passes concurrently. Each provider verifies its own candidates before a combined answer can proceed. Herdr Reviews shows the stage and per-provider elapsed time for matching revisions. See `test/run.sh reviews` and `test/herdr-reviews.mjs`.

The installed reviewers posted on #109 after 5m08s. The follow-up clears stale review progress on restart and stops before submitting a fetched diff matching the secret scanner. A resumed Claude session reports cumulative cost, so the final result counts it once.

## [2026-12-21 13:27] change | Check command arguments in the hook (#27)

The [[wiki/architecture/cli|CLI]] checks watch operands and command strings in fish, csh, tcsh, su and script. Regression and compatibility cases are in `apps/cli/src/evaluate.test.ts`.

## [2026-12-21 13:53] change | Command argument review (#110)

The [[wiki/architecture/cli|CLI]] checks macOS script commands after the log file, handles attached command flags and distinguishes fish options from script files and piped data. Updated the older hook limits in [[wiki/architecture/hook-bracket-classes|bracket classes]].

## [2026-12-21 14:39] change | Remove a local ticket (#5)

[[wiki/architecture/herdr-console|Herdr]] previews [[wiki/architecture/disk-use|worktree cleanup]] before removing a ticket from Queue and Chrome. Removed runs stay hidden on refresh. The owner chose separate entries for new reviews and mentions.

## [2026-12-21 14:56] change | Ticket removal review (#111)

[[wiki/architecture/disk-use|Removal]] keeps worktrees when a busy worker edits during confirmation. It waits for concurrent writers before stopping work, continues the queue afterward, keeps unverified repositories and preserves merged PR counts.

## [2026-12-21 20:48] change | Follow tickets through review and merge (#55)

[[wiki/architecture/herdr-console|Herdr]] links failed Board cards to their exact runs and shows review and verification evidence. Paused sync recovers stale GitHub Projects cards after external merges.

## [2026-12-21 21:25] change | Ticket workflow review (#112)

[[wiki/architecture/herdr-console|Herdr]] refreshes evidence on return and scopes pending writes by project. Inactive cards release stale lookups. A linked PR closed without merging keeps a visible warning when another PR merges.

## [2026-12-21 22:18] change | Choose providers by operation (#59)

[[wiki/architecture/herdr-console|Herdr]] and the CLI show provider choices, models and availability. Fake CLIs exercise a Codex ticket handoff, paired PR review and a Claude fix.

## [2026-12-21 22:30] fix | Isolate provider test executables (#113)

The [[wiki/architecture/herdr-console|provider fixture]] marks only its two fake CLIs executable. The Bash, jq and Python links keep the runner’s permissions.

## [2026-12-21 23:06] fix | Provider review compatibility (#113)

[[wiki/architecture/herdr-console|Herdr]] explains the GitHub requirement for Codex reviews. Public mentions keep authenticated Claude tools. Missing refs inherit defaults, mismatched origins stop runs and Codex automations ignore Claude model overrides.

## [2026-12-22 03:43] fix | Provider review settings and diagnostics (#113)

[[wiki/architecture/herdr-console|Provider settings]] follow the engine settings path. Non-GitHub reviews retain verified project rules with Claude. Doctor checks for Claude when public mentions are on.

## [2026-12-22 03:37] change | Preview cleanup and recover abandoned sessions (#57)

[[wiki/architecture/disk-use|Cleanup]] defaults to preview per project. Herdr explains kept worktrees and links stopped workers and disconnected takeovers back to Queue.

## [2026-12-22 03:54] fix | Cleanup preview review (#114)

[[wiki/architecture/disk-use|Cleanup]] shows a reason for unreadable checkout revisions. A disconnected takeover takes precedence over an earlier worker failure.

## [2026-12-22 04:12] change | Estimate build space and reuse Cargo dependencies (#58)

[[wiki/architecture/disk-use|Build space]] covers manual starts and QA, the APFS cache boundary and a two-worktree disk measurement.

## [2026-12-22 04:19] fix | Bound Cargo snapshots and exclude unrelated files (#115)

[[wiki/architecture/disk-use|Build space]] records dependency selection, replacement and the fallback when Python is missing.

## [2026-12-22 04:41] update | Review recovery and timing (#108)

[[wiki/architecture/auto-review|Project reviews]] retain verified readers across retries, time dispatch and publication, and reconcile interrupted GitHub summary writes. Herdr shows timing and offers Retry review on failed findings runs.

## [2026-12-22 04:51] fix | Preserve retry scope and reconcile uncertain summary edits (#116)

Retry review requeues the failed item in place. Only a new review resets fix rounds. A pending summary is reconciled even when the desired content matches the last confirmed checksum.

## [2026-12-22 05:20] update | Recover interrupted sessions in Herdr (#64)

[[wiki/architecture/herdr-console|Herdr]] reconciles saved sessions on launch. Interrupted steps retain their logs and edits. Recovery checks the PR and worktree again before a targeted retry or interactive session, leaving unrelated queued work alone.

## [2026-12-22 05:30] fix | Recheck edits and preserve the original worker tab (#117)

Session recovery uses the ticket key when a GitHub item has no repository field. A changed publication worktree requires inspection. A replacement tab with the same label cannot claim an existing attachment. An interrupted interactive session remains resumable after its process disappears.

## [2026-12-22 13:30] fix | Regressions found reviewing #105–#116 (#118)

[[wiki/architecture/herdr-console|Herdr]] stays usable while a settings change waits for approval. Tickets settle through PRs in any configured project or a replacement PR, and a reopened ticket is no longer closed by its old merge. [[wiki/architecture/auto-review|Reviews]] work incrementally with the Claude toolkit alone, retry a refused verdict, refuse drafts up front and keep saved work after their own summary comment. Fixing and Wiki stay in Claude. The redaction test runs again when `autopilot.sh` changes, and the CLI tests, which score the whole repository, are no longer cached.

## [2026-12-22 14:10] fix | Offer Retry for every interrupted run and keep the reader's place (#117)

An interrupted run that needs inspection, or whose session no longer opens, can be retried from [[wiki/architecture/herdr-console|Queue]] after a confirmation. A verified patch committed just before a crash resumes its publication. Background checks no longer reset Reviews, and the Board tab no longer returns to Reviews.

## [2026-12-22 16:05] feature | Say why a provider stopped and switch one step (#65)

[[wiki/architecture/herdr-console|Queue]] tells a usage limit, a lost sign-in, an outage, a missing CLI and a timeout from a failed task, with the reset time when known. A failed step can be retried with the other provider, or continued in Claude's session once it changed something. A reviewer the repository requires is never replaced. Switching without a click needs `providerFallback` in both this Mac's settings and the project.

## [2026-12-22 17:30] feature | Show and enforce what a project requires before a merge (#61)

A project can require a finished review, screenshots and Wiki updates beside its required tests. Reviews and ticket details show each one with its reason and what to do, and Merge waits for them on the exact commit. [[wiki/architecture/merge-requirements|What a merge requires]] has the rules and the boundary with GitHub's branch protection.

## [2026-12-23 12:55] fix | An open Blockodile tab no longer uses up GitHub's hourly limit

An open tab reads the project board twice a minute, which used about 400 of GitHub's 5000 points an hour each minute, so the limit was gone in about 12 minutes. The GitHub provider now asks only for the fields it uses, at 4 points a read ([[wiki/architecture/herdr-console|Herdr console]]).

## [2026-12-23 19:20] fix | Codex tickets start in projects where AGENTS.md is a link

In a Codex ticket's worktree every link was blocked, and Codex applies that to the file behind the link. With `AGENTS.md` linked to `CLAUDE.md`, the worker could read neither, and Codex 0.180 stops at startup. A link to an ordinary tracked file now follows that file's own rule. A link that leaves the project, or leads to a folder or a sensitive file, stays blocked, and a ticket still can't change a link.

## [2026-12-24 04:30] fix | Codex tickets on this repository start, and finish their checks

#122 was not enough for #60. A ticket's worktree sits in the project's `.blockodile/worktrees`, and its own `.git` is blocked for the worker, so Codex looked further up for the project root and stopped at the main checkout's `AGENTS.md`, which it may not read. Codex no longer looks above the worktree for project instructions ([[wiki/architecture/autopilot-settings|Codex ticket delivery]]).

This repository's own checks could not pass in the ticket sandbox either. Node aborted at startup because its output was the ticket's log, which the sandbox can't see: it now gets a pipe. `mktemp` and the website build stay inside the sandbox. The few tests that need other processes or Git's data skip themselves there, and the draft PR lists them. Each run also left its time limit's `sleep` behind there, and `make -j` waited half an hour for those: the timer now ends its own. Two failures were real bugs: a line that isn't JSON in a review's log made its cost 0, and a clean Codex exit could now and then become "exited 1", because macOS refuses to signal a process group that has already ended.

## [2026-12-25 09:00] feature | Preview project setup in Herdr Settings

Select missing [[wiki/architecture/project-processes|project files]] from local evidence and propose them together in one draft PR (#60).

## [2026-12-25 05:04] feature | Show the Herdr queue on one timeline

The [[wiki/architecture/herdr-console|Herdr Queue]] shows the last three finished runs above Now and queued work under Next. Expand earlier runs or search the entire queue from the Autopilot row (#127).

## [2026-12-25 06:10] fix | A busy Mac no longer costs a finished ticket its pull request

#127 was built and reviewed, then failed: one of the CLI's speed tests took 1,650 ms of its 1,500 ms while the engine, Herdr and workspace checks ran together. A ticket now runs failed checks once more on the same patch, and its draft PR says so ([[wiki/architecture/autopilot-settings|Codex ticket delivery]]). The two speed tests with that limit retry before they fail.

## [2026-12-26 02:00] config | Run Codex and both Claude reviews from Review now

This repository's [[wiki/architecture/project-processes|review settings]] list PR Review Toolkit and Ponytail as Claude skills alongside Codex `/review` (#126).

## [2026-12-26 02:30] fix | A held run leaves the queue when its ticket is already closed

#55 and #59 were finished by other PRs, but their cards still said "paused", with Resume, and "handoff". The closed-ticket check ran only with Autopilot on, and never looked at a handoff, blocked or failed run. It now runs with the merge check each minute in Herdr ([[wiki/architecture/herdr-console|Herdr console]], #131).

## [2026-12-26 04:20] feature | Installing what you merged asks nothing

`blockodile update` downloads GitHub's `main`, builds it with the version already trusted, installs it and trusts the result. Branches, hand edits and changes by a run still wait, and the Queue now names the files beside an Approve button ([[wiki/decisions/2026-12-26-update-from-main|Installing what you merged asks nothing]], #128).

## [2026-12-26 05:20] fix | Tickets start again with both reviewers selected

Since #132 set this repository's reviews to both, every ticket failed at Start with "Publishing needs enabled Codex review on main" (#66 was the first). Both includes Codex, which reviews the patch before it is published; Review now on the pull request still runs all three ([[wiki/architecture/project-processes|review settings]]).

## [2026-12-26 06:50] fix | A ticket's checks pass again with the update tests in them

#1 was built and reviewed, then failed its project checks twice on the tests of `blockodile update` (#134), not on its own code. The ticket sandbox kept temporary files inside its private home, which holds a `.cargo` folder, and an update refuses to build under one. Temporary files now have a folder of their own beside that home. A change to the tests or the sandbox needs a full `make check` run through `hooks/ticket-check.py`, as a ticket runs it: `make check` alone doesn't show this.

## [2026-12-26 07:00] feature | Manage the Blockodile skill per provider (#1)

[[wiki/architecture/herdr-console|Herdr Settings]] previews each destination and manages the Claude and Codex skills separately from review choices.

## [2026-12-26 12:00] feature | Choose the engine session on this Mac

Herdr can defer a [[wiki/architecture/autopilot-settings|guarded session change]] until all projects are idle and verify the approved name after restart (#2).

## [2026-12-26 21:10] fix | Only a session change waits for runs to finish

Approving another setting during a run works again, and removing the saved session waits like changing it. The approved list holds the session on a line of its own ([[wiki/architecture/autopilot-settings|engine session]], #2).

## [2026-12-27 00:55] fix | Keep Queue times visible during refresh

The [[wiki/architecture/herdr-console|Herdr Queue]] prepares local times before showing new data. A regression test redraws the timeline during that calculation (#139).

## [2026-12-27 03:20] fix | A started ticket ends in a pull request

8 of 22 ticket runs on the owner's Mac had ended with no pull request. The worker never saw a failed test, and leftover findings threw the work away. Both now lead to a pull request. The Board only adds to the Queue, and Start is there, with no Confirm ([[wiki/architecture/herdr-console|Herdr console]], #128).

## [2026-12-27 12:00] feat | Wiki freshness and proposed pages in Reviews

[[wiki/architecture/herdr-console|Herdr]] shows changes to a page’s sources since generation and groups proposed Wiki diffs for review before merge (#63).

## [2026-12-27 04:45] fix | A ticket's checks no longer start Xcode for every git call

#63 failed twice on a test that passes outside the ticket sandbox: its code gives git 3 seconds, and each `/usr/bin/git` in the sandbox started `xcodebuild` first. That test took 149 s there and now takes 1 s ([[wiki/architecture/autopilot-settings|engine settings]]).

## [2026-12-27 04:15] chore | GitHub runs no checks

The owner had both workflows removed: GitHub's macOS machines were often never free, so pull requests waited 20 minutes and ended red with nothing run. `make check` before a push is the gate. The Gitleaks scan and core's coverage minimum went with them ([[wiki/architecture/readiness|readiness]]).

## [2026-12-27 06:20] fix | Show long Board columns with local tickets

The [[wiki/architecture/herdr-console|Herdr Board]] handles right-clicks on the virtual list so tickets with local runs can render. The regression test covers 43 Done cards and both clicks on the last card (#140).

## [2026-12-27 06:55] fix | Remove a failed ticket from its card, and a watchdog test that failed on a busy Mac

A failed ticket's card in the [[wiki/architecture/herdr-console|Herdr Queue]] shows **Remove** next to **Retry**. Before, it took a click on the card or a right-click to find it. The hook's watchdog test allowed 3.6 s in all, and a busy Mac took 3.7 s: ticket #140 ran all its checks twice and then failed to push. It now allows 10 s, when the agents stop waiting for the hook and let the call through.

## [2026-12-27 06:57] feature | Run tickets from registered project checkouts

The engine uses a unique project checkout for Git and new [[wiki/architecture/disk-use|worktrees]]. Doctor identifies repositories still using the fallback workspace (#123).

## [2026-12-27 08:00] feature | Check ticket acceptance points after review

[[wiki/architecture/qa|On-screen QA]] follows the reviewed commit through Queue and merge. The engine and terminal suites are optional (#149).

## [2026-12-27 09:00] feature | Ask the project Wiki

[[wiki/architecture/herdr-console|Herdr]] answers read-only questions with links to the selected commit and documented PRs (#62).

## [2026-12-27 09:00] feature | Return stopped tickets to their ready column

The [[wiki/architecture/herdr-console|Queue]] retries board updates after failed, cancelled and removed runs and previews the destination before removal (#150).

## [2026-12-27 14:10] feature | Sync a PR from Reviews

Your own PR behind its base or in conflict shows Sync in Reviews. A sync that only brought the base in isn't reviewed again ([[wiki/architecture/sync-before-merge|sync before merge]]).

## [2026-12-27 14:35] fix | Wiki questions find Claude's login

Ask Wiki in [[wiki/architecture/herdr-console|Herdr]] passes `USER` to the Chat provider. Without it Claude can't read its login from the keychain.

## [2026-12-27 14:50] fix | Text from others never loads a picture

Ticket text, Wiki pages and Wiki answers in [[wiki/architecture/herdr-console|Herdr]] share one filter. A backslash in the text could undo the old one.

## [2026-12-27 16:00] feature | The hook in Rust, compared with the TypeScript one

`apps/cli/rust` answers `blockodile hook` in 4 ms instead of 77 ms. Nothing installs it yet
([[wiki/architecture/cli-rust|the Rust version]], #85).

## [2026-12-27 17:30] feature | The whole CLI in Rust, no Node in an install

Every command is in `apps/cli/rust` and `apply` installs that one program; the TypeScript CLI, the settings
script and the policy half of `packages/core` are gone ([[wiki/architecture/cli-rust|why the CLI is Rust]], #85, #160).

## [2026-12-28 03:30] feature | The website shows the Herdr tab, the CLI and Chrome, and how to install

The film follows one ticket through Herdr instead of the retired window, a section shows the three ways in, and
Install has the README's commands to copy ([[wiki/architecture/website|Website]]).

## [2026-12-31 21:40] feature | Runs can go without a plugin, and a replay shows whether one helps

`OFF_PLUGINS` turns Claude Code plugins off in runs only. `evals/replay` redoes merged tickets with and without one
([[wiki/architecture/plugin-replay|the replay]]). Not run on real tickets yet.
