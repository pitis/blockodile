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
    apps/cli/src/commands/agent.ts,
    apps/cli/src/main.ts,
    test/run.sh,
  ]
---

# A project's wiki

Each project gets a living wiki of its repository, written by a run and kept current by every
ticket run's PR (pitis/blockodile#37). It lives **in the repository**, in `docs/wiki/`, as
markdown committed with the code, so a PR's wiki change is part of that PR's diff
([[wiki/decisions/2026-12-15-project-wiki-in-repo|the owner's decision]]).

## The pages

`prompts/wiki.md` asks for these, each starting with a `# <title>` line (the Wiki tab's list):

| File                              | Page         | What it holds                                                          |
| --------------------------------- | ------------ | ---------------------------------------------------------------------- |
| `docs/wiki/overview.md`           | Overview     | what the project is, its main parts, links to the other pages          |
| `docs/wiki/architecture.md`       | Architecture | how the parts fit, then **Modules**: each module's path and job        |
| `docs/wiki/modules/<name>.md`     | (a module)   | only for a module that needs more than a few lines                     |
| `docs/wiki/run-and-test.md`       | Run and test | install, run, build, test and check, as the repo really does them      |
| `docs/wiki/decisions.md`          | Decisions    | decisions the code and history show, with why where known              |

Every claim names its source file; anything unsure is **unverified**. The run changes nothing
outside `docs/wiki/`.

## The first wiki: `wiki <owner/repo>`

- `autopilot.sh wiki <owner/repo>` (or `blockodile wiki <owner/repo>`, the installed engine's
  own) queues `wiki-<owner>-<repo>`, kind `wiki`, `manual: true`: it starts as you asked even
  with Autopilot off. A project in `REPOS` only (any, with `REPOS` empty); one at a time per
  project (queued, running, paused or blocked refuses another, and so does a session you took
  over); a done or failed one is queued again, to bring the wiki current.
- It runs in **the tickets' lane** (`lane_of ticket` and `lane_of wiki` are the same filter), so
  `MAX_TICKETS` caps both and `dispatch ticket` starts it.
- Its effort and model: `wiki=` in `runEffortByKind` / `runModelByKind`, else `runEffort` /
  `runModel` (a `ticket=` pair doesn't reach it).
- Its text is Autopilot's own line ("Write or bring current the wiki of …"): nothing to screen,
  as a CI or conflict round's. It moves no ticket and posts no note.
- The run makes a worktree `.worktrees/wiki-<owner>-<repo>` on `BRANCH_PREFIX` + its id +
  `-pages` (so `enqueue_heads` starts no CI or conflict round on it while the run is not over), writes
  the pages, opens a PR titled `Wiki: the project's wiki in docs/wiki`, reviews its pages once
  against the code and asks `REVIEWERS`. A wiki that is there already is brought current.
- A run may not start one (a paid run is the owner's to start): `Bash(*autopilot.sh wiki*)` and
  `Bash(*blockodile wiki*)` are in `DENIED_TOOLS`, and `hooks/protect-autopilot.sh` refuses
  `wiki` after either name as it refuses `run` and `start`. **Trap:** so a run's command or PR
  body that names the command that way is refused too; say "the wiki command" instead.

## Kept current by every ticket run

`prompts/ticket.md` step 3: if the repository has `docs/wiki/`, the run updates in the same PR
the pages about what its change touched (a module, how it's run or tested, a decision it makes),
and only what changed. A repository without a wiki is untouched. Fix rounds, CI and conflict
rounds don't touch the wiki (**not asked**; add it to `prompts/fix.md` if pages drift).

## Not yet

- **The window's Wiki tab** (beside Board and Chat; "No wiki yet." · **Write it** for a project
  without one) waits for the owner's yes on the mock-up in #37. The window shows a `wiki` item as
  a ticket-lane item already (`Item::noun` is "ticket" for any other kind).
- Done-when's "a first wiki generated for a test repo" needs a real run, not the offline tests:
  **unverified** until one runs.
