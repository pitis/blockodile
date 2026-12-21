---
type: architecture
project: blockodile
tags: [herdr, cli, autopilot]
created: 2026-12-17
updated: 2026-12-21
sources: [Makefile, apps/cli/src/commands/herdr.ts, apps/cli/src/commands/apply.ts, autopilot.sh, hooks/remove-ticket.sh, hooks/herdr-console.sh, apps/terminal-pr/src/terminal_pr.rs, integrations/herdr-app/blockodile/main.js, test/herdr-console.sh]
---

# Herdr console

`make terminal` installs the [[wiki/architecture/cli|CLI]], engine and shared Rust executable.
`make herdr-app` also copies the native mod to `~/.config/herdr-app/mods/blockodile`.
Open Blockodile Queue from Search or run. The project comes from the space's Git origin.
Remove opens the [[wiki/architecture/disk-use|local removal preview]] from Queue, Board details,
a ticket right-click, or `remove @1` in the terminal. The confirmation distinguishes closing a
takeover from deleting files. Tracker tickets and PRs stay on their respective pages.
Readiness opens the saved report and offers a fresh check. Wiki browses the checkout’s
configured wiki pages (default `.blockodile/wiki`) and links to AutoWiki in Readiness. Settings edits model choices,
repository review providers, local instructions and QA checks. Local changes still require guard approval.
Board, Queue and Reviews share the CLI and state. Native PR actions supply both the head
and base revisions shown to the user. The helper rechecks them before acting.

`blockodile herdr` asks the engine to create Board, Queue and Reviews in a workspace named
Blockodile in its own session. The saved workspace ID and label must match. Existing tabs
are reused and only new panes receive commands. Agent runs stay in Autopilot.

Board reads the configured tracker. Queue and Reviews poll the engine's JSON while idle.
Row shortcuts resolve against the displayed page. Settings open the same guarded files in
the user's editor. Approval still uses the engine's macOS dialog.

The headless PR entry point checks the configured clone's origin and the GitHub head.
It calls [[wiki/architecture/qa|QA]] and the same [[wiki/architecture/sync-before-merge|merge preflight]]
for both clients. A behind branch needs a separate sync command and a fresh human confirmation.

Tabs inherit the resolved config, settings and state paths. Workspace reuse is scoped to
those paths and the Herdr session. The report command uses the engine's findings key and
checks the stored PR URL. For hyphenated names the owner and repository are joined with
`+`. A matching legacy report stays readable.

Ready, QA and merge use the owner's installed helper and standard configuration paths.
The helper asks the installed engine to resolve the allowed clone and state, checks again
during confirmation and requires macOS approval. Ready rereads the PR after the change.
