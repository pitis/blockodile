---
type: index
project: blockodile
tags: [index]
created: 2026-10-29
updated: 2026-12-19
sources: []
---

# Index

## Architecture

- [[wiki/architecture/ai-governance|AI governance]]: the policy format, the evaluators, secret types and protected files; the default policy plus this Mac's rules; the decision log; traps.
- [[wiki/architecture/herdr-console|Herdr console]] — Board, Queue and Reviews in the native mod and terminal. Desktop pages below describe the retired app.
- [[wiki/architecture/merge-requirements|What a merge requires]]: a project's required tests, review, screenshots and Wiki updates, their states, and the boundary with GitHub's branch rules (#61).
- [[wiki/architecture/cli|CLI and agent hooks]]: the default policy plus this Mac's rules, how a hook call flows, where files live, per-agent support (Claude Code dogfooded, others docs-only), traps and accepted limits.
- [[wiki/architecture/cli-rust|Why the CLI is Rust]]: what the move from Node changed (#85), how it was compared, how it is tested, traps.
- [[wiki/architecture/hook-bracket-classes|How the hook reads a bracket class]]: the ways zsh, bash, `find` and git take `[…]`, what the hook reads for each, its caps, the 8,000-word comparison, and what it does not read
- [[wiki/architecture/extension|Browser extension]]: the menu bar panel in Chrome, in stock heroui-vue with a lime accent; native messaging to `blockodile`, one message per process; the 1 MiB reply cap; why the host manifest is in Chrome's system folder; the key outside the repo; loading it from Settings; checking it in a real browser.
- [[wiki/architecture/website|Website]]: blockodile.app's one page (a Next.js static export in `apps/web`), where its words come from, and how it's published.
- [[wiki/architecture/desktop|Desktop window]]: the Rust + GPUI window over Autopilot and Herdr, how it drives both, how Autopilot runs in Herdr, the terminal stream, demo, traps.
- [[wiki/architecture/autopilot-settings|Autopilot's settings]]: its own settings in the window's settings.json under "autopilot", guarded by their hash like config.env.
- [[wiki/architecture/autopilot-mod|Autopilot as a Claude Code mod]]: the experiment in `mods/autopilot/`: a pane of your issues, a queue, background runs in worktrees under a guard; opened with `/blockodile` (Claude Code reserves `/autopilot`) and other traps.
- [[wiki/architecture/desktop-sidebar|The sidebar]]: each project with its Board first, then one chat per ticket with the reviews and fix rounds on its pull request (#68), whose runs started, above its sessions (by its folder's repository), what a ticket's row says and needs from you, "Other tickets".
- [[wiki/architecture/desktop-queue|The Queue page]]: every ticket Blockodile holds, in every project, grouped by what it needs from you; the switch, the at-once limits and the copied ticket.
- [[wiki/architecture/desktop-welcome|The welcome guide]]: the first run's page: Herdr installed, Blockodile installed, a project added, Autopilot set up, each ticked or with its button; ⌘K Welcome guide shows it again.
- [[wiki/architecture/desktop-project-page|A project's page]] covers Board, ticket drafting, ▶ Start and Workflow for development, review, QA, draft delivery and machine-wide queue controls.
- [[wiki/architecture/desktop-grid|The window's grid]]: its blocks on a 12×6 grid, keys (split, focus, swap, resize, fullscreen, close), the ⌘K palette, motion.
- [[wiki/architecture/desktop-layouts|The window's layouts]]: layout templates (Terminal only by default, Terminal + shell, Chat + terminal, Chat + shell), a Claude session’s Chat tab and model chip without a repeated LIVE label, the terminal's fold (no shell bar), a grid per session, saved layouts.
- [[wiki/architecture/desktop-terminal|The terminal block]]: Herdr's `terminal session control` stream, keys and ⌘V paste, and what Herdr's stream leaves out.
- [[wiki/architecture/desktop-run-page|A run's page]]: an Autopilot item's page: its actions, why it stopped and what to do, its worktrees and branches, what it did with times.
- [[wiki/architecture/desktop-projects|The window's projects]]: New project, each project's folder (`projects.json`), the projects herdr dropped kept in the sidebar, Show in folder and Copy path.
- [[wiki/architecture/desktop-modules|The window's modules]]: command and web modules (found, added, shown), the web SDK and its guards, the Edit menu.
- [[wiki/architecture/desktop-ticket-board|The ticket board]]: the chat block's Board tab: the selected project's tickets in the tracker's columns, ▶ Start, details, drag to move, for GitHub, Jira and Linear.
- [[wiki/architecture/desktop-board|The task board]]: the docs' kanban of agent tasks: tasks.json, columns by agent status, Start in a worktree and branch of its own, PR and merge from the window, feedback, Done.
- [[wiki/architecture/desktop-chat|The chat block]]: the selected session's Claude Code conversation from its transcript (herdr's `agent_session`), and a line that types into that same agent, or starts one in a plain shell.
- [[wiki/architecture/desktop-dock|The dock: Specs, Files, TODO, Review]]: ThinkRail's rail and right-hand panels; Specs lists the project's `SPEC.md` files or shows the picked ticket (with what its run asked before it started), either edited there (Edit); Files shows the tree, git's marks and diffs; Review sends comments on picked lines to the agent; Rules shows The default, Yours and the hook's latest decisions from `~/.blockodile`; the TODO list sends queued tasks to the session's agent one at a time, kept by herdr's `terminal_id`.
- [[wiki/architecture/desktop-specs|The Specs panel]]: the project's `SPEC.md` files, a picked ticket as its own spec, what its run asked before it started, and editing either in the window (Edit, Save to GitHub or Save file).
- [[wiki/architecture/desktop-title-bar|The title bar's session chips]]: ThinkRail's Project › Workspace › Branch › Remote › PR for the selected session, each a click (or ⌘K row) from its next step: push, pull, publish, fetch, open or create the PR.
- [[wiki/architecture/desktop-menu-bar|The menu bar icon and panel]]: Blockodile's menu bar icon and its panel in the window's style; closing the window keeps it running; the Queue's at-once limits (limits.env), Run now, Done's times and today's cost, and the log; Settings → General can open it at login.
- [[wiki/architecture/my-prs|My PRs, fix rounds, and red CI and conflicts]]: My open PRs per repo in the Reviews tab, Check GitHub; fix rounds on my PRs (fix-pr, Fix, automatic on change requests); rounds on red CI and conflicts of Autopilot's own PRs.
- [[wiki/architecture/project-processes|Project processes]] covers setup, review policy and proposing changes.
- [[wiki/architecture/project-wiki|A project's wiki]]: the autowiki: `wiki <owner/repo>` writes the repository's wiki (index, log, pages by kind with frontmatter, the record of each generation in the index), then updates it incrementally from the recorded commit; every ticket run's PR updates the pages its change touched, and one that didn't is sent back once; the folder is `.blockodile/wiki` or the project's own (`wikiDirByRepo`) (#37).
- [[wiki/architecture/desktop-wiki|The Wiki tab]]: on the project page and in session headers, the wiki's pages as its index orders them, the page drawn, On this page, search, how fresh it is, Write it and Refresh (#37).
- [[wiki/architecture/mentions|@mentions]]: off until switched on; someone's @mention of you on a PR or issue in REPOS becomes a mention item whose run answers on the thread, posts nothing for a cc, or ends BLOCKED (Needs you); the whole thread screened, an outsider in it or a 4th round waits for approval; closing by itself on your own reply (not a run's) or a merged PR.
- [[wiki/architecture/sync-before-merge|Sync before merge]]: the Changes tab's and the board's Merge read the head and the base branch's current tip again at the click; a changed head is refused, a stale owned branch gets a sync round (`autopilot.sh sync`, even with Autopilot paused) and a review of its new head, and merging after is a new click (#71).
- [[wiki/architecture/desktop-changes|The Changes tab]]: a ticket's or a review's pull request read in the window with gh (its line, its files, one file's diff), what a read costs of GitHub's budget, Approve, Request changes and Merge (off with why unless GitHub says it can), and what Review opens.
- [[wiki/architecture/qa|QA on a ticket's pull request]] covers automatic on-screen QA after review, per-commit merge evidence and optional manual suites (#149).
- [[wiki/architecture/auto-review|A PR Autopilot opened is reviewed by itself]]: a ticket's PR gets a two-pass review with no click (again on new commits), findings with a priority, fix rounds on its branch (2 at most), one summary comment kept up to date, which also says when a review didn't finish; `.blockodile/review.md` from the base branch, each project's review skills; the Changes tab's state, outcomes, focus and Edit (#16, first PR)
- [[wiki/architecture/automations|Automations]]: a prompt of yours on a schedule, run as an item of its own kind in the project's clone; the schedule in bash, missed runs made up once, pausing after 5 failures, what a run may write, `blockodile automation` and the window's Automations page.
- [[wiki/architecture/usage|Usage]]: runs, PRs opened and merged, run time and cost per project, from the engine's `usage.jsonl`; `blockodile usage` and the window's Usage page.
- [[wiki/architecture/plugin-replay|Does a plugin help? The replay]]: merged tickets redone with and without a Claude Code plugin, judged by the PR's own tests; by hand, with a spending limit.
- [[wiki/architecture/disk-use|Disk use and a safe cleanup]]: worktrees, ignored build outputs and caches, and run logs by project and ticket, shared files counted once and unknown sizes said; automatic cleanup after a merge and the checks shared with `disk clean`; the APFS clone trap (#56).
- [[wiki/architecture/readiness|Readiness]]: how ready a repository is for an agent: five levels by the 80% rule, nine pillars, 28 criteria read from its files (no model, no network; Level 5 also from this Mac's record of the agent's runs); `blockodile readiness`, the 200 runs it keeps, and the Readiness tab of a project's page.
- [[wiki/architecture/desktop-cost|What a pull request cost]]: its AI usage at API prices from Claude Code's transcripts, Autopilot's runs by their sessions (they record `gitBranch` HEAD), the price table and its sources, and its check against `total_cost_usd`.
- [[wiki/architecture/desktop-settings|Settings]]: its pages in a list on the left, grouped by what a setting applies to, each saying its scope; the keys on the list and in a page; General's Shortcut key, Open at login and Health; Keyboard's search and recording; Autopilot's settings as Tracker, Runs, Reviews and Safety, with chips and switches; a page for each project (its tickets, time limit, review rules and review skills).
- [[wiki/architecture/desktop-menus|Right-click menus]]: a session's, project's, kept project's, ticket's, board card's or block's menu holds ⌘K's own rows for it, in three groups with the removing ones red; a pick runs as a click on that row in ⌘K (risky ones asked first); Remove from list and what brings a ticket back; Remove project on a project with sessions.
- [[wiki/architecture/steering-by-comments|Steering by comments]]: under `talk: comments` a held item of yours gets a note on its ticket or PR, and your next reply there resumes it; flagged items, others' PRs and mentions never get one.

## Decisions

- [[wiki/decisions/2026-11-02-local-rules-and-decision-log|This Mac's rules and the hook's decision log]]: local rules enforced, stricter only, a broken file blocks; the log keeps asks, warns and blocks without text, the last 1,000; the modules library skipped.
- [[wiki/decisions/2026-11-07-run-limit|A run's time limit, and Blockodile building itself]]: 30 minutes by default, a project's own, what happens at the limit, how much a run checks, and what a run on this repo needs.
- [[wiki/decisions/2026-11-07-main-moved|When main moves under a ticket]]: Autopilot merges it and tests again; a ticket a person started stops and asks, with Continue in Needs you.
- [[wiki/decisions/2026-11-07-approval-in-the-window|Autopilot's approval in the window]]: Approve in the window for its changed files and settings, and what it's bound to.
- [[wiki/decisions/2026-11-11-ticket-first-window|The window is built around the ticket]]: why the window felt cumbersome, the twelve cards of the redesign and what is open for the owner.
- [[wiki/decisions/2026-11-11-merged-moves-ticket|A merged PR moves its ticket on]]: to the tracker's merged status, only from start or review, only REPOS' PRs, by the PR (a ticket sent back moves on again), a failure tried again and told once.
- [[wiki/decisions/2026-11-13-blockodile-agent|Blockodile becomes the agent]]: Autopilot's engine under the `blockodile` command, under the default policy plus this Mac's rules; the window an optional viewer; a run starts only where the policy hook is applied.
- [[wiki/decisions/2026-12-02-run-effort-and-turbo-cache|A kind of run's own effort]]: `runEffortByKind` (`fix=high`; `bug` a ticket typed or labelled Bug), checked strictly as it reaches claude's command line; a shared `TURBO_CACHE_DIR` was dropped, since Turbo 2.8+ already shares a clone's cache with its worktrees.
- [[wiki/decisions/2026-12-02-mit-license|Blockodile is MIT-licensed]]: the owner's choice for when the repo goes public, over Apache-2.0 and GPL-3.0.
- [[wiki/decisions/2026-12-06-install-without-sudo|Install without sudo, with an opt-in Lock]]: `blockodile apply` as you, the hook merged into each agent's own settings, runs carrying it in `--settings`; the old root install is the Lock; the limits.
- [[wiki/decisions/2026-12-06-brew-install|brew install]]: a cask in `pitis/homebrew-tap`; the app carries the CLI and the engine, its window takes its PATH from your login shell, Welcome installs with a click; `make release` by hand. Unsigned, nothing published yet, and Install fails with Homebrew's own Node (open, the owner's call).
- [[wiki/decisions/2026-12-14-own-text-and-install-approval|Your own ticket text, and an install you run]]: your own description and comments on a ticket (nobody else edited them) aren't screened, as your PR comments; `blockodile apply` in a terminal asks to trust the guard files it changed right then, in the approval dialog (#28).
- [[wiki/decisions/2026-12-15-project-wiki-in-repo|A project's wiki lives in its repository]]: an autowiki, markdown committed with the code in the project's wiki folder (`docs/wiki`, or its own in `wikiDirByRepo`; this repository's `.blockodile/wiki`), so a PR's wiki change is in its own diff; every PR adds a log line, pages change only with how the system works (#37).
- [[wiki/decisions/2026-12-26-update-from-main|Installing what you merged asks nothing]]: `blockodile update` builds `main` from GitHub with the version already trusted; branches, hand edits and runs still wait.
- [[wiki/decisions/2026-12-09-tracker-per-project|A tracker per project]]: each project's tickets from its own GitHub, Jira project, Linear team or none (`trackerByRepo`), else the Mac's; Jira without a token through Claude Code's own Atlassian connection; each Board shows only its project's; New project asks (#6).

## Artifacts

- [[artifacts|Published artifacts]]
