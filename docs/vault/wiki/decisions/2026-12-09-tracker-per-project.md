---
type: decision
project: blockodile
tags: [autopilot, tracker, jira, linear, github, desktop, settings]
created: 2026-12-09
updated: 2026-12-12
sources:
  [
    docs/superpowers/specs/2026-12-09-tracker-per-project-design.md,
    autopilot.sh,
    providers/mcp.sh,
    providers/tickets/jira.sh,
    providers/tickets/github.sh,
    providers/tickets/linear.sh,
    apps/desktop/src/project_settings.rs,
    apps/desktop/src/model.rs,
    test/run.sh,
  ]
---

# A tracker per project

2026-12-09. Status: PR #11 (closes #6), reviewed and its findings fixed; waiting for the owner. The owner, after setting
Settings → Tracker to Jira for a work project changed blockodile's tickets too: each project has its
own ticket manager. And: use the connection the user already has (Claude Code's MCP connector, or
a CLI), never a pasted token.

## What was decided

- **Each project picks its own tracker** on its Settings page: Tickets from GitHub · Jira · Linear ·
  Off, and its Jira project or Linear team key. Stored as `trackerByRepo` / `TRACKER_BY_REPO`
  (`owner/repo=github|off|jira:KEY|linear:KEY`). A project with none takes the Mac's `tickets`, which
  no project's choice writes any more (Show GitHub issues included).
- **The engine reads every source**: each project's own Jira project or Linear team (its tickets
  tagged with the project's repository, so a run works there with its time limit and rules), then
  `TICKETS`, then GitHub where a project chose it. A GitHub issue of a project whose own tracker
  isn't GitHub's is dropped, in any letter case. Every per-ticket call (move, comment, read) goes to
  the tracker its key belongs to (`tracker_of`).
- **Jira without a token** asks through Claude Code's own Atlassian connection: `providers/mcp.sh`
  runs `claude -p` on haiku with that one tool allowed, checks that exactly the call asked for was
  made, and reads a long answer from the file Claude Code saved it in (only inside that session's
  folder, which it then deletes). With a token it uses the REST API as before.
- **Each Board shows only its project's tickets**; the Mac's own Jira or Linear tickets show only in
  projects without a tracker of their own.
- **#6's wizard is the project page**: New project opens it on Tickets from.
- **From the review (PR #11):** the Board reads every source and a failing one no longer empties
  the others' (the Mac's own Jira without a token has no board); a `#` key goes to GitHub only where
  its project's tickets come from GitHub, and a key no tracker has fails saying so (a waiting
  ticket queued before its project's tickets came from elsewhere is dropped, "Its project's tickets
  come from elsewhere now"); a connection
  call gets one turn, so nothing its answer says can make another call; a Jira note whose answer
  has no time prints none (by the Mac's clock it could pass for your reply); a waiting ticket is
  asked whether it's done at most once an hour, as each question through the connection is a
  `claude -p` run (a start asks again). Choosing GitHub still lists the repository even with none
  listed (GitHub's Board reads only the repos listed, and fails with none): the page says Autopilot
  then works only in the repositories listed. The review's fix (list none) left that Board failing,
  found in the owner's retest and put back.

- **New project, made easier** (the owner's retest, 2026-12-09: the page wanted MAY and they had
  the board's link; then "make the whole onboarding of a new project easier … in the board, i
  should be able to also see only my tickets, or have a switch"; built in this PR on their "no, in
  this PR"): New project opens a sheet asking only where its tickets come from; the key field takes
  a board's or ticket's link; each choice is read before it's saved (`autopilot.sh check`), and
  saying what it found; Save and approve approves it when nothing else waits; the Board has Mine |
  Everyone, Mine first. ThinkRail (JetBrains) was read for this: it has no issue tracker, only a
  "your own" filter on its PR list.
- **Found on a real setup (issue #12, PR #14, 2026-12-12), both sources failing:** Claude Code
  (2.1.346 there) named a long answer's file on the second line of a `<persisted-output>` block,
  then a preview of the answer (its first 2 KB there); `mcp.sh` reads that form and the older
  one-line form, taking the path only from the first two lines, where Claude Code names it, never
  from the preview, and still only inside the session's folder, with any file ending. A block it
  doesn't know fails there, in Claude Code's own words, rather than as unreadable JSON later.
  GitHub's `gh issue list` read every repo listed, also one whose project is on Jira or off, and
  one with issues turned off failed github.sh's whole board, and with a Projects board its `list`:
  `github.sh` no longer asks for the issues of a repo whose tickets don't come from GitHub
  (`from_github`, as `ours` reads it); its cards on a Projects board are still read, and `ours`
  drops them. A `check` (`TICKETS_SCOPE`) still reads its one repo, and github.sh run by hand with
  neither TICKETS nor TRACKER_BY_REPO set reads every repo.

## Not done

- A tracker's CLI (acli, Linear's) and Linear through an MCP connection: Linear still needs
  `LINEAR_API_KEY`.
- The Atlassian connector Claude Code has may be on Atlassian's deprecated `/v1` endpoint (removed
  2027-03-01): re-adding it from Claude's connector directory moves it to v2; `mcp.sh` finds either.
