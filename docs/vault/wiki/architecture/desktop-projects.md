---
type: architecture
project: blockodile
tags: [desktop, herdr, sidebar]
created: 2026-11-01
updated: 2026-12-15
sources: [apps/desktop/src/projects.rs, apps/desktop/src/main.rs, apps/desktop/src/cli.rs, apps/desktop/src/project_settings.rs, autopilot.sh]
---

# The window's projects

A project is a Herdr workspace. Split out of [[wiki/architecture/desktop|Desktop window]].

- **+ New project** (the + in the sidebar's Projects header, and ⌘K's New project…): the system's folder panel
  (`prompt_for_paths`, folders only), then `herdr workspace create --cwd <folder> --label <its name>
  --no-focus`; its first pane is selected. A folder named `Autopilot` gets the label `Autopilot
  project` (`project_label`): a workspace labelled Autopilot is taken for Autopilot's runs, its
  tabs as items and its panes out of the projects. A non-UTF-8 path is refused (Herdr takes a
  string). One panel at a time (`picking`): gpui's panel is modeless and every call opens another,
  so a double click made the project twice (Herdr takes duplicate labels). The panel and the button
  on screen are **unverified**.
- **A project's folder** (`projects.rs`, `projects.json` beside `layouts.json` in Autopilot's state
  dir): the snapshot gives a plain workspace no folder (0.9.5's `workspace create` answer has none;
  its schema's optional `worktree` is for Herdr-managed worktrees), and a pane's `cwd` follows its
  `cd`, so the window keeps each one's: the folder New project (or a kept row's +) opened it in, else
  its first session's `cwd` the first time a snapshot shows it. A broken file is moved aside
  (`layouts::set_aside`), never replaced.
