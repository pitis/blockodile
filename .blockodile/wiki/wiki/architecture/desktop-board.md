---
type: architecture
project: blockodile
tags: [desktop, board, herdr, git]
created: 2026-11-01
updated: 2026-12-15
sources:
  [
    apps/desktop/src/board.rs,
    apps/desktop/src/board_view.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/src/terminal.rs,
    https://blockodile.dev/docs/keyboard/shortcuts,
    https://github.com/pitis/blockodile/pull/72,
  ]
---

# The task board

blockodile.dev's "kanban of agent tasks". The docs describe it only through its rows on
/docs/keyboard/shortcuts; everything else here is ours.

## What it shows

mod+shift+b (`board.open`, the docs' id and chord) opens it in place of the sidebar and the blocks.
Its cards are the tasks you write and every sidebar session with an agent, in four columns
(`board::columns`):

- **Todo**: a task not started, in tasks.json's order.
- **In progress**: its agent `working` or `blocked`.
- **Review**: its agent stopped (`idle`, `done`, or not seen yet), or a started task whose session
  closed.
- **Done**: marked with mod+shift+d (pressed again: back to Review); a task's mark is its id, a
  session's its pane id. After each herdr read `board::seen` takes a card out of Done when its
  agent works again (the docs). Marking a working session is refused: it
  would leave at once.

A plain shell (no agent) is no card. The Team board (the tracker's,
[[wiki/architecture/desktop-ticket-board|the ticket board]]) gave up the docs' chord and is the chat
block's Board tab, and ⌘K's row.

## The store

`~/.config/blockodile/tasks.json` (or `BLOCKODILE_TASKS`): `{"version": 1, "tasks": [{id, title,
folder, agent, pane?, tab?, base?, branch?, worktree?, pr?, closed?}], "done": [task ids, or a
session's pane id]}`. A file of its own, as
launchers.json is. Every change reads the file again and changes it by task id
(`change_tasks`), so a hand edit made while the board is open is kept. A broken file is said,
never moved, and never saved over.

## What the keys do

The owner's choice (2026-11-01): each task gets **its own git worktree and branch, and the window
opens and merges the PR itself**.

- **New board task** (mod+shift+t): a one-line form in the selected session's project; Tab picks
  the launcher (Settings → Agents); ↵ adds, mod+enter adds and starts (the docs).
- **Start** (mod+enter): `board::make_worktree` makes branch `task/<slug>` from what the repository
  has checked out, in `<repo>.tasks/<slug>` beside it (inside, it would show in the repo's own
  status), each name the first free one. Then a herdr tab in the project's workspace with `--cwd`
  the worktree and `--env BLOCKODILE_TASK=<title>`, and `pane run` types `<launcher command>
  "$BLOCKODILE_TASK"` (`-i` for Gemini CLI, which runs a bare prompt once and exits). The task
  travels in the environment so no shell quotes it: tried on a scratch herdr 0.9.5 session, quotes,
  `$HOME` and a leading `--` arrived as written. A launcher not the defaults' asks twice, as in ⌘K.
- **Open PR** (mod+shift+p): the PR the branch already has (`gh pr view`: the agent may have
  opened it), else `git push -u origin HEAD` and `gh pr create --fill --base <the branch it was cut
  from>`, so it carries nothing unmerged from elsewhere (a review's ruling). Once known, it
  opens in the browser. Only an `https://` link is kept, opened or merged (`board::pr_url`:
  anything can write tasks.json, and `open` runs a `file://` app).
- **Merge** (mod+shift+m, asked twice, from ⌘K too, so the PR's link shows): the Changes tab's own
  check and merge (`pr::merge_fresh`, #71: [[wiki/architecture/sync-before-merge|Sync before
  merge]]), `gh pr merge <method> --match-head-commit=<head> -- <link>` with the first method the
  repository allows (merge commit, squash, rebase; `gh repo view --json`), then the card goes to
  Done. Behind its base, it isn't merged: a sync starts and the card stays.
- **Send feedback** (mod+shift+enter): typing on a session's card writes it; it goes on herdr's
  socket as `agent.prompt {target: pane, text}` (a JSON string: herdr's CLI parses no `=` forms and
  would read a leading `--` as an option). Herdr refuses it unless the agent is in front. The field
  empties at once (a second press sends nothing twice) and gets the text back on a failure.
- **Open the card's session** (mod+o): its terminal over the board; mod+o again closes it, Escape
  stays the agent's (the docs). A layout with no terminal block says so. **Full view** (mod+shift+o): back to the terminal layout on it.
- **Delete the card** (unbound: ⌘K, or Delete on the picked card's line, the docs' Review screen;
  asked twice): a task's session is closed, its worktree removed and the task forgotten. If git
  refuses (changes in the worktree; no `--force`), the task stays, its session closed, and the
  footer says where. Its branch stays. A session not a task's is closed.
- A start, PR or merge in flight blocks the task's other keys, also after the board closed and
  opened again (`task_busy` is the window's). mod+o's session closes when it goes or another is
  selected; mod+shift+t closes it (the form takes the keys).

## Traps

- **Herdr hands a closed session's ids out again** (after a restart, and a new session starts over).
  A task keeps its pane *and* tab, and `seen` marks it `closed` the first read its session is
  missing, so a later session with the same ids is never taken for it (Delete would close a
  stranger's agent). A session's Done mark goes with its session. Reads begin counting only after
  a start lands (`tasks_from`): a read in flight from before would close the new task at once.
- **The docs mark most board chords "only while the board is open, so the shell keeps Ctrl+O
  elsewhere"**: with mod = Both, mod+o is also Ctrl+O. `Key::board_only` marks them, and a focused
  terminal treats them as unbound while `board::is_open()` is false (`terminal::window_key`).
- **Web views are native and drawn over the window**: the board doesn't draw the blocks, so render
  hides every web view while it is open.
- **Herdr's CLI takes `--opt value`, not `--opt=value`** ("unknown option: --cwd=/tmp", herdr 0.9.5).
- Selecting a session for the first time (mod+o, mod+shift+o) builds its grid from the start
  layout, as a sidebar click does.

Tested: `board.rs` (columns, awake, arrows, names, the store, `make_worktree` on a temp repository,
merge method), the chords (`settings.rs`, `terminal.rs`), the palette rows (`main.rs`). On screen,
`gh pr create`/`merge` and an agent taking its first prompt from `"$BLOCKODILE_TASK"`:
**unverified** (no window opened, no PR made).
