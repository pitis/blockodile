---
type: decision
project: blockodile
tags: [autopilot, wiki]
created: 2026-12-15
updated: 2026-12-15
sources: [prompts/wiki.md, prompts/ticket.md, autopilot.sh]
---

# A project's wiki lives in its repository

**Date:** 2026-12-15 · **Status:** decided by the owner on pitis/blockodile#37; the engine and
the CLI built on the PR for #37, the window's Wiki tab waits for the owner's yes on its mock-up.

**Decided:** the wiki is markdown files committed with the code, in the repository, so a PR's
wiki change is part of that PR's diff. Not beside the repository (a separate folder or a host's
wiki).

**Mechanics chosen in the run** (not the owner's): the folder is `docs/wiki/`, its pages
Overview, Architecture (with Modules), Run and test and Decisions, as the ticket's mock-up lists
them. Details: [[wiki/architecture/project-wiki|A project's wiki]].
