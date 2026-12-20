# Blockodile

A local agentic IDE: an agent that works each developer's tickets and reviews on their own Mac,
under a policy that stops what an agent shouldn't do.

## What Blockodile is

Each developer runs **the agent** on their own laptop. It takes their tickets into PRs and reviews
what they're asked to: Autopilot's engine, run through `blockodile`. **Everything runs on the
developer's Mac.** **The default policy** (core's
`DEFAULT_POLICY`: secrets blocked, an ask nobody can answer blocked) plus this Mac's
`~/.blockodile/rules.json` (stricter only) governs it and every other coding agent, enforced
locally by the hook, which logs its asks, warns and blocks on the Mac. Built: shared logic in
`@blockodile/core` (policy evaluators, secret scanning), the `blockodile` CLI (hooks, `apply`, and
the agent's commands), steering by comments (`talk`), the desktop window and the browser
extension, installing without `sudo` (an opt-in Lock behind the admin password), and the Homebrew
cask (`brew install pitis/tap/blockodile`: the app carries the CLI and the engine; unsigned, and
nothing is released yet). **Next**
(`docs/superpowers/specs/2026-12-02-local-agentic-ide-design.md`): the first release, on the
owner's go, once Install works with Homebrew's Node
(`.blockodile/wiki/wiki/decisions/2026-12-06-brew-install.md`).

**This repo is `pitis/blockodile`, the product's home.**
Blockodile builds itself: a ticket here can be ▶ Started in the window like any other, in a clone
under Autopilot's workspace. Autopilot, the shell engine that works your
tickets with Claude Code and reviews with the project’s selected reviewers, stays at the root (`autopilot.sh`,
`providers/`, `prompts/`, `hooks/`, `test/run.sh`; its own README is `README.md`).
The pnpm monorepo (`apps/`, `packages/`) sits beside it. Prettier skips Autopilot's files, and
editing them trips its guard hashes (Approve in the window, or `./autopilot.sh trust-guards`). Autopilot runs each item in
a tab of its Herdr session; the desktop window (`apps/desktop`) shows them. Each run carries the policy hook in its own
`--settings`; a run waits only where the installed CLI (asked by its path) is missing, older, or can't read
`rules.json`, or under `lockHooks`. Your own sessions get the hook from `blockodile apply`; without it you're warned. Approving a held item takes a click in a macOS dialog. Under `talk: comments` a held
item of yours gets a note on its ticket or PR, and your next reply there resumes it (README, "Steering by comments"). `blockodile apply`
installs the engine in `<install dir>/lib/agent/`; installed, it keeps your config in
`~/.config/blockodile/config.env` and its state in `~/.local/state/blockodile/` (a repo copy keeps them beside
itself), and the window drives it when it's there, else the copy its own app bundle carries (whose runs wait for an install; a window run from a checkout: that checkout's). The window is an optional viewer.

- **The website** (`apps/web`, Next.js static export, the one React app): blockodile.app's
  one page, a scroll film in the desktop window (the IDE) of an agent stopped by the default policy
  and your own rules, with the Rules panel open; every call to action links to the GitHub repo.
  Its words reuse the
  CLI's own strings and its IDE follows `apps/desktop`'s look: change them together. Live on
  Cloudflare (Workers static assets; Cloudflare also runs the domain's DNS);
  `pnpm --filter @blockodile/web run deploy` publishes it by hand.
  Details: `.blockodile/wiki/wiki/architecture/website.md`.
- **The browser extension** (`apps/extension`, WXT + Vue + heroui-vue, Chrome MV3): the menu bar
  panel in the toolbar (badge and popup), nothing on web pages. The popup is built from heroui-vue's
  own components at HeroUI's own look, its only theme change the lime `--accent` (and its foreground). Its only
  channel is Chrome's native messaging to `blockodile` (one message per process, a reply under
  1 MiB), whose host `blockodile apply` registers in
  `~/Library/Application Support/Google/Chrome/NativeMessagingHosts/`. Permissions exactly `nativeMessaging`, `storage`,
  `alarms`: widening them disables the installed extension until it's approved again. Loaded
  unpacked from the folder Settings → Browser extension shows; the app bundle carries the build.
  The ID is pinned; its key stays outside the repo. Details: `.blockodile/wiki/wiki/architecture/extension.md`.
- **Enforcement points**: each agent has a blocking pre-action hook, which `apply` merges into
  its own settings; the Lock (`sudo blockodile apply --lock`) writes native managed settings instead. Claude Code is recorded and
  dogfooded; Codex, Gemini CLI (best effort: env vars and users can disable hooks) and Cursor
  (hooks only) are written from the vendors' docs and untested.
