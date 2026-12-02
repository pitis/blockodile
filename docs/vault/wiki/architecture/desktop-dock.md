---
type: architecture
project: blockodile
tags: [desktop, dock, queue, herdr]
created: 2026-11-02
updated: 2026-12-03
sources:
  [
    apps/desktop/src/dock.rs,
    apps/desktop/src/queue.rs,
    apps/desktop/src/specs.rs,
    apps/desktop/src/spec_edit.rs,
    apps/desktop/src/files.rs,
    apps/desktop/src/files_view.rs,
    apps/desktop/src/review.rs,
    apps/desktop/src/ticket_spec.rs,
    apps/desktop/src/review_view.rs,
    apps/desktop/src/rules.rs,
    apps/desktop/src/rules_view.rs,
    apps/desktop/src/settings.rs,
    apps/desktop/assets/icons/LICENSE,
  ]
---

# The dock and the TODO queue

ThinkRail's right-hand side, at the owner's request (screenshot, 2026-11-02): **a rail of icons at
the window's right edge opens panels in a column beside the blocks.** It isn't in blockodile.dev's
docs. Its panels are Specs, Files, the TODO list and Review, each an icon
and a panel (`dock::Panel`, `PANELS`, in ThinkRail's order: Specs and Files on top, then the TODO
list and Review).

## The rail and the dock

- **The rail** (40 px): one icon per panel, lit while it is open, with its name on hover. The icons
  are Lucide's (ISC licence in `assets/icons/LICENSE`), built into the binary (`dock::Assets`, the
  app's asset source) and drawn by gpui's `svg()` in the text colour.
- **The dock** (320 px): the open panels stacked, each with its name and × (the TODO list also
  +). Each panel is a block like the grid's (a `LINE` border, 8 px corners, its name on
  a `SIDE` strip 32 px high, the body on `PANEL`), 6 px apart and from the edges as the grid's blocks
  are (the owner, on Specs over Files: "i cant distinct well between those blocks"). No column while none
  is open. Which panels are open isn't kept between launches.
- ⌘K "TODO list" (`panel.todo`) and "Queue a task for the agent" (`queue.add`) are palette only:
  the owner hasn't picked chords.

## Specs

The project's SPEC.md files, a picked ticket as its own spec, what its run asked before it started,
and editing either: [[wiki/architecture/desktop-specs|The Specs panel]].

## Files