- **Kept projects** (the docs' /docs/keyboard/sessions: "Closing the last terminal in a project
  does not remove the project"): Herdr drops a workspace with its last pane (tried on 0.9.5: `pane
  close` on the only pane left `workspace list` empty). A project missing from a good snapshot is
  kept, with its name and folder, and drawn after Herdr's projects (before "Other tickets") as
  its header, its **Board** row (#35: a click makes the workspace again and shows its board, the
  page being a Herdr workspace's), its own tickets (or "No sessions" when none show), and a + that
  makes the workspace again in that folder. A kept project
  is its name and folder together (two projects can share a folder): it stops being kept when one
  of that name and folder opens again, here or in Herdr's own TUI. ⌘K's **Remove project: <name>**
  (with the folder when two share a name; ↵ twice, it can't be undone) drops the row for good (the
  row's right-click menu holds it too, as the docs' "context menu on empty row":
  [[wiki/architecture/desktop-menus|right-click menus]]). A failed poll changes nothing, and the Autopilot workspace
  is never a project.
- **A folder gone** (the owner, 2026-11-09, on `ux-review-toolkit` still listed after
  its folder was deleted: "we need some kind of indication that it was either moved, or deleted"). At
  each Herdr read (`projects_seen`) a project whose saved folder isn't there is told by where its
  shells are now (`projects::gone`, `Projects::gone_folders`, tested): a shell's folder follows its
  folder when it's moved, or put in the Trash by Finder (seen: its panes' folder became
  `~/.Trash/ux-review-toolkit`). The outermost folder of its name a shell is in (a project can hold
  one of its own name, `pkg/pkg`): in a Trash (`~/.Trash`, or a drive's `.Trashes/<uid>`), **In the
  Trash**; elsewhere, **Moved to ~/…**. None, but a shell in a Trash (Finder renames a folder there
  when the Trash has one of its name: `ux 10.22.33`): In the Trash too. Then, under a
  `/Volumes/<drive>` that isn't there: **Drive not connected** (its shells are asked first: a drive
  renamed reads as moved). All its shells' folders gone too (`rm -rf`): **Folder deleted**. Else (a
  rename, shells elsewhere, a kept project with no shells): **Folder not found**, no proof it's
  deleted. Only "not found"
  counts as gone: a folder that can't be read (permissions, a share not answering) is there. Two
  projects can share a folder: one verdict per folder, from all their shells. The project's folder
  icon goes dim and the line shows under its header, in amber: **Use new folder** for a moved one
  (the saved folder becomes it), **Remove project** for one in the Trash or deleted, which types and
  arms ⌘K's "Remove project: … (closes its sessions)" (`Cmd::CloseProject`, by workspace id and
  label; ↵ to confirm). It closes that workspace (`herdr workspace close`) only while Herdr still has
  it under that name, its folder read as in the Trash or deleted, and not there on disk at that
  moment (Put Back since the last read); the project is then forgotten, not kept (dropped from the
  kept rows too, and a read in flight is skipped, `projects_from`). Not found and drive not connected offer
  nothing: they may come back. A kept row whose folder is gone says so in place of "No sessions",
  with Remove project (it has no sessions to lose).
- **Remove project and delete its tickets: <name>** (2026-12-15; the owner removed a project and still
  saw its unfinished tickets in the Queue: "the data should also be deleted if the user said so"). Beside
  each Remove project in ⌘K when the project's repository is known and no other project in the sidebar
  has it (`Cmd::ForgetProject`, ↵ twice). Only once that Remove project worked: the repo leaves
  settings.json's `autopilot` (`forgotten`: off `repos`, its `trackerByRepo`, `runMinutesByRepo` and
  `reviewRulesByRepo` entries; only what changes is written), which stops Autopilot until Approve at the
  top, so no scan brings its tickets back; then `autopilot.sh forget-repo <owner/repo>` (allowed while that
  approval waits, as Cancel is) waits for a tracker check on its way, and deletes the repo's tickets and
  reviews that aren't done (a run, or a taken-over session's tab, stopped first; matched by `.repo` or the
  key's `owner/repo#`, any case; each under its lock; a list it can't read fails it). One message says
  what was done and what wasn't. **Trap:** no `repos` is every repository's, so the last one listed (or one
  when none are) stays in `repos` with `trackerByRepo` `=off`: its review requests still come, and the
  message says so. Done ones stay (Usage counts them); worktrees stay on disk (#5 is the ticket-by-ticket
  Remove that checks a worktree before deleting it).
- **Traps:** Herdr hands a closed workspace's id out again after a restart, and a new session
  starts its ids over: a known id under another name whose session isn't inside the old folder is
  taken for a new project, and the old one is kept (a rename in its folder is the same project; a
  rename plus a `cd` out reads as a new one, a spare kept row). A + pressed twice opens once
  (`opening`), and a poll read before the project was made is not given to `projects.rs`
  (`projects_from`), or it would drop the new project. `projects.json` can be written by runs, as
  `layouts.json` can: a planted kept row only offers a + that opens a shell in its folder, under
  its name (never `Autopilot`: that name becomes `Autopilot project`). A project gone while the
  window was closed is kept on the next start unless its id was handed out again under the same
  name.
- **Folding** (ThinkRail's chevrons): a project's chevron hides its tickets and sessions and
  shows how many rows there are, dim after its name, before its + (`sidebar_lines`, `group_header`);
  a hidden row keeps its number, so the numbers don't move. Selecting any session or ticket of it
  opens its project again
  (`select`: its number, mod+↑/↓, ⌘K, a Queue row, the next one after a close), as do a new
  session in it (`new_pane`) and a session moved or dropped into it (`send_move`); a right-click on a
  folded project's header, or a double-click on its name, selects its first session and leaves it
  folded (`select_in`). Folding the selected session's project hides its row; it stays selected, and
  a rename of it types in the title bar's field (`naming_in_sidebar`). Kept for this run only, not
  in `projects.json`. A kept project's header has the same columns, with nothing to fold.
- **Show in folder · <project>** and **Copy path · <project>** (⌘K, and `project.reveal` /
  `project.copy_path`, unbound as the docs list them): the selected session's project folder, in
  Finder (gpui `reveal_path`; a folder that's gone is said) or on the clipboard.
- Tested (`projects.rs`: kept, opened again, made again elsewhere, removed, two in one folder, a
  reused id, renamed, read back, a broken file set aside); the sidebar rows and ⌘K rows on screen are **unverified** (no window
  opened).
