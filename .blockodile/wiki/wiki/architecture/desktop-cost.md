---
type: architecture
project: blockodile
tags: [desktop, cost, claude-code, transcripts, autopilot]
created: 2026-11-12
updated: 2026-12-03
sources:
  [apps/desktop/src/cost.rs, apps/desktop/src/ticket_spec.rs, apps/desktop/src/pr_view.rs]
---

# What a pull request cost at API prices

The owner, 2026-11-11: "can you add the price of API costs in AI usage per feature/PR?". The
Specs panel's This run and the Changes tab's top line say what a ticket's work cost, priced per
token: "$12.40 at API prices, 3 sessions", "so far" while one of its runs goes. "At API prices":
on a subscription nothing is billed per token. On screen **unverified** (no window was opened).

## What it counts (`cost::cost`)

Every Claude Code transcript under `chat::config_dir()/projects` (`<folder>/<session>.jsonl` and
`<session>/subagents/*.jsonl`; a subagent's lines carry its parent's `sessionId`), a message when:

- **its `sessionId` is one of the ticket's Autopilot runs**: the ticket's own and its pull
  requests' fix rounds (`cost_items`), each item's `session` and the first line of each of its run
  logs (`.state/logs/<id>-<time>.jsonl`, `run_sessions`): a Retry starts a new session, a resume
  keeps its own;
- **or its `gitBranch` is one of the ticket's worktrees' branches**: chat and worktree sessions.
  Never `main`, `master` or `HEAD`: the ticket says work on main has no pull request.

Each `message.id` once, at the most any of its lines gives: a message is written once per content
block, and an early line can carry part of its output (646 ids here, measured 2026-11-12).
`<synthetic>` messages (Claude Code's API errors) aren't billed. A model with no price is named
("claude-opus-6 not priced (2 messages)"), never added as $0, and with nothing priced no dollar
figure leads. No message at all: nothing is shown, not $0.

**Trap: every Autopilot run records `gitBranch` "HEAD"**, even once its `cwd` is in its worktree
on `autopilot/<id>-<slug>` (no transcript here has an `autopilot/` branch, measured 2026-11-12),
and in one ticket's run 100 of its 161 lines ran outside the worktree. Only the session finds them.

## Prices (`PRICES`)

US$ per million tokens: input, output, cache read; a cache write is 1.25× input for 5 minutes and
2× for an hour (what isn't `ephemeral_1h_input_tokens` is 5-minute), fast mode 2×, Claude Haiku
5.5 5× above 100K prompt tokens, a dated id (`claude-haiku-4-5-20251001`) its model's. From the
claude-api skill's model table (cached 2026-11-03), read 2026-11-11 and its cache reads checked
2026-11-12: Fable and Mythos 5.1/5.2 read at 0.025× input. Haiku 5.5's cache read isn't in it
(0.1×, **unverified**). Web search ($10 per 1,000) isn't counted.

**Measured 2026-11-12, through `cost::cost` itself**: four tickets' runs, $2.34698, $2.61566,
$2.42678 and $3.62113, each equal to the `total_cost_usd` of its log's last result line
(a resumed session's last result is the whole session). A read is 2–6 s over 4.1 GB of
transcripts (2,832 files) and about 11 MB of memory.

## When it is read (`sync_cost`)

Off the UI thread, only while the Specs panel or the Changes tab shows a ticket. Again when one of
its runs' statuses or its branches change, and on Read again; what was read stays on screen while
it is read again, and a read for an older state is dropped.

- Shortcut: while a run goes the figure is the one read when it started, "so far"; it is read
  again when it stops.

## Not built

- "3 runs, 2 reviews": the line counts sessions.
- Chat work goes by the branch Claude Code recorded, which can be another branch's (a review
  agent starts on its parent's old branch; a session that switched branches): chat figures are
  approximate.
- A branch name reused in another repository counts there too.
