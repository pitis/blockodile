---
type: decision
project: blockodile
tags: [desktop, redesign, tickets, sidebar, queue, settings, review]
created: 2026-11-11
updated: 2026-12-03
sources:
  [
    apps/desktop/src/main.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/ticket_board.rs,
    apps/desktop/src/project_page.rs,
  ]
---

# The window is built around the ticket (2026-11-11)

**Status:** built, one card at a time, in the list's order.

The owner, on the window: "at the moment it brings me no joy to use it and to be honest is
cumbersome". What they want it to be: "a spec driven agentic IDE, where we have a connection to the
tickets, which can be the specs, where we should also be able to review PRs", able "to continue
conversations if something is blocking in them". Where they give up: "if something happened or the AI
wanted more clarifications". Their screenshot showed it: with a ticket picked, the Board said "Pick
a session in a project to see its tickets" over four empty columns.

## Why it felt that way

The window grew from three sources, each with its own lists: blockodile.dev's docs (a terminal
manager), ThinkRail (an agentic IDE) and Autopilot's menu bar panel (a queue runner). A ticket's text
was in the Board's details, its conversation in Chat, its worktree on the run's page, its PR in the
menu bar panel, and its review in another list.

## What was decided

Shown as a clickable mockup with the owner's real perch and Hush tickets (theirs to keep, not in the
repo); the owner, in that session's chat: "way better, holy shit", then "please build everything and
let me see the final version". The owner's other words here are from the same chat; the cards carry
them. The ticket is the unit of work:

1. Tickets sit under their project in the sidebar ([[wiki/architecture/desktop-sidebar|the sidebar]]).
2. A new session opens on its project's board ([[wiki/architecture/desktop-project-page|a project's page]]).
3. A run that asks a question is answered from its page ([[wiki/architecture/desktop-run-page|the reply box]]).
4. A ticket shows its spec and where it stands ([[wiki/architecture/desktop-dock|its spec]], [[wiki/architecture/desktop-run-page|the step line]], [[wiki/architecture/desktop-title-bar|its chips]]).
5. One Queue page for every task, in every project ([[wiki/architecture/desktop-queue|the Queue page]]).
6. Right-click menus: remove a ticket, copy and open rows, board cards ([[wiki/architecture/desktop-menus|the menus]]).
7. Settings: a list on the left, grouped by what a setting applies to ([[wiki/architecture/desktop-settings|Settings]]).
8. Autopilot's settings as Tracker, Runs, Reviews and Safety ([[wiki/architecture/desktop-settings|Settings]]).
9. A Settings page per project ([[wiki/architecture/desktop-settings|Settings]]).
10. A pull request opens in the window ([[wiki/architecture/desktop-changes|the Changes tab]]).
11. Review findings on the diff's lines.
12. What the rules stopped shows in the conversation (not the owner's ask: droppable).

The owner's own words chose three of them: "the board should be the first tab in any new session"
(taken back 2026-12-07, "you already have a board button in the project": [[wiki/architecture/desktop-layouts|layouts]], Tabs),
"a real queue of all the tasks", and Settings being "very hard to navigate and understand if they are
only for the selected project". The rest of the shape was proposed and accepted with the mockup: the
"Autopilot tickets" list goes, the Queue page takes the title bar's Autopilot switch and Start copied
ticket, and Autopilot, Herdr, Launchers and Connections get plain names in Settings.

## Open for the owner

- A ticket checked before work, decided 2026-11-12: yes. Every ticket run checks first, and an unclear
  one waits with its questions; the owner answers in the ticket's own text, edited in the Specs panel,
  then Start again; while it waits Autopilot takes the next ticket. The owner also asked for SPEC.md
  files to be editable in the window ("the spec.md should be editable directly in the program").
  [[wiki/architecture/desktop-specs|The Specs panel]].
- Nothing merges without the owner's go. "Build everything and let me see the final version" is why
  the cards were built on top of each other, so one build could show all of them.
