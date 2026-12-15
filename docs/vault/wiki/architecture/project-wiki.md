---
type: architecture
project: blockodile
tags: [autopilot, wiki, prompts, cli]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    autopilot.sh,
    prompts/wiki.md,
    prompts/ticket.md,
    config.example.env,
    apps/cli/src/commands/agent.ts,
    apps/cli/src/main.ts,
    test/run.sh,
    "#49",
  ]
---

# A project's wiki

Each project gets an **autowiki** of its repository: Blockodile writes it, every ticket run's PR
keeps it current, and nobody keeps it by hand (pitis/blockodile#37, PR #49). It lives **in the
repository** as markdown committed with the code, so a PR's wiki change is part of that PR's diff
([[wiki/decisions/2026-12-15-project-wiki-in-repo|the owner's decision]]). The window reads it in
its Wiki tab ([[wiki/architecture/desktop-wiki|The Wiki tab]]).

## Its folder

`docs/wiki` unless the project names another in `WIKI_DIR_BY_REPO` (config.env) or `wikiDirByRepo`
(settings.json, kind `word`; the window's Settings → Runs), space-separated `owner/repo=<folder>`,
as `RUN_MINUTES_BY_REPO`. **This repository's is `docs/vault`**: the owner sets
`pitis/blockodile=docs/vault`, or a run writes a second wiki in `docs/wiki`. The engine's
`wiki_dir` (by `owner/repo` or the clone's name), the `wiki` prompt, the ticket prompt, the check
and the window's `wiki::dir_of` read the same setting. A pair that isn't `owner/repo=<folder>`
(absolute, `..`, a dot segment) is logged and left out, wherever it was set.

## Its shape (`prompts/wiki.md`)

- `index.md`, the root, links every page, grouped by kind; `log.md` gets one entry per change
  (`## [YYYY-MM-DD HH:MM] <op> | <title>`, newest last).
- Pages by kind: `overview.md`, `architecture.md` (with **Modules**), `modules/<name>.md` (only
  for a module that needs one), `apis.md`, `conventions.md`, `setup.md`, `decisions.md` or
  `decisions/…`.
- Frontmatter on every page: `title`, `created`, `updated`, `sources` (files and the PR),
  `status: current | superseded | unverified`. A stale page is corrected, or marked superseded
  with a link to what replaced it. Traps go under `## Traps`.
- **The record of each generation** is in the index's frontmatter: `generatedCommit`,
  `generatedBranch`, `generatedAt` (ISO time, UTC).
- A wiki already in the folder keeps its own layout and rules (this vault's `CLAUDE.md`); the run
  adds only what is missing.

## `wiki <owner/repo>`: the first wiki, then incremental

- `autopilot.sh wiki <owner/repo>` (or `blockodile wiki`, the window's Write it and Refresh)
  queues `wiki-<owner>-<repo>`, kind `wiki`, `manual: true`. A project in `REPOS` only; one at a
  time per project (queued, running, paused, blocked or a session you took over refuses another);
  a done or failed one is queued again.
- The run's text (`wiki_since`) reads the index on `origin/HEAD` (else the clone's file):
  - no index: "First generation", the whole wiki;
  - an index with `generatedCommit`: "Incremental", naming that commit: update only the pages
    affected by what changed since (`git diff <commit>..origin/HEAD`), then move the record;
  - an index with no record: bring it current and write the record.
- It runs in **the tickets' lane** (`MAX_TICKETS` caps both). Effort and model: `wiki=` in
  `runEffortByKind` / `runModelByKind`. It moves no ticket and posts no note.
- Worktree `.worktrees/wiki-<owner>-<repo>`, branch `BRANCH_PREFIX` + id + `-pages` (no CI or
  conflict round while its run is going); it changes nothing outside the folder and opens
  `Wiki: the project's wiki in <folder>`.
- A run may not start one: `Bash(*autopilot.sh wiki*)` and `Bash(*blockodile wiki*)` are in
  `DENIED_TOOLS`, and `hooks/protect-autopilot.sh` refuses `wiki` after either name.

## Kept current by every ticket run, and checked

- `prompts/ticket.md` step 3: in a repository with a wiki (its folder has `index.md`), the PR
  updates the pages its change touched, the index's links and one log entry; a change that
  doesn't alter how the system works adds its log line only.
- **The check** (`finalize` → `wiki_missed`): a ticket run that ends done with a PR, whose
  worktree `.worktrees/<id>-<clone>` changed files against `origin/HEAD` but none under the wiki's
  folder, in a repository whose `origin/HEAD` has `<folder>/index.md`, is sent back **once**
  (`wikiAsked`, resumed with `--resume`): "The wiki wasn't updated: update the pages your change
  touched and add the log entry, or say in the PR why this change needs none." A second miss ends
  it done, with "(the wiki wasn't updated: …)" in its note. A fresh start clears `wikiAsked`.
- Fix rounds, CI and conflict rounds aren't checked (**not asked**).

## Traps

- A run's command or PR body that names the wiki command after `autopilot.sh` or `blockodile`
  is refused by the protect hook; say "the wiki command".
- The check reads the run's local worktrees: a PR opened from elsewhere isn't checked. A PR whose
  answer is "this change needs none" is sent back once all the same: the run says so in the PR.

## Unverified

No real `wiki` run has been made (a paid run is the owner's to start): the prompts are tested
offline only, in `test/run.sh`.
