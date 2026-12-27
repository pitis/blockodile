---
type: architecture
project: blockodile
tags: [autopilot, wiki, prompts, cli]
created: 2026-12-15
updated: 2026-12-27
sources:
  [
    autopilot.sh,
    prompts/wiki.md,
    prompts/ticket.md,
    config.example.env,
    apps/cli/rust/src/engine.rs,
    apps/cli/rust/src/cli.rs,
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

`.blockodile/wiki` unless the project names another in `WIKI_DIR_BY_REPO` (config.env) or `wikiDirByRepo`
(settings.json, kind `wikidirs`; the window's Settings → Runs, `Kind::WikiDirs`), space-separated
`owner/repo=<folder>`, as `RUN_MINUTES_BY_REPO`. This repository uses the default. The engine's `wiki_dir` (by `owner/repo` or the clone's name),
the `wiki` prompt, the ticket prompt, the check and the window's `wiki::dir_of` read the same
setting. A pair that would leave the repository (absolute, `..`, a dot segment, a trailing `/`) is
refused in settings.json and the window, and logged and left out from config.env; a pair whose
project isn't in `REPOS` is a warning in the snapshot (`json`'s `warn`). A run that finds no wiki
in the folder but one elsewhere writes nothing and fails: "the repository keeps its wiki in
<folder>: set wikiDirByRepo".

## Its shape (`prompts/wiki.md`)

- `index.md`, the root, a list linking every page itself, grouped by kind (a module's page an
  indented item under its group); `log.md` gets one entry per change
  (`## [YYYY-MM-DD HH:MM] <op> | <title>`, newest last).
- Pages by kind: `overview.md`, `architecture.md` (with **Modules**), `modules/<name>.md` (one per
  module that needs one), `features.md`, `apis.md`, `conventions.md`, `setup.md`, `decisions.md`
  or `decisions/…`.
- Frontmatter on every page: `title`, `created`, `updated`, `sources` (files, and the PR once it is
  open: a step after opening it writes its URL there and into the log entry, and pushes),
  `status: current | superseded | unverified`. A stale page is corrected, or marked superseded.
  Traps go under `## Traps`.
- **The record of each generation** is in the index's frontmatter: `generatedCommit` (full sha),
  `generatedBranch`, `generatedAt` (ISO time, UTC).
- A wiki already in the folder keeps its own layout and rules (this vault's `CLAUDE.md`); the run
  adds only what is missing, each new page where that layout puts it.

## `wiki <owner/repo>`: the first wiki, then incremental

- `autopilot.sh wiki <owner/repo>` (or `blockodile wiki`, the window's Write it and Refresh)
  queues `wiki-<owner>-<repo>`, kind `wiki`, `manual: true`. A project in `REPOS`, any when it is
  empty. One at a time per project (queued, running, paused, blocked or a session you took over
  refuses another), and **none while its last PR is still open** in `mine.json` ("its PR … is
  still open: merge or close it first").
- **Never from a run**, however the command is spelled: it refuses when `BLOCKODILE_RUN` is set
  or a running item's process is among its ancestors (an item file it can't read counts as one).
  Besides `Bash(*autopilot.sh wiki*)` and `Bash(*blockodile wiki*)` in `DENIED_TOOLS` and the
  protect hook's `wiki`.
- The run's text (`wiki_since`) reads the index on the clone's `origin/HEAD` as last fetched, and
  every text tells the run to fetch and follow the record it finds there:
  - no index: "First generation", the whole wiki;
  - a record that is a commit of the default branch (`git merge-base --is-ancestor`):
    "Incremental", naming it: update only the pages affected since (`git diff --stat <commit>
    origin/<default branch>`), then move the record;
  - an index with no record, or one that isn't such a commit: "Bring it current";
  - no clone or no `origin/HEAD`: "Its wiki couldn't be read here", logged.
- **A wiki run is done only when it is**: it ends failed with "it said DONE, but …" when any of these holds:
  - it named no PR;
  - its PR's branch can't be read from the code host (`pr_head`: `provider code pr-head`);
  - the branch isn't `<prefix><id>-…`, or isn't pushed from the clone (`origin/<branch>`);
  - the branch's index has no 40-hex `generatedCommit`;
  - the record isn't on both the default branch and that branch.

  The PR's own branch is read, as a later run takes `-pages-2`, `-pages-3` when an earlier run's
  branch is left.
- It runs in **the tickets' lane** (`MAX_TICKETS` caps both). Effort and model: `wiki=` in
  `runEffortByKind` / `runModelByKind`. It moves no ticket and posts no note.

## Kept current by every ticket run, and checked

- `prompts/ticket.md` step 3: in a repository with a wiki (its folder has `index.md`), the PR
  updates the pages its change touched and the index's list, and always adds one log entry; the
  wiki's own rules decide its layout and format.
- **The check** (`finalize` → `wiki_missed`): a ticket run that ends done is sent back **once**
  ("The wiki wasn't updated: … Commit and push it to the PR's branch, then end with the AUTOPILOT
  line.") when one of its worktrees meets all of these:
  - it is in `.blockodile/worktrees/<id>-…` or the older `.worktrees/<id>-…`, on the branch of a PR its DONE line names (each PR's branch read
    from the code host; a retry leaves the earlier run's worktree beside its own);
  - its clone, read from `git rev-parse --git-common-dir`, has an `origin/HEAD` with the wiki's
    `index.md`;
  - its branch as pushed (`origin/<branch>`, whatever its upstream) changed files but none under
    the wiki's folder.

  A branch never pushed counts as missed. A worktree, repository or PR branch it can't read is
  logged and not sent back. A follow-up turn whose DONE line names no PR is checked against the
  first turn's PRs.
- The send-back keeps the first turn's DONE line, PRs and cost (`wikiDone`, `costSoFar`, a
  `wiki-sent-back` line in `usage.jsonl`). A second miss ends it done with "(the wiki wasn't
  updated: …)"; a follow-up turn that doesn't end done ends it done too, with "(the wiki wasn't
  updated: its follow-up turn ended <status>: …)", so the ticket still moves to review.
- Fix rounds, CI and conflict rounds aren't checked (**not asked**).

## Traps

- **The engine never fetches a clone**: runs can write its git config, and a fetch from the engine
  would run its hooks and transport commands outside the policy hook. The run fetches.
- A run's command or PR body that names the wiki command after `autopilot.sh` or `blockodile`
  is refused by the protect hook; say "the wiki command".
- Tests run inside an Autopilot run inherit `BLOCKODILE_RUN`: `test/run.sh` unsets it.

## Unverified

No real `wiki` run has been made (a paid run is the owner's to start): the prompts are tested
offline only, in `test/run.sh`.