- **The shown session's project as a tree** (`panel_root`, as Specs): folders first, `.git` left
  out, everything else shown as on disk (`.env`, `node_modules`: ThinkRail shows them too). A
  click opens a folder (read then, on the UI thread: one folder) or a file. A folder holding a
  change has an amber dot. A symlinked folder lists as a file and doesn't open (not followed). At
  most 2,000 rows; past that, a note. The rows look like ThinkRail's (the owner: "files
  block needs some icons"): a folder's chevron, Lucide's outline folder or file icon, the name in its
  mark's colour (a folder holding a change amber), a level in indented 18 px so its chevron sits
  under its folder's icon. The sidebar's filled folder is its own file (`folder-fill.svg`).
  What git ignores is drawn at half opacity (its chevron, icon and name, not the row, so its hover
  shows whole), as ThinkRail's (the owner: "also dim the ignored files like thinkrail"): each read
  also runs `git check-ignore -z --stdin` over the listed paths (on stdin, so a big folder's names
  can't overflow argv and none is read as a flag; NUL-separated, so none is quoted; each after
  `./`, so none is read as a pathspec such as `:!x`; written from a thread beside the read, so
  20,000 names each way don't stall), which leaves tracked files out (a tracked
  `.gitignore`-matching file isn't dim) and counts what is inside an ignored folder. Not asked:
  what a folder the last read found ignored holds (it's dim through the folder, and git checks each
  name against every tracked file: an open `node_modules/.pnpm` measured 1.2 s per read in a
  100k-file repository), nor what a folder with a repository of its own holds (a `.git` there: a
  submodule, whose paths git refuses). What a folder opened since the read holds is dim when it or
  a folder it's in is ignored (`files::is_ignored`); its own ignored entries dim from the next read
  (within 5 s). A failure dims nothing: not a repository, or git stopping partway (a submodule not
  checked out), whose part answer would change with the listings' order on each read.
- **All / Changed**: git's mark per file from `git --no-optional-locks status --porcelain=v1 -z
  --untracked-files=all -- .` (M modified amber, A added and U untracked lime, D deleted red, R
  renamed blue; a rename's old path skipped). Porcelain paths are from the repository's top, so a
  project in a subfolder keeps its own, its prefix (`git rev-parse --show-prefix`) taken off; `--
  .` keeps git from walking the rest of a big parent repository. Changed lists them flat (2,000 at
  most), their count on the switch. git's own error shows when it can't.
- **The file open**, read-only, off the UI thread ("Reading…"): a changed one (not untracked) as
  `git --no-optional-locks --literal-pathspecs diff --no-ext-diff --no-color HEAD -- <path>`, so
  the user's config can't reshape it (added lime, removed red, hunks blue; `---`/`+++` are headers
  only before the first hunk; no line numbers, they wouldn't be the file's), at most 512 KiB read
  from git's pipe. Anything else is read as Specs reads (plain files only, 512 KiB); a binary file
  (a NUL inside) isn't shown. In a repository with no commit yet there's no diff: shown whole. At
  most 2,000 lines, a note when cut. ← back. A rename shows as a new file (shortcut: the old path
  isn't passed).
- **Read again off the UI thread** (marks, the open folders, the open file) when the panel opens,
  when the project changes, and every 5 s after a herdr read while it's open. A refresh lands
  without undoing a click made meanwhile (`files::land`): a file opened or closed since, and the
  folders read since, stay. A result for a project other than the shown one is dropped. A `git` that never
  answers leaves the panel on its last read (shortcut: no timeout).
- ⌘K "Files" (`panel.files`) toggles it; while it's open, ⌘K has "Show changed files" / "Show all
  files", "Open folder / Close folder / Open file: <path>" for what the tree shows (or "Changed:
  <path> (<mark>)" for the first 50 changes in Changed), and "Back to files".
- **Traps:** a plain `git status` takes `.git/index.lock` to refresh the index, and an agent's
  `git add` in the same worktree fails while it does: `--no-optional-locks`. And `board::run`
  must trim only the end: `--porcelain`'s first line can start with a space.

## Review

- **Comments on lines, sent to the agent together** (ThinkRail's Review panel). In a file or diff
  open in the Files panel, a click picks a line (⇧-click extends the pick, a click on the one line
  picked clears it, `files::pick`); the lines stay picked across the 5 s refresh while they read
the same, and the pick goes when they changed (an agent edited above it), so a comment never
points at other code. The cut note can't be picked. The bar under
  the file says where ("src/a.rs:12-14", or a diff's rows "src/a.rs (diff rows 3-4)": a diff has
  no file line numbers) and its **Comment** button (or ⌘K "Comment on …") opens a line: ↵ adds
  the comment, Escape drops it. Like the TODO line, it closes when the window's keys go elsewhere,
and also when the file it's under goes (← pressed, the panel closed, another project); opening
either line closes the other.
- **The panel** lists the shown project's comments (place, text, ×; × acts only if the comment is
  still the one drawn there) and **Send N to the agent** (or ⌘K "Send review to the agent (N)"):
  one message through herdr's `agent.prompt` to the shown session's agent (`review::message`:
  "Review comments: please address each one.", then each place, its lines quoted with `> `, at
  most 30 of 300 characters each, "… (N more lines)" past that, and the comment, at most 8 KiB).
  One send at a time: a second press while one is out does nothing. Once herdr took it, the
  comments sent go; one added meanwhile stays; if review.json can't drop them, the footer says
  they were sent anyway.
- **Kept per project folder** in `review.json` beside Autopilot's state (as `queue.json`), read
  at launch and when the panel opens; every change re-reads it, and a broken file is never saved over.
- ⌘K "Review" (`panel.review`) toggles it. Picking lines needs the mouse (shortcut: no keyboard
  line picking).

## Rules

The rules feed, the rail's last icon (shield): what the `blockodile` hook enforces on this
Mac and what it decided, from the CLI's own folder (`BLOCKODILE_HOME`, else `~/.blockodile`). Read off the UI thread when it opens and every 5 s while
it's open, Herdr up or not. **Each file is read as the hook reads it**, so the panel says "an
installed hook blocks every agent action" when, and only when, the hook would.

- **The default:** core's `DEFAULT_POLICY` by kind (`rules::default_rules`): the built-in
  `~/.blockodile/**` protection, a secret blocked, an ask nobody can answer blocked. A test holds
  it to `packages/core/src/policy.ts` and `files.ts`.
- **Yours:** `rules.json`, the hook's stricter-only local rules
  ([[wiki/decisions/2026-11-02-local-rules-and-decision-log|the owner's ruling]]), walked by hand
  (serde's `Option` would take a `null` zod refuses). The accept/refuse cases live in one file,
  `apps/cli/test/fixtures/local-rules-cases.json`, read by both the CLI's vitest and the window's
  `cargo test`, so the two can't drift apart unseen. Bytes are decoded as Node does (bad ones as
  U+FFFD). Entries show as the hook adds them: trimmed, spaces collapsed, empty ones dropped,
  each once. shortcut: a lone `\ud800` escape is refused here and taken by the CLI.
- **Decisions:** `decisions.jsonl`, the latest 100 first: time, decision (red block, amber ask
  or warn), rule, kind, agent. The file never holds what was run, so neither does the panel. A
  line cut by the hook's trim is skipped.

## The TODO queue

- **Tasks queued for the selected session's agent** (the terminal block's session, Autopilot runs
  included), sent one at a time. The next is sent when the agent is `idle` or `done` (`queue::due`)
  with herdr's `agent.prompt`, and is taken off the list first (`queue::take`, only if still
  first). Herdr refusing it (`agent_not_ready`, `agent_blocked`) puts it back on top, tried again
  after `WAIT`; any other failure (a timeout, no answer) may come after herdr delivered it, so it
  isn't put back, and the footer says so.
- **One send at a time:** a sent task waits until its agent is seen `working` or `blocked`
  (`queue::settle`), or 30 s (`WAIT`, when it never started it); only then may the next go.
- **Kept by herdr's `terminal_id`**, never by pane id, so a queued task can't reach another
  terminal. Herdr hands pane ids out again; `terminal_id` (`term_<hex>`, in its snapshot and `pane
  list`) it doesn't. The queue of a terminal that closed is forgotten (`queue::prune`), but not
  from a snapshot naming no terminal at all (a herdr without `terminal_id`).
- **The store:** `queue.json` beside Autopilot's state for its herdr session, as `layouts.json`
  (terminal ids are that session's), `{"version": 1, "queues": {"<terminal_id>": ["task", …]}}`.
  Read on each herdr read and when the panel opens; every change re-reads it. A broken file is
  never saved over: the open panel says so, and nothing is sent until it's fixed.
- **In the panel:** "+ Queue a task for the agent" (or the header's +) opens a line for that
  session's terminal (↵ queues it, Escape drops it, a paste keeps its lines). Each task has ↑ (one
  place up) and × (remove), which act only if their place still holds the task they were drawn
  with (a send meanwhile shifts the list). A note says when the agent is missing, a sent task
  hasn't started yet, or the file is broken.

## Traps

- **The TODO line has the window's keys, not its own focus.** When focus goes elsewhere (a
  terminal clicked, ⌘K closed onto a terminal, a sidebar pick) the line closes (`on_blur` on the
  window's focus handle); closing the panel closes it too, and a stream reconnecting doesn't take
  focus from it (render's refocus waits). Opening it releases a web view's native keys first.

Tested: `queue.rs` (what's due, settling, a reused pane id getting nothing, the store), `specs.rs`
(on a real repository: tracked, untracked, ignored, a subfolder project, a spec gone from disk, not
a repository; a symlink refused; the 512 KiB and 2,000-line cuts; styling), the icons (`dock.rs`),
`files.rs` (marks from porcelain output, a subfolder project and a repository without commits on
real repositories, a diff and its kinds, a binary file, a refresh landing over a click, folders
first, picking lines), `review.rs` (the message, places, the store), the tree's order
(`files_view.rs`), the panel commands and their ⌘K toggle rows. On screen **unverified**.
