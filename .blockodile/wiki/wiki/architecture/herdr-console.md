---
type: architecture
project: blockodile
tags: [herdr, cli, autopilot]
created: 2026-12-17
updated: 2026-12-17
sources: [Makefile, apps/cli/src/commands/herdr.ts, apps/cli/src/commands/apply.ts, autopilot.sh, hooks/herdr-console.sh, apps/desktop/src/terminal_pr.rs, test/herdr-console.sh]
---

# Herdr console

`make terminal` installs the [[wiki/architecture/cli|CLI]], engine and shared Rust executable.
The PR entry point runs before instance coordination or GPUI initialization. No app bundle,
window or extension has to run. The desktop and terminal share one scheduler and state directory.

`blockodile herdr` asks the engine to create Board, Queue and Reviews in a workspace named
Blockodile in its own session. The saved workspace ID and label must match. Existing tabs
are reused and only new panes receive commands. Agent runs stay in Autopilot.

Board reads the configured tracker. Queue and Reviews poll the engine's JSON while idle.
Row shortcuts resolve against the displayed page. Settings open the same guarded files in
the user's editor. Approval still uses the engine's macOS dialog.

The headless PR entry point checks the configured clone's origin and the GitHub head.
It calls [[wiki/architecture/qa|QA]] and the same [[wiki/architecture/sync-before-merge|merge preflight]]
as the window. A behind branch needs a separate sync command and a fresh human confirmation.

Tabs inherit the resolved config, settings and state paths. Workspace reuse is scoped to
those paths and the Herdr session. The report command uses the engine's findings key and
checks the stored PR URL. For hyphenated names the owner and repository are joined with
`+`. A matching legacy report stays readable.

Ready, QA and merge use the owner's installed helper and standard configuration paths.
The helper asks the installed engine to resolve the allowed clone and state, checks again
during confirmation and requires macOS approval. Ready rereads the PR after the change.
