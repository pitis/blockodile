---
type: architecture
project: blockodile
tags: [cli, desktop, readiness, projects]
created: 2026-12-15
updated: 2026-12-27
sources:
  [
    apps/cli/src/readiness.ts,
    apps/cli/test/integration/repository.test.ts,
    apps/cli/src/commands/readiness.ts,
    apps/cli/test/fixtures/readiness-report.json,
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
  level at a time (a level is never skipped).
- **Level 5 also takes its own criteria**: 80% of Level 4's and 80% of Level 5's, which have to
  apply. While the agent's runs are not applicable, or under 80% done, the repository stays at
  Level 4 and `next.why` says which. A ruling of PR #50's review (files alone never say that an
  agent's runs end done), **the owner's to change**: the ticket's comment has every level reached
  from the one below only.
- **Nine pillars** (`PILLARS`), each with at least one criterion.
- **28 criteria** (`CRITERIA`, in listed order), each with a level, a pillar, and a result: passed,
  failed or n/a, a one-line reason (what was found, or what is missing) and, failed, a fix line.
  - L1: README, Linter, Type checker, Unit tests, Lockfile, .gitignore.
  - L2: Agent instructions (.blockodile/instructions.md, CLAUDE.md or AGENTS.md), README shows its commands, Pre-commit hooks,
    Formatter, Runtime version pinned, Issue templates.
  - L3: CI checks, Integration tests, Secret scanning, Dependency updates, Pull request template,
    Code owners, Reproducible environment, Logging.
  - L4: CI caches its work, Flaky-test detection, Test coverage measured, Error tracking, Feature
    flags, Product analytics, Project processes.
  - L5: The agent's runs end done.
- **The progress** is the share of the criteria that apply which pass; a pillar's rate is the same
  over its own.
- **What reaches the next level** (`next`): how many more of the current level's criteria, and its
  first three failing ones. At Level 4 with its criteria passed: Level 5's own, and `why`.

## How it is checked

From the files (`scoreRepository`): no model, no network. The same files get the same levels 1 to
4 on any Mac. Level 5's one criterion reads this Mac's record of the agent's runs, so Level 5, and
the progress by that one criterion, can differ between two Macs. Tested on scratch repositories in
a temp folder, each criterion without its item and with it, and with what else that item passes
(`readiness.test.ts`: only a README with commands passes README too, and a CI that caches, CI).

- **The repository** is the top of the one the folder is in (`repositoryTop`: `git rev-parse
--show-toplevel`, then its real path), so a folder inside it, a link to it and its name in another
  letter case are all scored, and kept, as the one repository.
- **The files** are what git tracks or would (`git ls-files --cached --others --exclude-standard`):
  never what it ignores or another branch's worktree. `git` runs without a hook's `GIT_*`
  environment, or the tests run by the pre-commit hook would read this repository.
- **A git failure is said as what it is** (`git()` throws): `git isn't on your PATH`, `git took
over a minute in <dir>`, or git's own `fatal:` or `error:` line (not the hint it prints after one; else its last
  line). "isn't a git repository" is only that case, and
  "over N files" only the count (or a listing over 64 MiB).
- **The repository is someone else's content** (a cloned project; the security review of PR #50):
  - Only plain files count (`kind`, an `lstat` of each listed path): a link, which may point
    outside the repository or at `/dev/zero`, a folder or a pipe is never read, and a file deleted
    but not committed is as if absent. git lists a linked folder as the link, never what is behind
    it. A README or agent file that is a link fails as `README.md is a link: not read`.
  - `read` takes only a listed path, opens it without following a link put there since
    (`O_NOFOLLOW`), and reads at most 1 MiB of it (`READ_CAP`).
  - A file that is there and can't be read (any error but ENOENT, ENOTDIR, ELOOP) refuses the
    repository, `can't read <path>: <code>`: it is not scored as a missing item.
  - `node_modules`, `.git`, `dist`, `build`, `target`, `.next`, `.venv`, `venv` and `__pycache__`
    are never looked into, even where git doesn't ignore them (`SKIPPED`).
  - A repository listing over 100,000 files (`MAX_FILES`), or with more than 256 MiB to read in
    all (`MAX_BYTES`), is refused with the limit in the message, not half read.
  - git is run with `core.fsmonitor=false`: the repository's own config can't name a program for
    it to run. Without the flag, opening a cloned project's page would run that program.
  - A reason holds names and counts, never a file's text, and a name's control characters are
    replaced (`printable`): it is printed in a terminal. So is every line the command writes to
    stderr and its `note` (one place, `say`: a path, the repository's folder, git's last line),
    and the folder in the report's first line. The window shows stderr's last line and the note.
  - Not capped: the engine's `usage.jsonl`, your own state, read whole.
  - **What of this is tested.** Seen failing before its fix: a README and an agent file linked
    outside, a linked manifest and folder, `node_modules`, the control character in a reason, in
    an error, in a note and in the folder's name. Seen failing
    with the guard taken out: `core.fsmonitor=false` (a scratch repository whose config names a
    program: it must not run), the file and byte limits, `GIT_*`, what git ignores. Tested, never
    seen failing: a link to `/dev/zero`, the 1 MiB cap. **Untested**: `read`'s own `O_NOFOLLOW` (it
    takes a link swapped in between listing and reading: no seam), a pipe (`O_NONBLOCK`), git's
    minute and its 64 MiB.
