---
type: architecture
project: blockodile
tags: [desktop, cli, autopilot, usage, cost]
created: 2026-12-14
updated: 2026-12-14
sources: [autopilot.sh, apps/desktop/src/usage.rs, apps/cli/src/commands/agent.ts]
---

# Usage: runs, PRs and cost per project

Ticket #38. One set of numbers, the engine's, shown three ways: `autopilot.sh usage [week|month|all]
[--json|--csv]`, `blockodile usage` (the CLI passes it through like `tail`) and the window's Usage
page (the sidebar's Usage button at the bottom, or ⌘K Usage; Esc back).

- **The record.** `finalize` appends one line per ended run to `<state>/usage.jsonl` (`ledger`): id,
  project (`project_of`), kind, started, finished, status, cost (`total_cost_usd`, API prices) and
  its PRs. A run cut off by an API error and resumed is a line of its own (status `api-error`), so
  its cost isn't lost when the resume overwrites the item's (it counts as a run). A worker that
  died is a line too (`reap`, cost 0: its log never said). An item alone keeps only its last
  run's cost and times; that's why the ledger exists. A line cut short is skipped.
- **Before the ledger.** An item with no line in it counts once, from its own record (its last
  run), only if Claude ran it (`.session`) and it finished before the ledger's first line: a
  flagged or unreadable item never ran, and a skip later moves its `finished` by days. History
  from before #38 shows, undercounted where an item ran more than once.
- **The sums** (`USAGE_JQ`): runs; PRs opened = distinct PRs of ticket runs; merged = those whose
  item has `prEnded == "merged"` now (`mark_ended` sets it only on a done item: a ticket that
ended blocked whose PR you merged by hand isn't counted); run time = finished minus started; cost. Per project, sorted
  by cost, and an All row. The period is today and the 6 or 29 days before, by the run's start
  day, so the week's runs are the bars' sum; or all. Lookups are objects, not list scans: 6,000
  lines read in a quarter second. Runs per day: the last 7 days, whatever the period.
- **Days are UTC's**, as the records' times (a `shortcut:` comment in the engine).
- **The window** reads `usage <period> --json` off the UI thread on open and on each period button;
  Export CSV writes `~/Downloads/blockodile-usage-<period>.csv` (replaced on each export) and says
  where.
