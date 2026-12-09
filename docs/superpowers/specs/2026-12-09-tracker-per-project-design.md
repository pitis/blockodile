# Each project its own ticket tracker

**Status:** approved by the owner in chat, 2026-12-09 ("yes, build it").

## Why

The owner set Jira in Settings → Tracker for one project (localsetup, `ChatlynCom/localsetup`), and blockodile's Board
switched to Jira too: `TICKETS` was one setting for every project. Their words: "each project should have its own
ticket manager." They also said, earlier and again now, that a Jira user already has a connection (Claude Code's
Atlassian MCP, or a CLI): Blockodile uses that, never a token pasted in.

## What

- **A project's own tracker:** `trackerByRepo` in settings.json (`TRACKER_BY_REPO` in config.env), entries
  `owner/repo=<tracker>`, where `<tracker>` is `github`, `jira:<KEY>` (a Jira project, `DEV` in `DEV-12`),
  `linear:<TEAM>` (a Linear team) or `off`. A project with none takes `TICKETS`, as before: nothing changes for a
  setup that sets none.
- **Settings → a project's page:** "Tickets from" GitHub · Jira · Linear · Off, and for Jira or Linear the project's
  key. Settings → Tracker is the default for projects with none of their own.
- **Jira without a token:** with `JIRA_TOKEN` empty, the Jira provider asks Claude Code, which already has the
  owner's Atlassian connection: one `claude -p` per call, no built-in tools, only that one MCP tool allowed, the
  default permission mode, and the call checked against what was asked. A Jira project's Board is a JQL search of
  that project (the MCP has no agile API).
- **The engine:** every source lists its tickets: the default (`TICKETS`), and each project's own. A Jira or Linear
  project's tickets carry that project's repository (`.repo`), so a run works there and the window shows them under
  it. A GitHub ticket of a project whose own tracker is another is not listed. Every call for a ticket (its text,
  start, review, done, comments, merged, move) goes to the tracker its key belongs to: `owner/repo#n` GitHub's,
  `KEY-n` the project mapped to `KEY`'s, else `TICKETS`.
- **The window:** the Board shows a project only its own tickets: a ticket's `repo`, else its GitHub key, else (the
  default's unscoped Jira or Linear tickets) only in projects with no tracker of their own.

## Not now

- Atlassian's `acli` CLI (not installed here, so untestable now), and Linear through an MCP (no Linear connection on
  this Mac): Linear keeps its API key.
- Choosing the Jira project from a list in the window: the key is typed; the chat listed the keys this Jira sees.

## Approaches

1. **Claude Code's MCP connection** (chosen): no new login; about 10 s and under a cent a call, so a token, where
   set, goes first (the REST API as today). A CLI isn't built (Not done, above).
2. **Atlassian's REST API with a pasted token** (today's only way): fast, but it is the token the owner refused.
3. **Calling the MCP server directly:** its OAuth tokens belong to claude.ai; not reachable.
