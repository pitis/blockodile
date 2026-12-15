---
type: architecture
project: blockodile
tags: [desktop, dock, specs, tickets, autopilot]
created: 2026-11-12
updated: 2026-12-03
sources:
  [
    apps/desktop/src/specs.rs,
    apps/desktop/src/ticket_spec.rs,
    apps/desktop/src/spec_edit.rs,
    apps/desktop/src/model.rs,
    autopilot.sh,
    prompts/ticket.md,
  ]
---

# The Specs panel

The dock's first panel ([[wiki/architecture/desktop-dock|The dock]]), split from that page on
2026-11-12. ThinkRail's, plus a ticket as its spec, the check before a run, and editing.

## The project's SPEC.md files

- **Every `SPEC.md` in the shown session's project**, its folder as `projects.json` has it (else
  its terminal's, which follows a `cd`), a review's or a fix round's run included (a ticket shows
  its own spec, below), as the TODO list follows it
  (`panel_root`). Found with `git ls-files --cached --others --exclude-standard -- ':(glob)**/SPEC.md'`:
  tracked and untracked, git filtering out what `.gitignore` ignores (`node_modules` is never
  listed), and only those still on disk. In a subfolder of a repository the paths are the
  subfolder's own. Specs inside a submodule aren't listed (git can't list a submodule's files
  with untracked ones). Each is named by its folder ("Project" for the root's). A folder that
  isn't a git repository says so plainly; any other git error shows as git said it.
- **Looked for off the UI thread** when the panel opens, when the project changes, and every
  10 s while it's open (an agent may write one), the open spec read again each time. A result
  for a project other than the shown one is dropped, and the panel never shows another project's list.
- **Clicking one shows it**: `#` headings bright, fenced code dim, ← back. It's read
  only if it's a plain file (a symlink could point at `/dev/zero` or out of the project), its
  first 512 KiB and 2,000 lines, with a note when cut; the lines are styled once, not each frame.
  Agents keep the specs current; you edit one with Edit (below).
- ⌘K "Specs" (`panel.specs`) toggles it; while it's open (only then), ⌘K lists "Spec: <folder>"
  for each and "Back to specs". A refresh landing keeps a spec opened (or ← pressed) meanwhile.
- A `git` that never answers leaves the panel on its last list (shortcut: no timeout).

## A ticket's spec

With a ticket picked, the Specs panel shows the ticket (`ticket_spec.rs`, `ticket_spec_panel`), not
the project's SPEC.md files: the owner's "a spec driven agentic IDE, where we have a connection to
the tickets, which can be the specs". A review's or a fix round's spec is its pull request, so those
keep the SPEC.md list, and so does any ticket while no tracker is set (the demo: there is nothing
to read its text from).

- **What it shows:** the ticket's label and Open ticket (the browser), its title, its text, its
  task items as **Checks from the ticket**, and **This run**: the model its run is on and its
  worktrees with their branches, a click showing one in Finder.
- **Checks** (`model::spec_checks`, tested): `- [ ]` and `- [x]`, with `*`, `+` or a number for the
  bullet, at any indent, by GitHub's rule (a space before and after the box, and words after it).
  Only the ticket's own: the text `ticket-text` prints is the title, the body, then every comment
  under `--- comment by …`, and a comment's boxes stay text (anyone can write one, and a run posts
  its own). So does one quoted in a code fence. The title line is dropped: the panel has it. Not
  told apart: a box inside an HTML comment (an issue template's), and two lists in one body are
  one list.
- **Jira has no checks:** its provider turns a ticket's text into plain lines with no list markers,
  so an action item is a line of text. Linear's is markdown, as GitHub's.
- **This run** comes from the run's page once it stopped ([[wiki/architecture/desktop-run-page]]),
  and while it runs from its worktrees alone (`run_trees`, read beside each poll in its tab's
  folder): the model is in its log, which isn't read while it grows. A run that starts again
  drops the last run's page, so its model and worktrees aren't shown as this one's.
- **The text is `autopilot.sh ticket-text <key>`**, as the Board's details read it, when it is due
  (`model::spec_due`, tested): once per ticket while the panel is open, again when the ticket's
  status changes (a run that stopped may have ticked its boxes, and posts a comment), and on Read
  again. Each read asks the tracker, so the 2 s poll never asks twice for the same thing. Beside
  Read again it says when it was read ("Read 12m ago"): it isn't followed live.
- **A read that fails** says why in red over what was read before, which stays, and is tried again
  only by Read again or the ticket's next status.
- **Not while Autopilot's files wait for your approval:** `autopilot.sh` refuses any read then and
  switches itself off, so the panel says to approve first, and reads once you have. The Board's
  details do the same on a click.
- A tracker that never answers leaves the ticket on Reading… (shortcut: no timeout).
- **Open by default beside a ticket** (`offer_spec`, `model::offers_spec`, tested): the first ticket
  picked in a run of the window opens the panel, once; that includes the running ticket selected
  for you at launch. Closed after that, it stays closed. Not under the task board or a project's
  page, where it would open unseen. The dock's panels aren't kept across launches, so the next
  launch offers it again.
- ⌘K's Spec rows (the SPEC.md files) aren't offered while a ticket's spec shows in their place, and
  the files aren't listed then.

**Unverified:** on screen; a Linear ticket's text.

## A ticket's questions before its run starts

The owner, 2026-11-12, on whether a run should check the ticket and ask what is unclear before it
starts: yes, and the answers go in the ticket's own text, so the next run doesn't ask again.

- **The run checks first** (`prompts/ticket.md`, "First: is the ticket clear?"): before a worktree or
  any change, it reads the ticket against the code. If building it means guessing at something that
  decides what gets built, it writes its questions between `<<<QUESTIONS` and `QUESTIONS>>>` and ends
  BLOCKED. Mechanics are never a question; a text that already answers one doesn't ask it again. A
  question that only shows once under way still ends BLOCKED on its last line alone, answered with
  a reply (the Queue's reply box).
- **Autopilot keeps them** (`questions_of` in `autopilot.sh`, tested in `test/run.sh`): on the item
  as `questions`, only from a block that closes (one that doesn't would take the BLOCKED line in). A
  list marker is dropped and an indented line (a sub-list's option) joins the question above it. At
  most 10, each at most 500 characters and `plain` (`JQ_PLAIN`, the findings' check: no control,
  bidi or zero-width character, which could hide what it says); how many were left out is logged
  and said on the ticket. They're posted there, numbered (Jira: a paragraph a line), with where to
  answer: the ticket's description, then Start again. Every run's start drops them, a resumed one
  too (a reply that runs into another question mustn't show the old ones), and so does Retry.
- **The Specs panel shows them over the ticket** (`asked_block`, `model::asked`, tested): "Waiting
  for your answer", "Before starting, Claude asks:", each numbered, then **Start again**, which runs
  it on the ticket's text as it is now (`run <id>`: a new session, also while Autopilot is off, as ▶
  Start). While the text is being edited they stay over the text box and Start again is off ("Save
  your answers to GitHub, then Start again"): the run would read the old text. The hint names Edit
  for a GitHub issue, Open ticket for another tracker's (Edit is GitHub's only).
- While a ticket waits it holds no slot: only running items count, so Autopilot takes the next one.

**Unverified:** on screen; a real run that asks.

## Editing a spec

The owner, 2026-11-12: "the spec.md should be editable directly in the program", and a run's
questions are answered in the ticket's own text. Edit sits over an open SPEC.md (beside ←) and over a
picked ticket whose link is a GitHub issue's (beside Open ticket); `spec_edit.rs`.

- **The text box is WebKit's**: a web view laid over the panel (`web::place`, as a web module's),
  a `<textarea>` in the window's colours and font, which brings undo, spelling, input methods and the
  Edit menu's copy and paste. Its page sends the text on each change, with a nonce (as a module's
  page), so a page a dropped link put in its place isn't heard. The text is in the page as JSON
  with `<` escaped: a `</script>` in a spec can't end its script.
- **It shows only where it is drawn** (`sync_spec_edit`, each frame): the Specs panel open on its
  ticket or file, with nothing over it (the palette, Settings, a menu, the task board). Hidden with
  the keys, it gives them back and takes them again once it shows (⌘K then Esc lands back in the
  box). Only an explicit move takes them from it (`focus_block`: a click on a block, a chord, a
  session picked); a poll's refocus (a run's tab appearing, a stream reconnecting) never does, or
  what you type would go on into a run's terminal. Picking another ticket hides the edit; it is
  still there on coming back. One edit at a time: Edit elsewhere is refused while this one has
  changes ("Save or cancel your edit of acme/web#12 first").
- **Opening reads it again**, off the UI thread ("Opening…"): the issue's body (`gh issue view
  --json body`, not `ticket-text`, which adds the title and the comments), or the file whole. A file
  opens only if it is a plain file (not a link), UTF-8 and 512 KiB at most; a save would otherwise
  change bytes nobody typed, or cut it.
- **Save to GitHub / Save file**, lit once the text changed (line ends aside: GitHub keeps a body
  typed in the browser with `\r\n`). Save asks the page for the box's text, after every change it
  already sent, and turns it read-only. The save reads the ticket or file again first and refuses
  if that changed since the edit opened ("… changed since you opened it: copy your text, Cancel, and
  Edit again"), then writes: `gh issue edit <link> --body-file -`, the text on stdin (never on a
  command line), at most GitHub's 65,536 characters; a file through a temporary file renamed over
  it, with the file's own permissions, and its `\r\n` line ends kept if it had them. Saved, the
  ticket's text is read again when it next shows (its cached read is dropped) and the file shown
  again. A failure says why in red and keeps the text.
- **Cancel** (**Discard changes** once something changed) drops the edit, also while a save hangs
  (`gh` has no time limit): a save already sent may still land, and what it says is dropped with
  the edit (each edit has its own id, the page's nonce).
- **⌘Q and the palette's Quit ask once** while an edit has changes ("Your edit of … isn't saved:
  quit again to drop it"). The menu bar panel's Quit and a click on the Edit menu's Quit don't, and
  an edit isn't kept across a quit.
- Shortcut: a change landing between the save's read and its write is written over (GitHub has no
  conditional edit of a body). Not offered: Jira (its text is read as plain lines, which written
  back would lose its formatting) and Linear (not written yet); a body over 65,536 characters.

**Unverified:** on screen (no capture from here); a real `gh issue edit` (tested with a fake `gh`
that checks the arguments and what reached its stdin). While a web view has the keys, a terminal
types nothing it is offered (a Ctrl chord typed in the box would otherwise reach its agent); whether
AppKit offers gpui such a chord at all is unverified.

