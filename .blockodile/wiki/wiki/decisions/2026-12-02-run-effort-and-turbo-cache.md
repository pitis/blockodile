---
type: decision
project: blockodile
tags: [autopilot, runs, settings, turbo]
created: 2026-12-02
updated: 2026-12-03
sources:
  [
    autopilot.sh,
    providers/tickets/jira.sh,
    providers/tickets/github.sh,
    providers/tickets/linear.sh,
    hooks/protect-autopilot.sh,
    apps/desktop/src/settings_view.rs,
    test/run.sh,
    test/fakes/claude,
    config.example.env,
    'https://turborepo.dev/blog/2-8',
    'https://turborepo.dev/docs/core-concepts/caching',
  ]
---

# A kind of run's own effort (2026-12-02)

Status: built.

## `runEffortByKind`

`runEffort` (the owner's: `xhigh`) is every run's effort by default. Fix rounds and bug tickets are
small: a bug run at `xhigh` spent half of its 22 minutes thinking. So `runEffortByKind`
(`RUN_EFFORT_BY_KIND` in config.env) gives a kind its own: `fix=high mention=high`. Kinds are the
items' (`ticket`, `review` of someone else's PR, `fix` for rounds on your own PRs: review findings,
red CI, merge conflicts, `mention`, `findings`) and `bug`: a ticket whose Jira type, or one of whose
GitHub or Linear labels, is Bug (any case). A bug ticket takes `bug`'s, else `ticket`'s; a kind that
isn't listed keeps `runEffort` (`run_effort`).

- **Checked strictly: the value reaches claude's command line.** settings.json's goes through a
  new `settings_shell` kind, `efforts`: a string of space-separated pairs, each a known kind and one
  of Claude Code's five efforts (`claude --help`: low, medium, high, xhigh, max), anchored with
  `\A…\z` (jq's `$` also matches before a final newline); anything else fails the whole read, as
  the other kinds do. The window types it as `Kind::Efforts`, checked the same way. config.env's
  isn't read by jq, so `run_effort` checks each pair again against `EFFORT_PAIR`, logs and leaves
  out a bad one, and `doctor` warns of it. A window test holds the pattern's two copies in
  autopilot.sh to the window's `RUN_KINDS` and `chat::EFFORTS`.
- **Bug detection uses what the providers already return:** the item keeps the `type` it was
  queued with. `list` (and Jira's `show`) give it: Jira's issue type, GitHub's and Linear's labels
  joined by `", "`. GitHub's and Linear's `show` give `type: ""`, so a ticket first queued from a
  link (`run <link>`, the window's ▶ Start on a ticket no scan queued yet) is not seen as a bug and
  runs at `ticket`'s effort; nor is a Bug label added after the ticket was queued. Left as it is
  (smallest change); giving `show` the labels would close the first.

## No shared `TURBO_CACHE_DIR`

One Turbo cache for every run (`TURBO_CACHE_DIR`), so a fresh worktree wouldn't redo every package's
lint, typecheck and tests, was tried and dropped before merging (the owner's go, 2026-12-02): Turbo 2.8+ already shares a clone's `.turbo/cache` with its
linked worktrees (Turbo's 2.8 release notes; measured on 2.11.10, the hooks print "using shared
worktree cache"), and every run makes its worktree with `git -C <clone> worktree add`. On 2.8+ the
variable would only move that shared cache out of the clone, so runs would stop reusing what the
owner's own builds cached. It would help only a repo on Turbo before 2.8.

A gap found on the way, left for a follow-up: `hooks/protect-autopilot.sh` refuses only commands that
write out the state folder's path, so a run's Bash can still write there through `$AUTOPILOT_STATE`,
which is exported.

Editing autopilot.sh trips the guard hashes: approve in the window, or
`./autopilot.sh trust-guards`, after merging.
