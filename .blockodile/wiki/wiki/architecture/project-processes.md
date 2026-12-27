---
type: architecture
project: blockodile
tags: [processes, reviews, desktop, cli]
created: 2026-12-15
updated: 2026-12-27
sources: [apps/cli/rust/src/project.rs, apps/cli/rust/src/processes.rs, apps/cli/rust/src/readiness.rs, integrations/herdr-app/blockodile/settings.js, apps/desktop/src/processes.rs, autopilot.sh]
---

# Project processes

Herdr Settings → Project setup runs `processes preview` locally. It uses the
[[wiki/architecture/readiness|Readiness]] inventory and process import sources to show
missing files and their contents. Suggested root QA checks are optional. Setup leaves
existing files and custom or disabled Wikis alone, and doesn't propose a second Wiki beside one
it finds (an `index.md` with a `log.md`). Guidance Git ignores is never offered, because it may be
private. Linked, very long or unreadable guidance is named in the instructions instead of copied.
QA checks install dependencies first. Cancel discards the selection in memory.

Open draft setup PR sends the selected paths and preview digest to `processes setup`.
The CLI regenerates the preview, checks the origin and default branch paths, then proposes
one tree and commit through GitHub. Wiki additions also check the default branch's
configuration. One setup PR can be open at a time: another try names it. A branch left by a
PR that failed to open is reused if nobody changed it.
Without a GitHub origin, Settings offers local preview only.

The Processes tab reads the selected checkout via `blockodile processes show`. Setup creates
missing guides and configuration under `.blockodile/`. Import is an explicit first step for
projects with existing root guidance. Review and commit the files to share them.
[[wiki/architecture/readiness|Readiness]] checks the configuration and six process guides.

The PR reviewer buttons stage a change to `review.provider` in config.json without a model call.
Processes checks for the installed Claude toolkit and Codex CLI on load. The provider
and each tool can be changed together in one preview. Standard removes just that tool’s
command. Claude is the default. This repository runs Codex `/review` and both Claude skills
(`pr-review-toolkit:review-pr` and `ponytail:ponytail-review`). A skill that didn't run is named
in the review's result. Choosing Both explicitly enables both tools. After merge, Review now or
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
