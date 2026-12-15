---
type: architecture
project: blockodile
tags: [processes, reviews, desktop, cli]
created: 2026-12-15
updated: 2026-12-15
sources: [apps/cli/src/project.ts, apps/cli/src/commands/processes.ts, apps/desktop/src/processes.rs, autopilot.sh]
---

# Project processes

The Processes tab reads the selected checkout via `blockodile processes show`. Setup creates
missing guides and configuration under `.blockodile/`. Import is an explicit first step for
projects with existing root guidance. Review and commit the files to share them.
[[wiki/architecture/readiness|Readiness]] checks the configuration and six process guides.

The PR reviewer buttons stage a change to `review.provider` in config.json without a model call.
Processes checks for the installed Claude toolkit and Codex CLI on load. The provider
and each tool can be changed together in one preview. Standard removes just that tool’s
command. Claude is the default. This repository runs only Codex `/review`. Choosing Both explicitly enables both tools. After merge, Review now or
`blockodile findings pitis/blockodile#<number>` uses the shared choice.

GitHub reviews read configuration, instructions and review guidance from the target revision.
Changing them in a pull request affects subsequent reviews after merge. The old review.md
is a fallback. Local approval and cost controls remain in effect. See [[wiki/architecture/auto-review|Auto review]].

The desktop can ask Claude to rewrite a single selected file without tools. The user compares
the result and explicitly opens a draft. The CLI checks the origin and local content, walks the
default branch tree and compares the blob before creating a commit on a new branch. No checkout
or staging changes are needed. Markdown under skills and automations is reference material.
Schedules and installed skills remain local.

[[wiki/architecture/project-wiki|Wiki generation]] uses `.blockodile/wiki/` by default.
A project can disable generation or just ticket updates in config.json.