- **The decision log** (`~/.blockodile/decisions.jsonl`) keeps only `ask`, `warn` and `block`,
  never `allow`, and never the command, file or prompt text; the Rules panel and the chat read it.
- **The CLI** (`apps/cli`): `status [--json]`, `apply [--off]`, `sudo apply --lock | --unlock`, `hook <agent> <event>`,
  `processes [show|init|import|propose] [folder]` (project guidance in `.blockodile/`),
  `readiness [<folder>] [--json] [--last]` (a repository scored from its files, `.blockodile/wiki/wiki/architecture/readiness.md`);
  the agent's `start`, `approve`, `reply`,
  `continue`, `retry`, `skip`, `cancel`, `pause`, `resume`, `tail`, `usage`, `disk`, `wiki`, `automation` (each the installed engine's own,
  `start` its `run`) and `agent install [--from <folder>] | uninstall | doctor | trust`. Test overrides: `BLOCKODILE_HOME` (state
  dir) and `BLOCKODILE_ROOT` (prefix for every system path `apply` writes); the installed
  wrapper runs the hook with an allowlisted env, so neither reaches it. **The hook fails
  closed: exit 2, never 1** (exit 1, a timeout and a missing command are all an allow in every
  agent). Installed into your own folder: `~/Library/Application Support/Blockodile/` (macOS) or
  `~/.local/share/blockodile/`; the Lock's copy is root-owned, in `/Library/Application Support/Blockodile/`
  or `/opt/blockodile/`. Dogfood without sudo: build, set `BLOCKODILE_HOME` (a `rules.json` there),
  then `claude -p --settings <file>` with a `PreToolUse` hook running the built bundle (same
  env). Details and traps: `.blockodile/wiki/wiki/architecture/cli.md`.
- Details, traps and open owner decisions: `.blockodile/wiki/wiki/architecture/ai-governance.md`.

## Working principles

1. **Don't assume. Don't hide confusion. Surface tradeoffs.**
2. **Minimum code that solves the problem. Nothing speculative.**
3. **Touch only what you must. Clean up only your own mess.**
4. **Define success criteria. Loop until verified.**

## Ticket flow

A ticket pasted in chat — a GitHub Projects card link or an issue link — **is the instruction
to run this whole flow, end to end, without asking whether to start.** Stop and ask only for
product decisions the ticket does not answer (pricing, copy promises, abuse limits), never for
mechanics.

