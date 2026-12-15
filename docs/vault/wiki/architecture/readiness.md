---
type: architecture
project: blockodile
tags: [cli, desktop, readiness, projects]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    apps/cli/src/readiness.ts,
    apps/cli/src/commands/readiness.ts,
    apps/desktop/src/readiness.rs,
    apps/desktop/src/project_page.rs,
  ]
---

# Readiness: how ready a repository is for an agent

Ticket #36, by the owner's model of 2026-12-15 (the ticket's comment). One score, the CLI's, shown
two ways: `blockodile readiness [<folder>] [--json] [--last]` and the Readiness tab of a project's
page in the window.

## The model

- **Five levels**: 1 Functional, 2 Documented, 3 Standardized, 4 Optimized, 5 Autonomous. Everyone
  starts at 1; level N+1 is reached by passing at least 80% of level N's criteria that apply, one
  level at a time (a level is never skipped). Level 5's own criteria gate nothing: they count in
  the progress only.
- **Nine pillars** (`PILLARS`), each with at least one criterion.
- **27 criteria** (`CRITERIA`, in listed order), each with a level, a pillar, and a result: passed,
  failed or n/a, a one-line reason (what was found, or what is missing) and, failed, a fix line.
  - L1: README, Linter, Type checker, Unit tests, Lockfile, .gitignore.
  - L2: Agent instructions (CLAUDE.md or AGENTS.md), README shows its commands, Pre-commit hooks,
    Formatter, Runtime version pinned, Issue templates.
  - L3: CI checks, Integration tests, Secret scanning, Dependency updates, Pull request template,
    Code owners, Reproducible environment, Logging.
  - L4: CI caches its work, Flaky-test detection, Test coverage measured, Error tracking, Feature
    flags, Product analytics.
  - L5: The agent's runs end done.
- **The progress** is the share of the criteria that apply which pass; a pillar's rate is the same
  over its own.
- **What reaches the next level** (`next`): how many more of the current level's criteria, and its
  first three failing ones.

## How it is checked

From the files alone (`scoreRepository`): no model, no network, so the same repository always gets
the same score. Tested on scratch repositories in a temp folder, each criterion without its item
and with it (`readiness.test.ts`).

- **The files** are what git tracks or would (`git ls-files --cached --others --exclude-standard`):
  never what it ignores or another branch's worktree. A folder that isn't a git repository is
  refused. `git` runs without a hook's `GIT_*` environment, or the tests run by the pre-commit
  hook would read this repository.
- **The repository is someone else's content** (a cloned project), so (tested, each failing before
  its fix; found by the security review of PR #50):
  - Only plain files count (`plain`, an `lstat` of each listed path): a link, which may point
    outside the repository or at `/dev/zero`, a folder or a pipe is as if absent, and so is a file
    deleted but not committed. git lists a linked folder as the link, never what is behind it.
  - `read` takes only a listed path, opens it without following a link put there since
    (`O_NOFOLLOW`), and reads at most 1 MiB of it (`READ_CAP`).
  - `node_modules`, `.git`, `dist`, `build`, `target`, `.next`, `.venv`, `venv` and `__pycache__`
    are never looked into, even where git doesn't ignore them (`SKIPPED`).
  - A repository listing over 100,000 files (`MAX_FILES`), whose listing takes git over a minute
    or 64 MiB, or with more than 256 MiB to read in all (`MAX_BYTES`), is refused ("name a folder
    inside it"), not half read.
  - git is run with `core.fsmonitor=false`: the repository's own config can't name a program for
    it to run.
  - A reason holds names and counts, never a file's text, and a name's control characters are
    replaced (`printable`): it is printed in a terminal.
  - Not capped: the engine's `usage.jsonl`, your own state, read whole.
- **Apps**: each folder with a manifest at most two folders down (`apps/web`), in
  JavaScript/TypeScript, Python, Rust, Go, Java or Ruby (`LANGUAGES`, the first whose manifest the
  folder holds); a workspace's root isn't one, and neither are fixtures, examples or vendored code.
  Seven criteria are checked per app (lint, types, tests, lockfile, formatter, runtime, logging):
  they pass when every app has the item and show the count ("3 / 4"), naming the apps that lack it,
  with each language's own fix. With no app at all they are n/a.
- **A probe** (`Probe`) finds an item by a config file at the app's or the repository's top, a
  file inside the app, text in the language's manifests, text in what runs by itself (Makefile,
  root scripts, git hooks, CI), or text in the app's first 300 source files. What a language brings
  passes with that as its reason (a compiler checks types; `go.mod` pins versions).
- **The agent's runs** (L5): the engine's `usage.jsonl` ([[wiki/architecture/usage|Usage]]), read
  from `AUTOPILOT_STATE`, else the installed engine's `~/.local/state/blockodile/`. The
  repository's last 10 ended runs (by its origin's `owner/repo`, case ignored; cancelled and
  `api-error` runs left out) pass at 80% `done`. n/a with no record, no origin, or no run there yet.
  A copy of the engine run from a checkout keeps its record beside itself and isn't read.

## The command and what it keeps

`readiness` scores the folder (the current one by default), keeps the run, and prints the level,
the progress, each pillar's rate, every failing criterion with its fix, what reaches the next
level, and the last five runs' levels. `--json` prints the whole report: the score plus `repo`,
`at`, `stale` (over 30 days old, said at print time) and `history`.

- **Kept** in `<BLOCKODILE_HOME or ~/.blockodile>/readiness/<hash of the folder's real path>.json`:
  the last report whole, and one `{at, level, passed, total}` per run, the last 200. Read back
  through a Zod schema: a file that doesn't fit (an older build's) starts again.
- **`--last`** prints the kept report without reading the files, and reads them only when none is
  kept. The window opens on it, which is what makes a 30-day-old report possible to see.

## In the window

A project's page ([[wiki/architecture/desktop-project-page|A project's page]]) has a second tab,
**Readiness**, beside Board, with the level after it once read ("L2"). The page still opens on the
Board; the kept report is read once per project per window, when the page opens.

- The tab's body (`readiness_view`): the level badge and name, "N of M criteria pass · P%", the
  next-level line, "This report is over 30 days old" in amber when it is, the progress bar, each
  pillar with its rate and bar, its criteria under it, and the level over the last 14 runs as bars.
- **The progress bar** is one part per level (`parts`): as wide as its share of the criteria, as
  full as its own pass rate, so what is filled in all is the progress; a reached level's part is
  lime. Under each, its marker: "L1 Functional 5 / 6".
- **A criterion's row** says "Complete", "3 / 4" or "n/a" (`mark`); a click opens it to its reason
  and "Fix: …".
- **Refresh** reads the files again (a new run); the header says when it was checked.
- It runs the CLI this app carries (`install::bundle`; a window from a checkout: the one it built,
  so `pnpm build` first) with the login shell's Node, as Install does: not the installed
  `blockodile`, which may be an older build without the command.
- Escape goes back to the Board. The hidden board takes no key under it (`board_has_keys`, tested),
  and neither does the box.

## Not built

- Handing the failing list to the agent to fix one at a time: no existing way of starting a run
  takes a list (a run starts from a ticket); the next ticket.
- An organisation's average, tags, custom criteria, PDF export: out of #36 by the owner's comment.

## Unverified

On screen, all of it: the window is checked by `cargo test` only (`parse`, `mark`, `parts`,
`next_line`, the CLI's arguments, a run with a stand-in Node). Python, Go, Java and Ruby are
checked on scratch repositories only, never on a real project.
