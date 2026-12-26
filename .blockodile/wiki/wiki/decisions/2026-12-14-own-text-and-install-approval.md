---
type: decision
project: blockodile
tags: [autopilot, guards, screening, safety, cli]
created: 2026-12-14
updated: 2026-12-26
sources:
  [
    autopilot.sh,
    providers/common.sh,
    providers/tickets/github.sh,
    providers/tickets/jira.sh,
    providers/tickets/linear.sh,
    apps/cli/src/commands/apply.ts,
    test/run.sh,
    apps/cli/src/commands/apply.test.ts,
  ]
---

# Your own ticket text isn't screened, and an install you run asks right then

**Date:** 2026-12-14. **Status:** PR #34 (ticket #28), a draft at the time of writing.
**Partly superseded on 2026-12-26:** installing what is merged asks nothing
([[wiki/decisions/2026-12-26-update-from-main|update from main]]). An install from a checkout still asks.

## Why

Two approvals asked the owner about something they had done themselves:

- **Their own ticket.** A ticket's text was screened whoever wrote it. #23 was held as "Needs approval: a
  ticket contains: .env", and those were the owner's own words. PR text already left your own comments
  out of screening, but ticket text had no such mark.
- **Their own install.** `blockodile apply` rewrites guard files (the CLI's bundle and the engine in
  `lib/agent/`) and asked nothing. The next run was held ("Guard files changed"), and the owner had to
  notice it and click Approve in the window.

## What was decided

1. **Ticket text uses the PR text's rule and mark.** A tracker's `show` heads your description and your
   comments with `--- your comment:` when nobody else ever edited them. The engine's screening drops those
   parts for `ticket` items, as it already did for `review`, `mention` and `findings`. Everyone else's text,
   and the title, is still screened. All three trackers now escape the text (`PR_TEXT_JQ`'s `esc`/`line`),
   so nobody else's text can fake the header. `esc` and `line` drop NUL characters first: the shell's
   `$(...)` drops a NUL, so a `---` after one would otherwise start a line (review of #34).
   - **GitHub:** the issue is read through GraphQL with each part's `userContentEdits`. It counts as yours
     while you are its author and every editor is you. More than 20 edits count as someone else's.
   - **Jira:** only your comments, and only if never edited (`created` = `updated`). Jira doesn't say who
     edited the description, so the description is always screened. The token path and the Atlassian
     connection both go through `issue` and `my_id`.
   - **Linear:** your comments (`user.isMe`) with no `editedAt`. The description is always screened.
   - **A run posts as you**, so a comment a run wrote on a ticket counts as yours. PR comments already
     worked this way.
2. **An install you run asks once, when you run it.** When `apply` runs with stdin a TTY, it runs the
   installed engine's `trust-guards --ask`, and the engine decides: nothing changed, no dialog. (The first
   version hashed what `apply` wrote itself and missed `node` and the wrapper, which the engine guards
   too, so a Node upgrade still held the next run: review of #34.) That lists the changed guard files in the same dialog as approving a held item
   (`dialog_approves`: Cancel is the default, and it gives up after 120 s). On Approve it trusts them with
   the sum it showed (`trust_guards <sum>`). On Cancel, no answer, no TTY, no macOS screen, or nothing
   trusted before, nothing is trusted, and the next run is held until the window's Approve, as before. It
   says which: "guard files trusted", "nothing changed since you last approved", or "not trusted: the next
   run waits for your Approve in the window".
   - **It lists and trusts every changed guard file,** not only the ones the install wrote. The dialog says
     so ("Trust all of these?").

## Why a run can't use it to trust guard files

- A run's commands have no TTY, so `apply` from a run never asks.
- `blockodile agent` stays denied to runs, and the protect hook refuses any command whose text has
  `trust-guards`.
- `--ask` trusts only on a click in the dialog. A run that fakes a TTY (`script`) and reaches it can
  only show the owner a dialog they didn't ask for.

## Tested

- `test/run.sh`: a GitHub ticket with only your text starts without a flag. The same ticket plus someone
  else's `.env` comment is held. A comment of yours someone else edited is screened. `--ask` on Cancel
  leaves the next run held. On no answer nothing is trusted. On Approve nothing is held. With nothing
  changed there is no dialog, and it doesn't say anything was trusted. A NUL before a typed header in
  someone else's comment doesn't make it yours. Jira and Linear: your own unedited comment is yours, and
  a header typed in someone else's is indented.
- `apply.test.ts`: with a TTY, `apply` asks the engine every time. Without a TTY it never asks.
