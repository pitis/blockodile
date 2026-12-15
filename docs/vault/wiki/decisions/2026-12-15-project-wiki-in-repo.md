---
type: decision
project: blockodile
tags: [autopilot, wiki]
created: 2026-12-15
updated: 2026-12-15
sources: [prompts/wiki.md, prompts/ticket.md, autopilot.sh]
---

# A project's wiki lives in its repository

**Date:** 2026-12-15 · **Status:** decided by the owner on pitis/blockodile#37; built on PR #49
(the engine and the CLI, then the autowiki and the window's Wiki tab, whose mock-up the owner
approved).

**Decided:** the wiki is markdown files committed with the code, in the repository, so a PR's
wiki change is part of that PR's diff. Not beside the repository (a separate folder or a host's
wiki).

**Then, on #37:** it is an autowiki: Blockodile writes it on every ticket and nobody keeps it by
hand. Its folder is `docs/wiki` unless the project names another (this repository's: `docs/vault`),
never a second wiki beside an existing one.

**Mechanics chosen in the run** (not the owner's): the command stays `wiki <owner/repo>` (the
folder comes from the per-project setting `wikiDirByRepo`, not an argument); the record is three
flat keys in the index's frontmatter (`generatedCommit`, `generatedBranch`, `generatedAt`); the
check reads the run's own worktrees against `origin/HEAD`. Details:
[[wiki/architecture/project-wiki|A project's wiki]].