1. Read the ticket fully. Check for an existing PR and branch (`gh pr list --state all`).
2. Work in **a worktree**, never by switching branches in the main checkout (other sessions
   share it). New work: `make worktree name=<slug> branch=<type>/<slug>` (`feat/`, `fix/`,
   `chore/`, `perf/`; named right from the start — a PR's branch cannot be renamed); add
   `base=origin/<branch>` to stack on an open PR. An existing branch: its worktree, then
   **`make update` before writing code**. Move the card to In progress.
3. Implement test-first. A test proves a fix only if it failed before the fix.
4. Verify: `pnpm format && make check`, then check the change where it shows: the window
   (`make desktop`), the CLI with `BLOCKODILE_HOME` set to a scratch folder, or the website
   (below).
5. Update the vault on this branch (.blockodile/wiki/CLAUDE.md).
6. Push and open the PR: `gh pr create`. Title: the effect in a plain sentence. Body: what
   changed, why, how it was tested, any deploy step, the ticket. Move the card to In review.
7. Run one review per ticket. If Blockodile reviewed the patch before publication, use that report and skip the PR review trigger. Otherwise, right after opening the PR, use Blockodile’s Review now action
   or `blockodile findings pitis/blockodile#<number>`. Use the reviewers and process configured
   on the target branch. Verify the resulting findings against the PR’s own diff
   (`git diff origin/main...HEAD`, or the parent branch for a stacked PR). Fix every Critical and Important
   finding on the same branch without waiting, re-run the checks, push, and post one PR comment
   listing each finding and its fix; declining a finding is a stated ruling, not silence. A
   finding that needs a product decision stays unfixed and goes to the owner. Then report the
   same in chat. The PR is ready for the owner only after this step.
8. **Merge only on the owner's go**, and only a fresh head (below, "Before a merge").

## Worktrees

- `make worktree` creates `worktrees/<PR number>--<slug>` from the latest `origin/main` (the
  number is the branch's PR if it has one, else the next free number) and runs `pnpm install`. A worktree
  made any other way: run `make worktree-setup` first (without its own `node_modules`, Node
  resolves the main checkout's and tests run against `main`'s deps).
- `make update` merges `origin/main` (or the stacked base) into the branch and syncs deps; on a
  conflict it changes nothing and prints the `git merge` to run.
- Remove a worktree with `git worktree remove` once its PR is merged or closed (check
  `git status` there first).

## Local

The website: `pnpm --filter @blockodile/web dev`, at
`http://localhost:32569`.

## Git

- **Never `--no-verify`.** Keep the husky hooks (`quality:check`) and run `make check` before every
  push. GitHub Actions also checks pull requests and pushes to main on macOS. Fix the cause or stop and ask.
- **Never force-push, never rebase a pushed branch.** To catch up: `git fetch origin main &&
git merge origin/main`. Same for `commit --amend` or `reset --hard` on pushed commits.
- One feature = one PR; review fixes go on the same branch.
- **Before a merge, sync with the target's actual tip** (#71: #67 conflicted in the wiki's
  `log.md` after #70 merged, while GitHub still showed #67's old base commit, and a PR GitHub calls
  mergeable can still be behind). `git fetch origin`, then compare the PR's head with the remote
  target ref itself (`git rev-list --count HEAD..origin/<base>`: `main`, or the stacked base),
  never the PR page's cached base or its mergeability. Behind: `make update` in the PR's own
  worktree, resolve conflicts there keeping both sides (appended logs keep every entry), rerun
  `make check`, push normally, review the new head, then check freshness again before the merge.
  Never rewrite published history. The window's Merge does the same check
  (`.blockodile/wiki/wiki/architecture/sync-before-merge.md`).
- No AI attribution anywhere (no `Co-Authored-By`, no "Generated with").
- Screenshots and test evidence stay out of the repo.
- **Before/after screenshots in every PR that changes the UI:** the same states from `origin/main` and the
  branch, as a `| Before | After |` table: `gh pr comment <n> --body-file body.md --attach ./before-01.png
--attach ./after-01.png`. The desktop window needs Screen Recording for whatever runs the command: without it,
  the PR says it wasn't captured.

## Stack rules

| Area            | Choice                                                                                               |
| --------------- | ---------------------------------------------------------------------------------------------------- |
| Package manager | pnpm 12, the current release pinned exactly in `"packageManager"`, workspaces `apps/*`, `packages/*` |
| Monorepo        | Turborepo: `build`, `dev`, `lint`, `typecheck`, `test`                                               |
| Runtime         | Node 24 (`engines` + `.nvmrc`), ESM everywhere (`"type": "module"`, `.js` import specifiers)         |
| Language        | TypeScript `~6.0`                                                                                    |
| Validation      | Zod 4                                                                                                |
| Dates           | **Luxon only**, everywhere, tests included                                                           |
| Website         | Next.js 16 static export (`apps/web`), React 19; linted by the root config                           |
| Window          | Rust + GPUI (`apps/desktop`)                                                                         |
| Extension       | WXT + Vue 3 + heroui-vue (`apps/extension`), Chrome MV3                                              |
| Styling         | Tailwind 4                                                                                           |
| Tests           | Vitest; the engine's `test/run.sh`; the window's `cargo test`                                        |
| Quality         | ESLint flat config, Prettier, husky hooks                                                            |

### Luxon only

Enforced by ESLint in the root config, not by review:

- `no-restricted-imports`: `date-fns`, `dayjs`, `moment`, `moment-timezone` → "Use luxon."
- `no-restricted-syntax`: `.getTime()` calls, `Date.now()`, and any variable named `*_MS`.

Use `DateTime`, `Duration`, `Interval`; write ISO strings (`DateTime.now().toISO()`, as the
decision log does). In tests, freeze time with `Settings.now = () => fixed.toMillis()`
and restore the saved original afterwards (assigning `() => DateTime.now().toMillis()`
recurses forever).

## Commands

`pnpm dev` · `pnpm quality:check` · `make check` (all of the gate: `test/run.sh`, the window's
tests when it or the engine changed, quality:check) · `make desktop` · `make app` (the window in
/Applications, from the main checkout) · `make release` (by hand, from `main`: the app onto GitHub
Releases and its cask into `pitis/homebrew-tap`; `make release-dry` builds both and uploads
nothing).

## Traps

### Tooling

- **pnpm 12 fails the install on any unapproved build script** (`ERR_PNPM_IGNORED_BUILDS`).
  `onlyBuiltDependencies` is no longer read: use the `allowBuilds:` map in
  `pnpm-workspace.yaml`.
- **TypeScript 7 has no compiler API**: stay on 6.

### Process

- **Merged is not deployed**: nothing deploys on merge yet; never call something live because
  it merged.

## Keeping the docs current

`.blockodile/wiki/` is part of the work (see .blockodile/wiki/CLAUDE.md). A Stop hook blocks once per
branch when code changed and the vault did not: update it, or say why no update is needed.
