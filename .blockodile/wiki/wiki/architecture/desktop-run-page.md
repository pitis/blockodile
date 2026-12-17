---
type: architecture
project: blockodile
tags: [desktop, autopilot, runs, logs]
created: 2026-11-09
updated: 2026-12-17
sources:
  [
    apps/desktop/src/main.rs,
    apps/desktop/src/model.rs,
    apps/desktop/src/reply.rs,
    apps/desktop/src/ticket_spec.rs,
    apps/desktop/src/cli.rs,
    autopilot.sh,
    test/run.sh,
  ]
---

# A run's page

What the terminal block shows for an Autopilot item with no tab of its own (`Desktop::summary`): a
ticket, review or fix run that finished, failed, waits or is queued. The owner, 2026-11-09:
"we need better logs, and also telling on what happens and why", and "the idea with autopilot is
that it works in different worktrees per session/ticket and it does the PR".

## What it shows

- **Its status and actions**, the same as ⌘K's for it (`model::item_actions`: Continue, Retry,
  Take over, Skip, Start now, Stop…), as buttons (`action_button`, as a Queue row's).
- **Why it stopped** (`model::why_stopped`, tested), in amber, with what to do next. By how it
  stopped:
  - A model Claude Code doesn't know (the result line's `api_error_status` 404, the model from its
    `init` line): pick Claude Code's model in Settings → Runs (chips), then Retry. A `runModel`
    typed `opus-5.5` does this.
  - Another API error: Continue tries again.
  - "worker died": its process ended without a result. A PR on it is open, so it may have finished
    (Retry keeps the PRs an earlier run opened, so it isn't surely this run's). Continue resumes it in its
    worktree and checks; with no session (retried, and died before it started), Retry instead.
  - Out of time: it used its minutes (`limit`). Continue gives it as many again. The usual note is
    the wrap-up's own `FAILED <PR> out of time — <done, left>`, read through `Item::summary` (its
    words, its PR a link): "It says: …".
  - No result line: its last words, and Continue asks it to finish.
  - Its own `FAILED <reason>`: the reason (its PR a link, a period after it), Continue to try
    again, or Retry to start over.
  - Blocked: what it asked (`model::question`), as a card of its own, "Claude needs an answer to
    go on", answered in the box under the page (below). Behind: main moved, and Continue merges
    it in; what moved, in its own words.
  - Any other note (autopilot.sh's own, "could not read the ticket or PR"): as it is.
  - Shown once its log is read: until then, a 404's run would read as one that stopped short.
  - A done run has no "why": its own summary line shows instead.
- **Where it works**: its worktrees under `<project>/.blockodile/worktrees` or the legacy
  `<workspace>/.worktrees`. A ticket uses `<id>-<repo>` with an optional random suffix
  (any name while none is set; `acme-web-2` isn't `acme-web-2-5-web-2`'s), or `<id>` for a fix
  run, each with its branch (`model::worktrees`: the `.git` file names its git folder, relative to
  it with git 2.48's `worktree.useRelativePaths`, whose `HEAD` names the branch). Click one to show
  it in Finder. Claude logs the workspace as its initial folder. Codex logs the worktree itself.
- **The run**: when it started and finished, its cost, and the model (`chat::model_name`).
- **What it did**: its own words with when each came, this Mac's time (`model::story`: the
  assistant lines' text and `timestamp`).
- **Last steps**: the last 12 log lines (`model::log_lines`).

## The step line

Over a ticket's page, and over its run's terminal while that shows (`step_line`): the five steps
between a ticket's spec and its merge, **Spec, Work, Pull request, Review, Merged**. The ones behind
it are ticked, the one it is on says what is going on there, the ones ahead are dim (`model::steps`,
tested). One row: the step it is on is cut short before the line would wrap, which would resize the
terminal under it at every word a run says.

| The ticket is                                 | The step it is on reads                        |
| --------------------------------------------- | ---------------------------------------------- |
| queued, never run                             | Spec: queued                                   |
| queued again (a reply, Continue, a retry)     | Work: queued to carry on                       |
| flagged                                       | Spec: flagged, read it before it runs (amber)  |
| running                                       | Work: its run's line ("Claude working 4m")     |
| blocked                                       | Work: waiting for your answer (amber)          |
| failed, behind main                           | Work: stopped / main moved, waits for your go (amber) |
| paused                                        | Work: paused, or Spec: paused before it ever ran (amber) |
| done with no PR on its record                 | Pull request: none reported (dim)              |
| done, its PR closed                           | Pull request: closed (dim)                     |
| done, its PR open                             | Review: your turn (lime)                       |
| its PR merged, whatever its status            | every step ticked                              |
| skipped, cancelled, a status it doesn't know  | Work or Spec (it never ran): the word (dim)    |

- **A run that stopped after naming its PR is still at Work**, with Pull request ticked ahead of it:
  the PR is there, the work isn't over.
- **"None reported", not "none opened":** a run's PRs are the links on its last line. One that named
  none may still have opened one.
- **"Your turn" stands on the last check of which PRs ended** (`autopilot.sh ended`, each minute):
  it is dimmed while that check can't run (an approval waits) or last failed.
- **Merged is the first PR's:** a run that named two has every step ticked once the first merged.
  The check that marks it looks at one (`mark_ended`).

A review or a fix round has no such line. On screen **unverified**.

## The reply box

Under the page, once the ticket has a run to talk to (`reply_box`, `reply.rs`): what is typed there
becomes the next message of the run's own session, and the run carries on to its PR. The owner, on
where they gave up on the window: "if something happened or the AI wanted more clarifications".
Continue resumes with a stock message, so it can't carry an answer to the agent; without the box,
answering would mean taking the session over in a terminal.

- **Sending** (`send_reply`): `autopilot.sh reply <id>` with the words on its stdin
  (`Cli::autopilot_with`, tested against a script). Autopilot keeps them in the item's record as
  `resumeMsg`, headed "The owner replies, from the window:", queues the item as one you started, and
  sends only `run <id>` to Herdr: what starts a run is typed into a Herdr tab's shell, and words
  typed there would be read by it. Tested in test/run.sh with quotes, `$(…)`, backticks and a `;`
  line: they arrive as text and nothing runs. A run is denied the command by its text, as it is
  `move`: one that builds the word another way isn't stopped.
- **Sent means it will run, and not sent means nothing was kept.** When Herdr can't start it, the
  record is put back as it was (the question still on the page) and the footer says nothing was
  sent. The words are read back from the record before anything is started. The footer's "Sent"
  says the run carries on once a slot is free: with the lane full it waits, Queued, as one you
  started.
- **When it's open** (`model::reply_closed`, tested; `autopilot.sh reply` refuses the same): the run
  has a session and nothing drives it. A running one says it takes a message once it stops, and so
  does a queued one: what waits there (a reply, Continue's go to merge main) isn't written over. A
  session you took over says to talk to it in its terminal; a finished one whose PR is over says so,
  and Autopilot asks the code host at that moment too, as Continue does for a ticket behind main.
  So a failed, behind, paused or finished run takes a message, not only a blocked one: a follow-up
  carries on in the same session.
- **Not beside something else** (`Pending::busy`): while anything is in flight on the ticket (its
  session opening, a Continue just pressed) a reply waits; it would race it.
- **Keys** (`reply_key`, the box of [[wiki/architecture/desktop-project-page|a project's page]]'s
  `type_key`): with the page's block focused and no terminal on it, typing goes into the box; ⇧↵ a
  new line, ↵ sends, Escape empties it, ⌘V pastes. A sidebar row's Reply selects the ticket with
  that block focused, so the answer can be typed at once.
- **The draft** is the ticket's own (`chat_drafts`, by its id), the chat view's too. A reply that
  couldn't be sent comes back into the box before whatever was typed there meanwhile
  (`model::restored`), with why in the footer.
- **Answer on the ticket** opens it in the browser, for an answer that should be kept there; Retry
  then starts the run over with the ticket's new text.
- **In the chat view** (`model::chat_enter`, tested), a ticket's ↵ sends what is typed as a reply;
  with nothing typed it opens the session live; with something in flight on it, neither
  ([[wiki/architecture/desktop-chat|The chat block]]).
- **A pid nobody holds goes** (`reap`): a session you took over whose tab was closed, or a reboot,
  leaves its pid on the item; reap clears it, or the box would say to talk to it in a terminal
  that isn't there.

**Not fixed, for the owner:** `work()` takes `resumeMsg` out of the record before Claude runs. A turn
that never starts (the session gone from Claude's own store, `claude` missing from the tab's PATH)
loses the words: the item fails with "no result marker". Keeping them needs the record to carry
them past the start and the window to show them again.

**Unverified:** on screen, and against a real `claude --resume` (the suite's stand-in for Claude
only shows the message it was given).

## How it's read

`model::run_page`, in the poll's background job, for the selected item only: the last 256 KiB for
the last steps, and the log back to 16 MiB for the story (its `init` line, at the start, from the
first 64 KiB when the log is longer). Only the lines that can hold what's read are parsed
(`"type":"assistant"`, `"subtype":"init"`, `"type":"result"`): a tool's output is most of a log's
bytes, 5.5 MB for one ticket's run. A finished run's log doesn't change: it's read again only when
it's another log or it grew (`RunPage::log`, `len`).

## The race that marked a finished run failed

`autopilot.sh reap` lists the running items, then checks each one's pid. A run can finish in
between (status done, its PR named, the pid removed), and a reap that trusted its list stamped
"worker died" over it in the same second (seen 2026-11-08). So the pid is read once, and the write
decides under the item's lock: the item is failed only if it is still `running` by that pid, and
"worker died" is logged only when it was. `test/run.sh` holds the item's lock so reap stops right
after finding the process gone, finishes the item meanwhile, and checks it stays done; and that a
dead run is still failed and a live one left alone.
