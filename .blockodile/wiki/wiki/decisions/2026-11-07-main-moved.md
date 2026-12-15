---
type: decision
project: blockodile
tags: [autopilot, desktop, tickets, git]
created: 2026-11-07
updated: 2026-12-03
sources:
  [
    autopilot.sh,
    prompts/ticket.md,
    prompts/main-moved-on.md,
    prompts/main-moved-off.md,
    apps/desktop/src/model.rs,
    apps/desktop/src/ticket_board.rs,
    test/run.sh,
  ]
---

# When main moves under a ticket (2026-11-07)

**Status:** built.

A ▶ Start run on a SiteBlocker ticket opened its PR, and then another PR merged while it was still
reviewing, so the PR conflicted with main and the run was merging main in when the owner stopped it. The owner: "this
is going to be a lot of cases of people using blockodile, it doesnt mean it should break the feature.
but after it's done and tested, merge latest main and redo the tests. BUT THE USER has to be informed
about this and the ticket has to be stopped, UNLESS its in autopilot".

## What happens now

Step 8 of `prompts/ticket.md`, after the work is done, tested and reviewed, and before CI and reviewers:
`git fetch origin` and count the commits the branch doesn't have. None: go on. Otherwise
`{{MAIN_MOVED}}` says, by whether Autopilot's switch was on when the run started (`$STATE/PAUSED`):

- **On:** merge it in, resolve any conflicts, redo the checks, push, and say in the PR what moved and
  what was tested again. Nobody is asked.
- **Off:** a person started this ticket with ▶ Start. Don't merge. With the work pushed, end with
  `AUTOPILOT: BEHIND <PR url> — <how many commits, which files would conflict>`. The item's status is
  `behind`: a notification, a row in Needs you, "Main moved: needs you" on the card, and **Continue**,
  which resumes the same session with the go to merge and test again.

A `behind` ticket has no run going, so its card follows the tracker and can be dragged (`run_going`). You
may well merge its finished PR yourself: Continue then checks the PR first (`run_pr_state`), and a merged
or closed one ends the item as skipped instead of pushing to a branch that's over. Nothing clears its
Needs you row before that, as `tick` doesn't run with Autopilot off. With another ticket in the slot,
Continue queues it and a notification says to press Start now when that's finished: with Autopilot off,
nothing takes it up by itself.

`behind` is a status of its own rather than `blocked`, which posts a question on the ticket and waits for
an answer there, so it gets no Continue. Nothing goes on the ticket here: it's for whoever is at the
window. Skip stays, and Retry doesn't, as it would throw the finished work's session away.

## Calls that were mine (not the owner's words)

- **"In autopilot" means the switch was on when the run started.** ▶ Start with the switch on counts as
  Autopilot.
- **Any commit on main counts, not only a conflict.** A clean merge still changes what was tested. If
  stopping for each one proves too much, this is where to narrow it.
- **Only tickets.** Fix rounds and reviews don't get the step, so a fix round on a `behind` ticket's PR
  merges main without asking, as `prompts/fix.md` says.

## What it doesn't do

- **A run is told, nothing enforces it.** The engine doesn't compare branches itself: a model that skips
  step 8 finishes as DONE. A repository's own rules can also tell it to catch up sooner, and those win
  on how to commit and open a PR. Main moving after step 8 isn't caught either, nor after the run ends, which
  is the reviewer's to see on the PR.
- **Unverified in a real run:** the tests check what the prompt says and what the engine does with the
  line, using a fake `claude`.