- **Apps**: each folder with a manifest at most two folders down (`apps/web`), in
  JavaScript/TypeScript, Python, Rust, Go, Java or Ruby (`LANGUAGES`, the first whose manifest the
  folder holds). A workspace's root isn't one when the workspace has other apps (alone, it is the
  app), and neither are fixtures, examples, docs or vendored code (`NOT_AN_APP`). A
  `requirements.txt` makes a Python app only with a `.py` file somewhere under its folder
  (`app/main.py`). A folder another language's manifest holds stays that language's, but for
  JavaScript, which is asked after Python: a `package.json` beside a `requirements.txt` with
  Python code under it is a Python app (a Django project's asset build; **unverified** that this
  is the commoner case).
  Seven criteria are checked per app (lint, types, tests, lockfile, formatter, runtime, logging):
  they pass when every app has the item and show the count ("3 / 4"), naming the apps that lack it,
  with each language's own fix. With no app at all they are n/a.
- **A probe** (`Probe`) finds an item by a config file at the app's or the repository's top, a
  file inside the app, text in the language's manifests, text in what runs by itself (Makefile,
  root scripts, git hooks, CI), or text in the app's first 300 source files (past that, a miss
  says "Not found in its first 300 source files"). What a language brings passes with that as its
  reason (a compiler checks types; `go.mod` pins versions).
  - A `requirements.txt` is a lockfile only when every requirement pins (`==` or `--hash=`, and at
    least one). An option line (`-r other.txt`) isn't followed.
  - **Unit tests never pass on Integration tests' evidence** (`Repo.endToEnd`), a ruling of PR
    #50's review. A file is end-to-end by its path inside its own app (`E2E_FILE`): an `e2e/`,
    `integration-tests/`, `acceptance/`, `cypress/` or `playwright/` folder, `*.e2e.spec.*`,
    Cargo's `tests/`; a folder named just `integration` only at the app's top or in its tests
    folder (`src/integration/slack.ts` is product code). So is every file of an app whose own
    folder is named as one (`packages/e2e`, `apps/web-e2e`: `E2E_FOLDER`), and such an app is
    left out of Unit tests, not counted and not failed. So are the specs a Playwright or Cypress
    config runs: under its `testDir` when that is a plain string, else the `.spec.` and `.cy.`
    files under its own folder (a `.test.` file there may be a unit test). Rust's unit tests are
    `#[test]` in its sources.
  - Flaky-test detection is a retry option in a test config or in CI, not the word "flaky".
- **The agent's runs** (L5): the engine's `usage.jsonl` ([[wiki/architecture/usage|Usage]]), read
  from `AUTOPILOT_STATE`, else the installed engine's `~/.local/state/blockodile/`. The
  repository's last 10 ended runs (by its origin's `owner/repo`, case ignored; cancelled and
  `api-error` runs left out) pass at 80% `done`. n/a, each with its own reason: no record (one
  that is there and unreadable says `Can't read <file>: <code>`), no origin, or no run recorded
  for it. The engine records a run of a ticket that names no repository under its key's prefix
  (`project_of`: `ABC-12` under `ABC`), so the reason is "No run recorded for owner/repo (N
  recorded, for other projects)", never that the agent hasn't run there. A copy of the engine run
  from a checkout keeps its record beside itself and isn't read.

## The command and what it keeps

`readiness` scores the folder's repository (the current folder by default), keeps the run, and
prints the level, the progress, each pillar's rate, every failing criterion with its fix, what
reaches the next level, and the last five runs' levels. `--json` prints the whole report: the
score plus `repo`, `at`, `stale` (over 30 days old, said at print time), `history`, and `note`
when there is something to say.

