---
type: architecture
project: blockodile
tags: [desktop, git, github, gh]
created: 2026-11-02
updated: 2026-12-03
sources:
  [
    apps/desktop/src/branch.rs,
    apps/desktop/src/branch_view.rs,
    apps/desktop/src/board.rs,
    apps/desktop/src/main.rs,
  ]
---

# The title bar's session chips

ThinkRail's title bar, at the owner's request (2026-11-02): after the logo, **the selected
session's Project, Workspace, Branch, Remote and Pull request, each one click from its next step.**
Each is a column, its name small and dim over its value (the branch with a branch icon,
In sync with a check, a found PR as a pill tinted its colour: "PR #n ✓"), as in ThinkRail's
picture; the bar is 46 px. On its right: what went wrong reading Herdr or Autopilot (red), a search
icon (⌘K) and a gear (Settings). Autopilot's state, its switch and Start copied ticket are at the
top of [[wiki/architecture/desktop-queue|the Queue page]]. It isn't in blockodile.dev's docs. Every click also has a ⌘K row (kind "Git"), and every chip says on hover
what a click does.

**A picked ticket has chips of its own** (`item_chips`): **Project** (the one whose repository
it is in, [[wiki/architecture/desktop-sidebar|the sidebar]]'s rule; its folder in Finder), **Ticket**
(its label; the browser), **Branch** (its run's first worktree's, while it runs and after; copies the
name) and **Pull request** (`model::pr_chip`, tested; the browser):

- `PR #n` in lime for a finished run's open one, bright for a run that stopped short (only a
  finished run's is checked for having ended), `PR #n +1` when its run named more;
- dim with "merged" or "closed", as the step line has it: nothing waits on anyone;
- "Not opened yet" while it works, "None reported" once it finished naming none.

A review or a fix round has Project and Pull request, which says "merged" or "closed" once it is
over. Their links open only as web links (`open_web`: a run can write the record). They are the
run's, read from its record: with a ticket picked no git or gh is read
(`session_dir`), and there are no steps to click through (push, pull, create the PR are a
session's). ⌘K's Git rows are then the chips' own: Open ticket, Copy branch, Open pull request.
On screen **unverified**.

| Chip      | Shows                                                         | Click                                                                         |
| --------- | ------------------------------------------------------------- | ----------------------------------------------------------------------------- |
| Project   | the herdr project's name                                      | its folder in Finder (as ⌘K's Show in folder)                                 |
| Workspace | the session's folder: its terminal's `cwd` (a worktree's)     | copies the path                                                               |
| Branch    | `<branch>`; Detached; No git (why on hover)                   | copies the name                                                               |
| Remote    | Not pushed · Publish, In sync, ↑n · Push, ↓n · Pull, diverged | `git push -u origin HEAD`, `git fetch`, `git push`, `git pull --ff-only`      |
| PR        | `PR #n` with ✓, ✗ n or … for its checks; draft, merged, closed | opens it (its checks page when one failed); none yet: Create PR (`open_pr`)   |

- **What's read, and when** (`branch::read_git`, `read_pr`, off the UI thread): `git
  --no-optional-locks status --porcelain=v2 --branch --untracked-files=no` (its header lines; no
  index lock, so an agent's commit isn't refused) every 5 s and when the selection changes;
  `gh pr view --json number,url,state,isDraft,statusCheckRollup` when the branch changes and each
  minute, in a job of its own (a slow or stuck gh never holds the git chips). After a step both
  are read again; a forced read asked while one runs follows it, and a result for a session not
  on screen is dropped. gh finds a branch's merged and closed PRs too.
- **Only an upstream of its own name counts** (`parse_status`): `make worktree` branches from
  `origin/main`, so git sets a new branch to track main until its first `push -u`. Read as is, the
  chip would show main's ahead and behind and offer a `git push` that git refuses (`push.default`
  simple) or, with `push.default=upstream`, that pushes to main. Such a branch reads Not pushed,
  and Publish sets its own upstream.
- **Ahead and behind are as of the last fetch**: nothing fetches on its own (it would write to
  the agent's repository and use the network every few seconds). In sync's click fetches.
- **No one-click step** where it would surprise: diverged (merge or rebase in the terminal), an
  upstream that's gone (a merged PR's deleted branch: pushing would make it again), detached, and
  **Push or Publish on the default branch** (`origin/HEAD`, else main or master): commits reach it
  through a PR (pull and fetch still work; a cautious default, the owner's to reverse). A default branch gets no PR chip.
- **Create PR is the board's Open PR** (`board::open_pr`, shared): the PR gh finds, else the
  branch pushed and `gh pr create --fill`, onto the branch a board task was cut from, else the
  repository's default; its task keeps the link, as the board's does (Merge needs it). A branch
  with no commits since that base is refused before anything is pushed (gh would refuse it after
  the push, leaving an empty branch on origin), on the board too. A stack's parent isn't known
  outside the board: its PR goes to the default branch. Only https links are opened
  (`board::pr_url`).
- **One step at a time**; the chip of the session it runs in says Pushing…, Pulling… meanwhile, and the footer says how it
  went (git's last error line when it failed). ⌘K asks ↵ twice for every step but Fetch and Open
  PR (`Step::risky`): ⌘K is also a terminal's "clear".
- **Pushes run the repository's hooks** (never `--no-verify`): in this repository the pre-push
  hook runs `quality:check`, so Pushing… can take minutes.

Tested: the status and gh parsers (a branch made from main, drafts' checks), each remote state's
step (none to push the default branch), publish then push against a real bare repository
(`branch.rs`), and Open PR pushing nothing without commits (`board.rs`). On screen **unverified**.