- **Kept** in `<BLOCKODILE_HOME or ~/.blockodile>/readiness/<hash of the repository's top>.json`:
  `last`, the last report whole, and `history`, one `{at, level, passed, total}` per run, the last 200.
- **Read back** through Zod schemas, whole numbers in their ranges (what the window's parser
  takes). Only a file that isn't there is silently nothing. A `last` that doesn't fit (an older
  build's) is scored again and the history stays; a run of the history that doesn't fit is
  dropped; a file whose history can't be read starts again.
- **Whatever is lost is said**, on stderr and as the JSON's `note` (the window drops the stderr of
  a run that ends well): the history started again, runs dropped, or this run not kept. A run that
  can't be written is still printed, and its half-written file removed.
- `shortcut:` two runs of one repository at once each write the history they read, so one of the
  two is lost from it. No lock (declined in review).
- **`--last`** prints the kept report without reading the files, and reads them only when none is
  kept. The window opens on it, which is what makes a 30-day-old report possible to see.

## In the window

A project's page ([[wiki/architecture/desktop-project-page|A project's page]]) has a second tab,
**Readiness**, beside Board, with the level after it once read ("L2"). The page still opens on the
Board; the kept report is read when the page opens, until one is held.

- The tab's body (`readiness_view`): the level badge and name, "N of M criteria pass · P%", the
  next-level line, "This report is over 30 days old" and the CLI's `note` in amber when there is
  one, the progress bar, each pillar with its rate and bar, its criteria under it, and the level
  over the last 14 runs as bars.
- **The progress bar** is one part per level (`parts`): as wide as its share of the criteria, as
  full as its own pass rate, so what is filled in all is the progress; a reached level's part is
  lime. Under each, its marker: "L1 Functional 5 / 6".
- **A criterion's row** says "Complete", "3 / 4" or "n/a" (`mark`); a click opens it to its reason
  and "Fix: …", in its own project only (`State::toggle`, by folder and id).
- **Refresh** reads the files again (a new run); the header says when it was checked. A read that
  fails keeps the report it had and says why in red above it (`State::landed`). Before the login
  shell's PATH is read, Refresh says so in the footer, as starting a run does.
- It runs the CLI this app carries (`install::bundle`; a window from a checkout: the one it built,
  so `pnpm build` first) with the login shell's Node, its version checked first (`node_checked`,
  by `install::node_ok` as Install checks it: 24 or newer). Not the installed `blockodile`, which
  may be an older build without the command.
- `shortcut:` the CLI's run has no timeout in the window: the CLI bounds its own git calls and reads.
- Escape goes back to the Board. The hidden board takes no key under it (`board_has_keys`, tested),
  and neither does the box.
- **The CLI's JSON and the window's structs meet in one file**,
  `apps/cli/test/fixtures/readiness-report.json`, a real `--json` of a small monorepo: the CLI's
  test holds its output to it and the window's parser test reads it. When the report changes:
  `UPDATE_FIXTURE=1 pnpm vitest run src/commands/readiness.test.ts`, then `pnpm format`.

## Not built

- Handing the failing list to the agent to fix one at a time: no existing way of starting a run
  takes a list (a run starts from a ticket); the next ticket.
- An organisation's average, tags, custom criteria, PDF export: out of #36 by the owner's comment.

## Checking Blockodile itself

The CLI integration test scores the checkout with an isolated home and run history. It requires
Level 3 or higher and reads the saved JSON back with `--last`. The score includes untracked,
non-ignored files. A stray manifest can change which apps the checker sees.

GitHub runs no checks since 2026-12-27: its macOS machines were often never free, which left pull requests red
with nothing run. `make check` before a push is the gate. No Gitleaks scan or coverage minimum in core runs any more
(`pnpm --filter @blockodile/core test:coverage` by hand). Without CI this repository scores Level 3, not 4. The dev container sets up the TypeScript workspace only.
The desktop and full engine suite still need macOS.

## Unverified

On screen, all of it: the window is checked by `cargo test` only (`parse` on the CLI's own report,
`mark`, `parts`, `next_line`, `State::landed` and `toggle`, the CLI's arguments, a run and a
version check with a stand-in Node). Refresh's footer line and the amber note are drawn by code no
test runs. Python, Go, Java and Ruby are checked on scratch repositories only, never on a real
project.
