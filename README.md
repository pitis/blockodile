# Blockodile

Manage coding agents in Herdr on macOS. **Board** shows tracker tickets, **Queue** tracks agent
runs, and **Reviews** lets you inspect pull requests, run QA and confirm a merge. Autopilot
keeps working when you close the tab. The CLI, agent, policy hooks and Chrome extension share
the same local installation.

The policy hook checks tool calls against the default policy and your rules in
`~/.blockodile/rules.json`. Use `sudo blockodile apply --lock` for the optional administrator lock.

## Run in Herdr

On macOS with Git, Herdr, jq, Bash 4.4+, Rust ([rustup](https://rustup.rs)) and the Xcode command line tools
installed, clone this repository and run

```sh
make herdr-app
```

This installs the native tab in `~/.config/herdr-app/mods/blockodile`. For terminal use alone,
run `make terminal` instead. Both targets build the
CLI and the PR helper, both Rust programs that need no Node, and run `blockodile apply` to install the agent and policy hooks. Put `~/.local/bin` on PATH.
Existing installations keep their state and configuration.

On a new installation, copy `config.example.env` to `~/.config/blockodile/config.env` with
mode 600, configure your tracker, code host and repositories, then review the config and
run `blockodile agent install` to trust the initial files and enable scheduled ticks.
Use `blockodile herdr doctor` and `blockodile herdr clone` to check and prepare the repositories.

To update, run `blockodile update`. It downloads `main` from GitHub into a new folder, builds and installs it, and
asks for no approval: it is what was merged. It installs nothing while something still waits for your approval, while
an item runs, or when GitHub can't be reached or the build fails. Reload Herdr afterwards. An install from
before the CLI was Rust updates itself with its old updater, which asks once: approve the change, and the ones after ask nothing.
Installing from a checkout (`make herdr-app`), such as a branch you are trying, still asks you to approve the changed
files: **Approve** in the Queue, or `blockodile herdr guards`.

### Herdr on Mac

Reload Herdr and use **Search or run** (Shift-Command-P) → **Blockodile Queue** in a project
space. The tab uses the GitHub origin of the current checkout or the single checkout it can
identify among the space's terminals. Add the repository to Blockodile first. Switch between
Queue, Board, Reviews, Readiness, Wiki and Settings from the tab. Readiness shows the last
report and can run a fresh check. Wiki reads the configured folder in the active checkout (default `.blockodile/wiki`).
Choose AutoWiki to review update options. Settings manages models, operation providers, local review instructions and QA checks.
Dragging a ticket in Queue changes priority immediately.
Board asks before moving a tracker card. Review actions check the PR revisions again on confirmation.

### Terminal

Run **`blockodile herdr`** from a terminal to open the Blockodile workspace in the engine's
Herdr session. From inside another Herdr session the command prints how to attach from a
separate terminal. Reopening restores missing tabs. Each tab accepts `help`, `/text` to filter,
`/` to clear, `[` and `]` for pages, Enter to reload and `q` to close that tab. Closing a tab
leaves workers running.

| Tab | Example commands |
| --- | --- |
| Board | `ticket-text @1`, `move @1 In Review`, `add @1` |
| Queue | `show @1`, `focus @1`, `pause @1`, `retry @1`, `start @1`, `order @1 up`, `reply @1` |
| Reviews | `diff @1`, `findings @1`, `report @1`, `fix-pr @1`, `sync @1`, `ready @1`, `qa @1`, `merge @1` |

`@1` means the first visible row. Reviews shows PRs followed by review and fix jobs, which use
queue commands. Queue and Reviews reread the local state every six seconds while the prompt is
empty. Board reads the tracker on open and reload. `scan` discovers work. `refresh` updates PRs
and can start work when Autopilot is on. `pause` and `resume` control scheduling. Use
`settings`, `config`, `rules` or `projects` to open the shared files in `$EDITOR` (default
`vi`). The editor setting must name an executable. Review guard changes with `guards`.
Keep macOS approval dialogs enabled for held items and guard changes.

From a shell, prefix commands with `blockodile herdr` and use full item IDs, links or
`owner/repo#number` instead of row numbers. For example, `blockodile herdr queue --json`.
GitHub QA runs the PR's code locally. Ready, QA and merge require interactive confirmation of
the exact head and macOS approval. These three commands use the owner's standard configuration
and state paths and refuse alternate paths. Other tab actions inherit the selected config,
state and settings. A stale PR needs `sync` before merging.

## Chrome extension

After installing the CLI, with Node 24 and pnpm, run `pnpm install --frozen-lockfile` and
`pnpm --filter @blockodile/extension build`. Open
`chrome://extensions`, enable Developer mode, choose **Load unpacked** and select
`apps/extension/.output/chrome-mv3` in this checkout. Keep the folder in place.
Rebuild and click **Reload** after updates. The local native messaging host is registered
by `blockodile apply`. **Open in Herdr** prepares the terminal workspace. Attach with
`blockodile herdr` if the session isn't visible.

## Autopilot

Autopilot picks up your tickets and review requests and works each one in its own headless
[Claude Code](https://docs.claude.com/en/docs/claude-code) session: it reads the ticket, makes a worktree,
writes the change with tests, opens the pull request and asks for reviewers. It also reviews the pull requests
people ask you to review. You approve what it flags, answer what it can't decide, and merge.

Tickets come from **Jira, Linear or GitHub (issues or a Projects board)**, each project its own
(`TRACKER_BY_REPO`) or the Mac's one (`TICKETS`); Jira works through
Claude Code's own Atlassian connection when no token is set. Code lives on **GitHub, GitLab,
Gitea/Forgejo or Bitbucket Cloud**. Everything else is plain bash, `jq` and [Herdr](https://herdr.dev).

## How it works

```
every few minutes (launchd / cron)
  └─ tick: tickets provider "list" + code host "review-requests" and "mentions" → queue (one JSON record per item)
       └─ dispatch, up to MAX_TICKETS + MAX_REVIEWS at once (fix rounds on your PRs count as reviews), each in its own Herdr tab:
            1. read the ticket or PR text (provider "show" / "pr-text")
            2. screen it: a regex, then a small model call; anything suspicious waits for your approval
            3. move the ticket to "In Progress"
            4. claude -p with prompts/ticket.md or prompts/review.md (the text goes in as data); a ticket run first
               reads the ticket against the code, and an unclear one stops before any work with its questions
            5. the run's last line says DONE <PR url> | BLOCKED <question> | BEHIND <PR url> — <what moved> | FAILED <reason>
            6. DONE → ticket to "In Review" + PR linked on it; BLOCKED → the question posted on the ticket (a ticket's
               questions before it started, every one, numbered: you answer them in its text, then Start again);
               BEHIND → a notification and a Needs you item, and Continue merges main and tests again
```

Once a ticket's PRs of mine are merged (none still open), Autopilot moves it on to the tracker's merged status
(`JIRA_MERGED_STATUS`, `LINEAR_MERGED_STATUS`, `GITHUB_MERGED_STATUS` for a Projects card; unset, a Projects card goes
to Done and a Jira or Linear ticket stays): only from
its start or review status, never a Jira epic. On each tick or Refresh, Blockodile checks the ticket key in
the PR title (`KEY: …` or `[KEY] …`) and the closed issues that GitHub links to the merged PR
in the same repository. Each PR and ticket pair is checked independently. The first check looks
back seven days and later checks include the day before the last check.

GitHub Projects also gets a check without a date or author limit. On startup, refresh and
each minute in Herdr, or with `blockodile herdr reconcile`, Blockodile checks the closing PRs
of active project cards in configured repositories. A completed issue moves to Done after all
linked PRs have merged in that repository. A failed update retries on the next check.
This check also runs on paused ticks and never starts queued work.

A held run whose ticket was closed some other way leaves the queue by itself, marked "Ticket closed", with Autopilot
off too. A handoff, blocked or failed run with a pull request of its own follows that instead. The worktree stays. Jira without a token is asked only on Refresh, or while Autopilot is on.

On Board, open a failed card to inspect its exact run in Queue. Use **Ticket details** for
the discussion and workflow. **Back to ticket** returns from Reviews, Wiki or Settings.
Review again and merge both require confirmation in Reviews.

Runs never merge or deploy. Each project keeps new worktrees under `<project>/.blockodile/worktrees/`.
Blockodile matches the repository to a saved project folder by its Git origin. If there is no unique
match, it uses `$WORKSPACE/<repo>` (default `~/autopilot-workspace/<repo>`) as the fallback checkout.
Runs fetch Git history there or in the matching project, leaving your checked-out branch and files alone.
Run `./autopilot.sh doctor` to see each path and warnings for repos that still need `WORKSPACE`.
Once every repo has a unique project folder outside it, finish or clean up old worktrees and
save any local work before deleting the fallback workspace.
Before a manual ticket start, resume, retry or QA run, Herdr shows available space and estimates
demand from existing build outputs and dependencies in the open project. When the estimate would
leave less than 1 GiB free, choose **Postpone**, **Review cleanup** or proceed. With no estimate,
the warning uses 1 GiB of free space. This advice does not change automatic runs.

On macOS, `make check` and `make terminal` can reuse compatible Cargo dependencies across worktrees
using APFS clones. Each checkout builds its own helper and tests. The disposable snapshots live in
`~/Library/Caches/Blockodile/cargo`. A custom Cargo target directory opts out.

In Herdr, open **Settings → Cleanup** for a project. Every project starts in **Preview only**,
including projects that previously cleaned up automatically. To resume automatic cleanup on
this Mac, choose **Automatically remove safe worktrees**, save and approve the settings.
Scans and `ended` checks still track merges while paused. After all of a run's PRs merge,
each repository follows its own setting.

Refresh the preview to see why a worktree was kept or confirm removal of one safe worktree.
Blockodile rechecks the merge and local work before removal. Offline checks, unpushed commits,
local edits and active takeovers keep the folder. Branches, tracker records and logs stay intact.
For a disconnected takeover or stopped worker, choose **Open in Queue** to inspect the run.

For Codex tickets, **Workflow → Development** selects the implementation worker and the model for
ticket screening and review classification. GPT-6 Luna at low effort handles those short tasks by
default. Select **Same as implementation** to use the worker model instead. Codex searches and edits the ticket
worktree directly in one session, including review fixes and compiler repairs. Use a Codex CLI
that supports custom filesystem permissions. The worker denies network access to shell commands
and keeps Git metadata and protected files out of reach. Blockodile validates the resulting
changes before independent review and runs the project checks before publishing a draft.
Formatting, checks and in-tree Git hooks run in an offline Codex sandbox with a private home.
Install the project's toolchains and cache its dependencies before enabling draft delivery.
The terminal reports progress without printing the raw ticket or source text.

A run thinks at `runEffort`, or at its kind's own in `runEffortByKind` (`fix=high mention=high`; `bug` is a ticket typed or labelled Bug): fix rounds and bug tickets are small, so they don't need a new ticket's effort. Its model is `runModel`, or its kind's own in `runModelByKind`, the same way (`ci` is a red CI's fix round, checked before `fix`; `wiki` a project's wiki run). By default a CI round and a mention run on Sonnet, cheaper and faster (`ci=sonnet mention=sonnet`); `""` puts every run on `runModel`.

A run has 30 minutes (`runMinutes`, 0 for no limit, and `runMinutesByRepo` for a project's own: `owner/repo=60 ABC=45`). At the limit it's stopped, and gets 5 minutes to push what it has and say what's left: the item fails with that, and Continue gives it another round. A run checks and reviews only what its change touches, once, and the PR says what it left out. Where its PR gets a review by itself (below), the skills chosen for the project run there; where it doesn't, they are for just before merge.

A PR that changes what a person can see gets before and after screenshots, posted with `gh pr comment --attach` and never committed, unless you switch `prScreenshots` off. A run that can't capture something says so in the PR.

A review, and a ticket run's review of its own diff, also follows your rules: `reviewRules` for every project and `reviewRulesByRepo` for a project's own (`owner/repo: no debug logs | ABC: every fix has a test`), on top of a repository's own `CLAUDE.md`, `AGENTS.md` or `CONTRIBUTING.md`.

A PR that a ticket's run opened is reviewed by itself, and again whenever its branch gets new commits. Only one of Autopilot's own: on GitHub (only GitHub, for now), in a repository of `REPOS` or the ticket's own, opened by you, on a branch that starts with `BRANCH_PREFIX` (with none set, no PR is), not from a fork, not a draft. Any other PR a run names gets no review by itself and no fix round. The ticket's run is told which of the two it is: where a review follows it runs no review suite or skill of its own, and where none does it says in the PR that only its own review of the diff ran. Nothing of it is posted as a review, and a clean one never approves or merges: that stays yours.

- **Two passes.** The run lists candidates, then checks each one again in the same session, and each earlier finding it calls fixed; only what it kept is a finding, and a second pass that didn't answer fails the review. The two share the run's time limit. The first review reads the whole diff, a later one only what the branch's own commits changed since the last (not what a merge of the default branch brought in; the whole diff again after a rebase). No finding is listed twice: not in the same words, and not in other words on the same file within 3 lines of an earlier one that is still open or that you dismissed. So one you dismissed stays dismissed, and an earlier one is closed only when the review confirms its fix. What that can't tell: a finding whose lines moved further and that is worded anew comes back, and a new bug right beside an open or dismissed one is taken for it.
- **A review that didn't finish** (it failed, ran out of time, was held for your Approve, or its answer couldn't be read) is said at the top of the PR's summary, with the head it was of: what is listed under it is an earlier head's. That head is tried once more at the next check, then waits for new commits or Review again.
- **Priorities.** Each finding is P0 (must not merge), P1 (a real bug) or P2 (worth fixing); `reviewPriority` is the lowest one kept (`P2` by default).
- **Fixes.** The findings start a fix round on the PR's branch with no click (`prompts/fix-findings.md`), one round per review and `reviewRounds` at most (2 by default; 0, or a value that isn't a number, only lists them). The findings are screened first, as any text a run acts on: one that trips the screen holds the round for your Approve (the screen's patterns match plain words such as `.env`, `sudo ` and `DROP TABLE`, so a finding that names one waits for you). A round that pushed nothing fixed nothing, whatever it says, and the summary says so. A reviewer's fix round that failed is never written over by a round on the findings: they wait. After the last round what is left stays listed for you, each with why. With Autopilot off, the PR of a ticket you started by hand (▶ Start) still gets its review and its rounds, as the ticket got its run; any other waits until Autopilot is on.
- **The summary.** One comment on the PR, edited in place: the verdict, what the PR changes, the chosen skills that didn't run, and each finding with its priority and what became of it (40 at most, the open ones first, with how many more there are). It is posted as you, in the run's words: each cut to one line, `@name` broken so nobody is notified, and whatever has a secret's shape (the hook's scanner's patterns) replaced by `[REDACTED]`, in the kept findings too. It is written again whenever it no longer says what is so (a fix round held or dead, a finding you dismissed), and a post that failed is tried again at each check; only a comment GitHub says is gone gets a new one.
- **Its rules.** Reviews combine `reviewRules`, `reviewRulesByRepo`, and the project's `.blockodile/instructions.md` and `.blockodile/processes/review.md` (legacy fallback `.blockodile/review.md`). Autopilot reads up to 8,000 bytes per file from the PR's target revision. Missing files are optional. A failed read stops the review. Guidance can add things to flag, but cannot override policy or engine instructions.
- **Screening.** Pattern checks cover PR text and project guidance. When GitHub confirms the target is the current default branch tip, the model checks the PR text alone for instructions. Other targets and unverified revisions keep the combined check. Both review passes still receive the project guidance.
- **Skills and focus.** Project settings list installed Claude Code skills for `reviewSkillsByRepo` (for example `owner/repo=review-pr,toolkit:deep-review`). The last entry for a project wins. A focus entered on the PR page applies to that PR alone.

Reviews shows the review state and findings. Request another review with the CLI (`findings <owner/repo>#<n>`: the whole diff once more, and its findings may be fixed again).

Merge in Reviews reads the PR's head and its base branch's current tip again at the click. Behind it, or in conflict with it, your own PR shows Sync instead (`sync <owner/repo>#<n>` in the CLI): a round merges the base in, runs the checks and pushes (`prompts/sync.md`), even with Autopilot paused. The new head is reviewed again only when the round changed more than the merge itself and the wiki's log, and merging it is a new click. A fork's, someone else's, a busy PR or a worktree with uncommitted changes is refused, saying why.

If main moved while a ticket's run worked: with Autopilot on, the run merges it and tests again before going on. Started with ▶ Start while Autopilot is off, it stops once its work is pushed and tells you (`behind`).

## Choose the reviewers for a project

Open **Processes → PR reviewer**. Choose **Claude**, **Codex** or **Both** to preview a change to
`.blockodile/config.json`. Opening the draft is a separate click. Merge it into the target branch
to apply the choice. The checkout label shows what is on disk. A PR cannot pick its own reviewers.

```json
{
  "review": {
    "provider": "codex",
    "claude": { "command": "/pr-review-toolkit:review-pr" },
    "codex": { "command": "/review" }
  }
}
```

GitHub projects without `review.provider` inherit this Mac’s review choice, initially Claude. This repository selects both. A ticket that opens its own pull request needs Codex among its reviewers (`codex` or `both`): Codex reviews the patch before it is published. Sign in to
each selected CLI on the machine running Blockodile. Use **Review now** on a PR or
`blockodile findings owner/repo#123`. Automatic reviews and GitHub review requests use the same choice.

Choose **PR Review Toolkit** under Claude or **Native review** under Codex. Both tool choices
can go into one draft. Reload after installing the Claude plugin or Codex CLI. Selecting
**Standard** removes that provider’s command and restores the built-in Blockodile prompt.
The two command names above are the only accepted values. A project cannot supply shell commands.

With the toolkit selected, Claude must run its Skill tool successfully. This replaces the
standard Claude skill list for that review. Codex uses read-only `codex exec review` for
`/review`, then verifies the report against the supplied PR diff in a separate turn.
Standard Codex uses read-only `codex exec`. In **Both** mode the reviewers share one time budget.
Findings on the same line or with matching text in the same file are combined at the higher priority.
In **Both** mode each reviewer must confirm a fix before it closes. An unavailable selected reviewer fails the review.
The app shows one report. A requested GitHub review posts one verdict. Local Claude skills run
only with Claude. Codex usage is billed separately and is absent from the Claude cost total.
## Choose a provider for each kind of work

In **Settings → Providers**, choose **This Mac** for defaults or **Repository** for overrides.
Each row shows the active provider and model for the selected project and whether the executable
is installed. Sign in separately. Approval activates local changes. Commit, merge and refresh the
project checkout to activate project changes. Reviews use the PR target branch.

```sh
blockodile providers owner/repo
blockodile providers owner/repo --machine planning codex
blockodile providers owner/repo /absolute/checkout implementation codex
blockodile providers owner/repo /absolute/checkout review both
blockodile providers owner/repo /absolute/checkout fixing claude
blockodile providers owner/repo /absolute/checkout planning inherit
```

Set `planning`, `implementation`, `review`, `fixing`, `wiki`, `processes`, `automations` and
`chat` to `claude` or `codex`. Only review accepts `both`. Use `inherit` to clear an override.
This Mac stores `autopilot.providers` in `~/.config/blockodile/settings.json`. The repository stores
`providers` in `.blockodile/config.json` and keeps the existing `review.provider` for reviews.
Existing per-project ticket model choices take priority over machine defaults. Explicit repository
choices take priority over both. Unset choices default to Claude. Missing providers stop the run.
Codex PR reviews require GitHub. Other hosts retain their Claude reviewer. Fixing and Wiki
always run in Claude: they push and open pull requests, and the Codex sandbox has no GitHub login.
A Codex choice for either is shown with that reason. Public mention
replies also use Claude because they need authenticated posting tools. The Chat choice applies
to private questions. Automation model overrides are Claude settings. Codex uses its default.

Pipe a question into `blockodile chat owner/repo`, a planning request into `blockodile plan owner/repo`,
or a proposed process change into `blockodile process-edit owner/repo`. Each returns a Queue ID.
Read the answer with `blockodile tail <id>`. These requests are read-only. Review a proposed process
edit before applying it with the existing process workflow.

Codex implementation retains its local checkpoint and review. For a mixed workflow, inspect the
handoff, publish the branch yourself, then run **Review now** and request fixes on the PR.
The separate automatic Astra publication path still requires its existing Codex review and project
opt-in. Codex operations use ephemeral sessions. Inspect a stopped run before retrying. Sandboxed
commands receive no login tokens from the parent shell. A task needing credentials unavailable in
the sandbox may require owner action.

### When a provider stops

A failed run in Queue says whether its provider reached a usage limit (with the reset time when it gives
one), is signed out, is down, isn't installed or ran out of time, or whether the task itself failed.

- **Retry** runs it again with the configured provider. A review keeps the reviewer that finished.
- **Retry with Codex** (or Claude) runs only this step with the other one: `blockodile retry <id> --with codex`.
  It isn't offered for a reviewer the repository requires, for fixes and Wiki, which need Claude, or
  after Claude changed something.
- **Continue** goes on in Claude's own session when it had changed something.

Nothing switches by itself unless you set `"providerFallback": true` both under `autopilot` in
`~/.config/blockodile/settings.json` and in the project's `.blockodile/config.json`. Each provider is then tried once.

## Project processes

Open a project’s **Processes** tab or run `blockodile processes show .` to see the shared files.
`blockodile processes init .` fills in missing files locally. To bring in existing guidance, use
`blockodile processes import .` **before** setup. It copies AGENTS.md, CLAUDE.md and CONTRIBUTING.md
into instructions.md if absent. Review what you import before committing. Keep each file within
8,000 bytes. Setup leaves existing files intact. Commit and merge the files to share them.

- `.blockodile/instructions.md` gives project context. The six guides in `processes/` cover development,
  pull requests, review, testing, release and documentation. Readiness checks for the guides and valid configuration.
- `.blockodile/config.json` sets `review.enabled`, `review.minimumPriority` (P0 through P2),
  `review.maxFixRounds` (0–10), and `review.skills` (installed skill names). GitHub reviews use the target
  branch’s rules. The lower of the local and project fix-round limits applies. Local approvals still apply. `pullRequest.screenshots` accepts
  `ui-changes` or `never`. Only `true` is allowed for `pullRequest.requireHumanMerge`.
- `pullRequest.required` lists what **Merge PR** waits for, beside the required checks in `.blockodile/qa.json`:
  `review` (`true`: a finished Blockodile review of the latest commit), and `screenshots` and `wiki` (files or folders
  whose changes need screenshots on the PR or a Wiki update). Reviews and ticket details show each one as passed, failed,
  waiting or not needed, with what to do. Edit them in Settings → Repository → Reviews. They apply from the default
  branch, and only to merges made in Blockodile. For merges on github.com, use GitHub's branch rules.
- `wiki.enabled` controls generation and `wiki.updateOnPullRequest` controls ticket updates.
  **Wiki** reads `.blockodile/wiki/` by default. Move an existing wiki there with Git or set
  `wikiDirByRepo` explicitly. Blockodile leaves a project's own `docs/wiki/` alone.
- `skills/` and `automations/` hold Markdown templates. Install skills and schedule automations separately
  on each Mac. Keep credentials, run history and personal settings out of the shared directory.

To change one file, select it and describe the edit. **Preview change** sends that file and the request
to Claude. Compare the two versions before choosing **Open draft PR**. This uses the GitHub origin and
checks the file against the default branch. If it differs, reconcile the local version first.
The draft uses a new remote branch and leaves your checkout untouched.

## Automations

An automation is a prompt of yours that the agent runs on a schedule: a daily digest, a weekly look at code health.
Each has a name, one of your projects (`REPOS`), a schedule and its instructions, and a folder of its own that stays
between runs:

```
<config folder>/automations/<id>/     installed: ~/.config/blockodile/automations/; run from this folder: ./automations/
  automation.json    name, project, schedule, model, state
  instructions.md    what each run does: yours to edit, read at the start of every run
  reports/           one file per run, written by the run
  memory/            what a run leaves for the next one
  runs.jsonl         its history: when, how it ended, how long, cost, the report
```

```
./autopilot.sh automation starters                                   # the five to begin from
./autopilot.sh automation add --starter digest --project acme/web    # its prompt and schedule; paused until you've read them
./autopilot.sh automation add "Release notes" --project acme/web --schedule "every Friday at 4pm" --instructions notes.md
./autopilot.sh automation check "weekdays at 8:30am"                 # a schedule shown back: its cron fields, its next three runs
./autopilot.sh automation list                                       # id, state, project, schedule, next run, last run
./autopilot.sh automation run release-notes                          # now, whatever the schedule says
./autopilot.sh automation edit release-notes --schedule "0 16 * * 5" --model sonnet
./autopilot.sh automation pause release-notes                        # resume, remove, log <id> the same way
```

- **Schedule.** Five cron fields (`0 9 * * 1`: numbers, `*`, lists, ranges, steps; a weekday is 0-7, both ends Sunday),
  or one of `hourly`, `daily`, `weekdays`, `every <weekday>`, with `at 9am`, `at 5:30pm` or `at 17:00` after any but
  `hourly`. With no time it runs at 09:00. Anything else is refused with that list. Times are this Mac's local time.
- **When it runs.** The tick queues a run when a scheduled time has passed since it last looked, so a time missed
  while the Mac slept or Autopilot was off is made up **once** when it's back, however many were missed. A scheduled
  run waits while Autopilot is off; `automation run` starts even then, like ▶ Start. One
  automation runs at a time, in a lane of its own beside tickets and reviews, and one automation never has two runs
  at once: a time that comes while its last run is still going is skipped.
- **A run** is an item like any other (`automation-<id>`: a Herdr tab, the policy hook, the denied tools, `runMinutes`,
  a line in `usage`). It works in the project's selected checkout, in a worktree if it changes files, gets your
  instructions as its task, and is told where to write its report and where its memory is. Its last line is DONE,
  BLOCKED or FAILED. Its model is the automation's own (`--model`), else `runModel`.
- **States.** Active; Paused (by you, or by itself, with the reason beside it); Blocked while its last run waits for
  your answer; Failed when its latest run failed; Broken when its record can't be run (said once, and listed with
  why). After 5 failed runs in a row it pauses itself and notifies you, with what the last run said; `resume` starts
  its count again, and a run that ended BLOCKED or was cancelled counts neither way. It also pauses itself when it has
  no instructions, when its project isn't one of `REPOS` anymore, and when it changed while a run was going (Safety,
  below). A Blocked one holds its schedule until you reply to its run, or cancel or skip it: a new run would only
  meet the same question. So does one whose run you paused in the Queue.
- **Remove** deletes its folder: its reports and its memory too.
- **Starters** (`prompts/starter-*.md`): Daily status digest, Code health, Wiki refresh, CI failure triage, Test
  coverage. Each is a name, a schedule and a prompt, copied into the new automation, which is added **paused**: read
  or edit its `instructions.md`, then `resume`, which asks
  you to confirm in a dialog.


## Requirements

- bash 4.4+ (macOS: `brew install bash`), `jq`, `herdr` (`brew install herdr`), `git`, `curl`
- Claude Code (`claude`), logged in
- Blockodile on the machine: `blockodile apply` (see `CLAUDE.md`), no `sudo`. It links `~/.local/bin/blockodile`, and says
  so when that folder isn't on your PATH (a stock Mac's isn't). Each run carries the policy hook in its
  own `--settings`, so a run waits, queued, only where the installed CLI is missing, older than this engine, or can't
  read `rules.json`, or where the policy locks hooks (`lockHooks`, left behind by an earlier Lock, until it's verified
  that Autopilot's own guard hook still runs there); you're told once. Queue says why on each waiting item (its
  `json` gives queued items the current `wait`, asking the CLI again only while a wait was told). Your own Claude Code
  sessions get the hook from `blockodile apply` too: without it, or with `disableAllHooks` on in your settings, you're
  warned (`json`'s `warn`, the menu bar, `doctor`) and runs go on.
- The code host's CLI, logged in, for the runs: `gh` (GitHub), `glab` (GitLab). Gitea and Bitbucket runs use
  `curl -n`, so put the host in `~/.netrc`.

## With Blockodile

`blockodile apply` installs this engine beside the `blockodile` CLI (in `lib/agent/` of
`~/Library/Application Support/Blockodile/`), and `blockodile` then runs it: `blockodile start <ticket>`, `approve`, `reply`, `continue`, `retry`,
`skip`, `cancel`, `pause`, `resume`, `tail`, `usage [week|month|all] [--json|--csv]` (runs, PRs and cost per project), `disk [--json]` and `disk clean <path>…` (worktrees, build outputs, caches and logs by project and ticket, and removing what is safe, each checked again first), and `automation list | add | edit | run | pause | resume | remove | log` (prompts of yours on a schedule: Automations, above). `blockodile readiness [<folder>] [--json] [--last]` is the CLI's own: how ready a repository is for an agent, read from its files (a level of five, each failing criterion with its fix, its last 200 runs kept; `--last` prints the kept report). Level 5 also reads this Mac's record of the agent's runs there. Installed, it keeps your config in `~/.config/blockodile/config.env`
and its state in `~/.local/state/blockodile/`. To move an Autopilot you run from this folder in:
`blockodile agent install --from <this folder>` copies its `config.env`, `.state/` and `automations/` (never over files already
there), trusts the guards and installs the tick in place of this folder's (the same launchd job). Herdr uses
the installed engine when there is one. Run from this folder, as below, it keeps everything beside itself.

### Disk cleanup

Run `disk --json` to see each entry's paths and why it stays. Pass an exact run log filename to `disk clean` to remove only that file. Pass the quoted pattern shown by `disk` to select all listed runs for that item. The inventory shows the latest cleanup failure for the group or any listed file. Successful cleanup clears failures for the selected paths. Shared blocks count once in disk totals and are excluded from reclaimable space.

Worktree cleanup checks item folders and branches within the clone's repository. An unknown repository keeps possible holds in effect. An unreadable item list protects both worktrees and run logs. Tracked files marked `skip-worktree` or `assume-unchanged` prevent worktree removal.

Cleanup treats ignored contents of the top-level `node_modules/`, `dist/`, `build/` and `target/` directories as disposable. Other ignored files and directories, including `.env.local` and personal notes, keep the worktree in place.

### Steering by comments

Each person picks how a held item of theirs reaches them: `talk` in settings.json, or `TALK` in config.env.

- **`terminal`, the default:** a notification, and you answer with `blockodile reply`, `continue` or `retry`. Nothing
  new is posted publicly. A ticket's questions still go on the ticket, as before.
- **`comments`:** you also get a note, posted as you, where you'd look. Your next reply there resumes the item, and
  your words become its next message, as `reply` gives them.
  - **On the ticket:** its questions, a single question, and a run that failed before opening a PR.
  - **On your PR:** a run that's behind or failed after opening it (its own PR, in `REPOS`), and a fix round that
    failed or got blocked.
  - **One note answers per thread:** a newer note on the same ticket or PR is the one your reply answers, so one reply
    resumes one item.
- **What counts as your reply:**
  - a comment by your login, posted after the note and never edited;
  - not posted while an item on that ticket or PR ran (until its note), because Autopilot's runs post as you. Every
    run's time is kept in the state's `runs.jsonl`. A reply that falls inside such a run isn't taken, and a
    notification says to reply again or use `blockodile reply`.

  Others' comments never count, and a PR that's merged or closed takes no reply.
- **Never a note:**
  - anything flagged, which moves only by `approve` and its dialog;
  - a review of someone else's PR;
  - a mention, though your reply still closes it.
- **Where it works:** GitHub (issues, Projects cards and PRs), Jira and Linear. On GitLab, Gitea and Bitbucket,
  `comments` means the terminal, and `doctor` says so.
- **One engine per person.** Each engine knows only its own runs, so `doctor` warns when another Autopilot ticks on
  this Mac. A second Mac running the same person's agent isn't supported.

## Quick start

```sh
cp config.example.env config.env      # pick TICKETS + CODE_HOST, fill in their section
./autopilot.sh trust-guards           # now, and after every edit of config.env (nothing runs until you do)
./autopilot.sh doctor                 # tools, config, and whether both providers answer
./autopilot.sh clone                  # clones only missing fallback repos into $WORKSPACE
./autopilot.sh scan                   # queue what's there now and show it, without starting anything
./autopilot.sh herdr                  # start the Herdr session from your terminal (on macOS, see below)
./autopilot.sh install                # macOS: launchd job; Linux: prints a crontab line
```

Watch the runs with `herdr --session autopilot`: each is a tab named after its item in the Autopilot workspace,
open for `WINDOW_LINGER` seconds after it ends.

On macOS runs inherit the permissions (Full Disk Access and the like) of whatever started the session's server:
your terminal's only when `./autopilot.sh herdr` started it. If a tick or the CLI started it first, stop it
with `herdr session stop autopilot` while no run is in flight (it ends them), then run `./autopilot.sh herdr`.

## Commands

| | |
|---|---|
| `scan` / `refresh` | queue new tickets and review requests (`refresh` also starts what fits) |
| `status`, `json` | the queue as a table / as JSON |
| `check <tracker> <owner/repo>` | what `github`, `jira:KEY` or `linear:KEY` would put on that project's Board, before it's chosen: `{"todo", "mine"}`, or why it can't be read |
| `board [all]` | the To Do tickets on the team's board, or with `all` every status, a board with sprints: its active sprint only (Jira `JIRA_BOARD`, Linear `LINEAR_TEAM`, GitHub `GITHUB_PROJECT` and the open issues of a repo in `REPOS` with no card on them), as a JSON array: the Herdr Board tab and the panel's Tickets tab, whose ▶ is `run <ticket link>` |
| `move <key> <status>` | move a ticket on the tracker (the Herdr Board tab, by dragging) |
| `ticket-text <key>` | a ticket's description and comments (the Board tab's details) |
| `run <id>`, `next` | start one now (the caps still apply). An item you `run` (▶ Start), `next`, `unpause` or `continue` is `manual`: waiting for a slot, it starts when one frees, even while the switch is off. `retry` and `approve` clear that |
| `run <ticket link>` | start the ticket a link from your tracker (`TICKETS`) points at, queued first if Autopilot hasn't got it; GitHub issues only in `REPOS` |
| `pause [<id>]`, `resume` | without an id: autopilot off / on; with one: stop that run but keep its session |
| `unpause <id>`, `continue <id>` | resume a paused / stopped run in the same session |
| `reply <id>` | resume a stopped run's session with your words, read from stdin, as its next message (the answer to what a blocked run asked). Refused with no session, with a run going or about to (queued: what waits there isn't written over), in a session you took over, once its PR is merged or closed, empty, or over 20,000 bytes. The words stay in the item's record and only `run <id>` goes to Herdr; when Herdr can't start it, the record is put back as it was. A run is denied the command by its text, as it is `move`: one that builds the word another way isn't stopped |
| `approve <id>` | run a flagged item anyway |
| `fix-pr <owner/repo>#<n>` | a fix round on one of your open PRs now: a run reads its reviews, fixes them on its branch, pushes, answers each finding and asks for review again (Autopilot also queues one by itself for each new change request; one only people off the team asked for waits for your OK). One of Autopilot's own PRs (its branch starts with `BRANCH_PREFIX`; not a draft) whose GitHub Actions jobs fail (external gates like SonarCloud don't count), or that has merge conflicts, gets a round too, once per head commit, with a notification (`prompts/ci.md`, `prompts/conflict.md`; handled heads in the state dir's `ci-handled` and `conflict-handled`; the first check only records the heads already there). After 3 CI rounds on a PR, the next red head waits for `approve` |
| `wiki <owner/repo>` | a run writes the project's wiki into its repository, in `.blockodile/wiki/` or the project's own folder in `WIKI_DIR_BY_REPO` / `wikiDirByRepo` (`owner/repo=docs/vault`), and opens its PR: an index linking every page, a log, pages by kind (overview, architecture, modules, APIs, conventions, setup, decisions) with frontmatter, and the record of the generation (`generatedCommit`, `generatedBranch`, `generatedAt`) in the index. A later run updates only what changed since the recorded commit. It starts as you asked, even with Autopilot off, in the tickets' lane (`MAX_TICKETS`); a project in `REPOS` only (any project when `REPOS` is empty). Never from a run, and not while its last wiki PR is still open. A run that says DONE without its PR, and a full `generatedCommit` of the default branch on that PR's branch, fails. From then on each ticket run's PR updates the pages its change touched and adds a log entry (`prompts/ticket.md`); a ticket run that ends done, whose PR's branch (as pushed) changed files but nothing in the wiki's folder, is sent back once (its PR and cost kept), and a second miss, or a follow-up turn that doesn't end done, ends it done with why in its note. |
| `mentions-on`, `mentions-off` | whether @mentions of you become items: **off until you switch it on** (the panel's Reviews switch too), and off means left alone: on starts from that moment, and off skips the mention items waiting to start. Someone else's comment, or a new issue's or PR's text, that tags you on a PR or issue in `REPOS` (only there) becomes `mention-<repo>-<n>`, in the reviews' lane: its run answers on the thread what it can (it can't commit, push, approve, merge, close or edit), posts nothing for a cc or a thanks, or ends BLOCKED, so it waits in Needs you. A thread anyone off the team wrote in, or a 4th round on one thread, waits for your OK. A waiting one closes by itself once you reply on the thread after it (not a run's post as you), or once its PR is merged or closed |
| `retry <id> [--with claude\|codex]`, `skip <id>`, `cancel <id>` | start over / drop it / kill a running one |
| `remove <id>` | preview local ticket removal, then use `remove <id> <token>` for the displayed plan, append `keep` to keep all worktrees or `delete-anyway` to discard the listed at-risk work |
| `tail <id>` | follow a run's log |
| `automation list \| starters \| check \| add \| edit \| run \| pause \| resume \| remove \| log` | prompts of yours on a schedule (Automations, above); `list`, `starters` and `log <id>` take `--json` |
| `focus <id>` | bring a run's tab to the front of the Herdr session |
| `takeover <id>` | carry a run's session on yourself: `claude --resume` in the project folder or fallback workspace, in a tab named after the item (a running or queued one is paused first and stays paused; while you're in it nothing starts the item; an open take-over is brought forward) |
| `prompt <id>` | print the prompt a run gets |
| `trust-guards [<sum>]` | accept changed autopilot files or `config.env` after you reviewed them (see Safety); with `json`'s `guards.sum`, only if nothing changed since |
| `update` | install `main` as GitHub has it now, built by the version you already trust: nothing to approve (`blockodile update`; a run can't) |

### Removing a ticket from this Mac

Select **Remove** in Queue or Board ticket details, right-click the ticket, or use `remove @1`
in the Herdr terminal. Previewing leaves the run alone. Confirmation stops it and closes its tab,
including a takeover. Save any unsaved work first. Clean worktrees go through Git by default.
Worktrees with edits or unpushed commits stay unless you confirm **Delete anyway**.
Shared or unverifiable worktrees stay even then. The tracker ticket, open PRs and branches stay.

The run leaves Queue and Chrome on refresh. Its record stays in the local state directory under
`removed/` so scans skip it. New reviews and mentions appear separately. You can explicitly
start a fresh run from the ticket link.

## Providers

| | Config | What the runs use | Checked |
|---|---|---|---|
| tickets: `jira` | `JIRA_URL`, `JIRA_EMAIL`, `JIRA_TOKEN`, `JIRA_JQL`, `JIRA_BOARD` (optional: the Herdr Board tab and the panel's Tickets tab) | nothing: autopilot reads and moves the ticket | fixtures |
| tickets: `linear` | `LINEAR_API_KEY`, `LINEAR_FILTER`, `LINEAR_TEAM` (optional: the Herdr Board tab and the panel's Tickets tab) | nothing | fixtures |
| tickets: `github` | `GITHUB_ISSUES_QUERY` or `GITHUB_PROJECT`, one board or several, space separated (with `REPOS` set, only their cards of those repos; a repo in `REPOS` with no card on them counts by its open issues). The Herdr Board tab and the panel's Tickets tab need `GITHUB_PROJECT` or `REPOS` | nothing | fixtures + live read-only |
| code: `github` | `GITHUB_OWNER` (optional) | `gh` | fixtures + live read-only |
| code: `gitlab` | `GITLAB_URL`, `GITLAB_TOKEN` | `glab` | fixtures |
| code: `gitea` | `GITEA_URL`, `GITEA_TOKEN` | `curl -n` | fixtures |
| code: `bitbucket` | `BITBUCKET_USER`, `BITBUCKET_TOKEN`, `REPOS` | `curl -n` | fixtures |

"Fixtures" means the provider's requests and parsing are tested against the documented API responses in
`test/fixtures`, not against a live account yet. If one misbehaves, `autopilot.sh doctor` and
`.state/autopilot.log` show the API's answer.

### Writing a provider

A provider is one executable script; autopilot calls it with a command and reads JSON lines back. It sources
`providers/common.sh` (config, `api` for JSON over curl, `urlenc`, `need`, `die`).

- `providers/tickets/<name>.sh`
  - `list` → one line per ticket ready to work on: `{"key", "title", "url", "type"}`, most important first
  - `board [all]` → one line per not-yet-started ticket on the team's board, or with `all` per ticket in any status, anyone's,
    in the board's order: `{"key", "title", "url", "type", "status", "assignee", "mine", "ready", "done"}`, and optionally `"prs"`, the links of PRs that close it, with `key` as `list` gives
    it, `url` an `https://` link this provider's `key <link>` reads (Board sends it to `run <link>`), `assignee` empty
    when nobody has it, `mine` when it's assigned to you (the Board's Mine), `ready` when ▶ can start it, `done` when it's finished; fails saying why. Optional (Jira, Linear and
    GitHub have it)
  - `move <key> <status>` → move it to that status (the Herdr Board tab, by dragging); fails saying why. Optional
  - `show <key>` → `{"key", "title", "url", "type", "text"}`, where `text` is the description and comments as plain text
  - `done <key>` → `true` when the ticket is finished (closed, in a Done status, completed or cancelled), else `false`,
    from its state alone; nothing when it can't say. A held ticket that's done is dropped, never run again. Optional
    (GitHub, Jira and Linear have it): without it, items are kept
  - `key <link>` → the key of the ticket a pasted link points at, in the form `list` gives it, or a failure saying why
    (a link to anything else, or to a ticket on another site or workspace)
  - `start <key>`, `review <key>` → move it to in progress / in review (exit 0 when there's nothing to do)
  - `merged <key> <status>` → its PRs are merged: move it to that status only from the start or review status (never
    an epic), printing `moved from <status>` or `skipped: <why>`; fails saying why. Optional
  - `comment <key> <text>` → post it, printing the comment's time as the tracker gives it, in UTC
    (`2026-11-14T10:00:00Z`; `UTC_JQ` in `providers/common.sh` turns an offset into it). With `talk: comments` that
    time is the note's, and only your replies after it count
  - `replies <key> <since>` → one line per comment of yours made after `since` (an ISO time): `{"at", "edited",
    "text"}`, `at` in UTC as `comment` prints it, `edited` when it was changed after it was posted. What resumes a held
    item under `talk: comments`. Optional (GitHub, Jira and Linear have it)
- `providers/code/<name>.sh`
  - `review-requests` → one line per PR waiting for your review: `{"repo", "number", "url", "title", "author", "sha"}`
  - `pr-state <repo> <n>` → `OPEN`, `MERGED` or `CLOSED`
  - `pr-head <repo> <n>` → `{"sha", "branch", "base", "draft", "state", "title", "url", "mine", "fork"}`: what a PR's
    own review is keyed on (`mine`: you opened it; `fork`: its branch is another repository's). It fails when your
    login can't be read. GitHub only, for now: the review by itself also asks for `CODE_HOST=github`. Other hosts supply
    `{"branch", "sha", "state", "url", "fork"}` for the wiki and merged worktree cleanup. Cleanup requires
    `MERGED`, a matching URL, a full commit ID and an explicit `false` for `fork`
  - `pr-behind <repo> <n> <head> <base>` → `{"behind", "ahead", "baseTip"}`: how far the head is behind the base
    branch as GitHub has it now (its compare), never the PR's cached base commit. GitHub only: what `sync` checks
  - `rules-file <repo> <ref> [path]` → the requested project file (default `.blockodile/review.md`) on that branch; nothing, and exit 0, when the
    branch has none; a failure when it couldn't be read
  - `summary <repo> <n> <text> [<comment id>]` → posts the review's summary comment, or edits the one with that id
    (a new one only when that comment is gone; any other failed edit fails), and prints its id
  - `pr-text <repo> <n>` → the PR's title, description and comments as plain text, built with `PR_TEXT_JQ`
    from `providers/common.sh` (your own comments that nobody else edited are headed `--- your comment:`,
    which nobody else's text can produce)
  - `mine` → one line per open PR of mine, most recently updated first: `{"repo", "number", "url", "title", "isDraft",
    "updatedAt", "branch", "sha", "decision", "ci", "ciRed", "mergeable", "requested", "reviewers", "commented", "asks", "closing"}` (GitHub's review
    decision, status-check rollup and mergeable state; `requested` the logins asked to review, `reviewers` each one's
    latest `{"login", "state"}`, `commented` how many comment reviews others left, `asks` the reviews a fix round answers
    as `{"at", "by", "trusted"}`: change requests, and comments that open a thread or hold a question, a "must fix",
    "important" or "blocking", not a plain reply in a thread; `trusted` when the reviewer is the repository's owner, a
    member or a collaborator). Open PRs in Reviews and the fix rounds; asked on every tick, so a host without it answers nothing (`mine) ;;`), as GitLab,
    Gitea and Bitbucket do so far
  - `review-text <repo> <n> [<logins>]` → the team's reviews of a PR of mine that ask or say something (owner, members,
    collaborators, and the comma-separated outsiders a round took), with their inline comments, as plain text built
    with `PR_TEXT_JQ`: what a fix round reads and what is screened. Needed only by a host with
    `mine`
  - `merged <YYYY-MM-DD>` → one line per PR of mine merged since that day: `{"repo", "number", "url", "title", "closing"}` (GitHub supplies closed issue keys in `closing`,
    the others answer nothing so far)
  - `mentions <since>` → one line per comment by someone else that @-mentions me, made after `since` (an ISO time):
    `{"repo", "number", "url", "title", "by", "trusted", "at", "link", "body", "threadOutsiders"}`, `trusted` when its
    author is an owner, member or collaborator of the repository, `threadOutsiders` who else in the thread isn't. Optional (GitHub has it): a host without it answers nothing
  - `replied <repo> <n> <since>` → the times I commented on or reviewed it after `since`, one a line. Needed only by a
    host with `mentions`
  - `comment <repo> <n> <text>` and `replies <repo> <n> <since>` → as the tickets' own, on the PR's conversation.
    Optional (GitHub has them): without them, `talk: comments` posts no note on a PR
  - `clone-url <repo>`
- `providers/code/<name>.md`: how a run opens PRs, requests reviewers, reads CI and posts reviews on that
  host. It is pasted into the prompts.

Add fixtures and cases to `test/run.sh` for it.

## Making it yours

The workflow is the two prompts. `prompts/ticket.md` tells a run to read the repository's own `CLAUDE.md`,
`AGENTS.md`, `CONTRIBUTING.md` and `README.md` first, and to follow them over the defaults, so most teams only
need good docs in their repositories. Add your own steps to the prompts (a browser check, a security review,
a design system rule), more tools to `EXTRA_ALLOWED_TOOLS`, more lanes to the engine.

## Safety

- **Screening.** Every ticket and PR is checked before a run acts on it: a regex for destructive commands and
  prompt injection, then a small model call. Anything flagged waits in "Needs you" until you `approve` it.
  An approval covers the exact text you approved: if the ticket or PR changes afterwards, it is screened
  again. Ticket and PR text goes into the prompt between markers, as data. Your own PR comments (including
  a run's earlier review, which is posted as you) are left out of screening but stay in the prompt, as long
  as nobody else edited them: people with write access can edit your comments. On GitHub that means every
  edit was yours; on GitLab, Gitea and Bitbucket autopilot doesn't read an edit history, so there a comment
  must be unedited.
- **Whose PRs.** Review requests from authors in `REVIEW_AUTHORS` run on their own; others are skipped. With
  `REVIEW_AUTHORS` empty, every review request waits for your approval.
- **Denied tools.** Runs can't force-push, skip hooks, merge, delete branches or repositories, `rm -rf`, `sudo`,
  or schedule wake-ups. Reviews can't push or commit at all. Add your own with `EXTRA_DENIED_TOOLS`.
- **Plugins.** Runs load the Claude Code plugins you have on. Name the ones they should go without in `OFF_PLUGINS`
  (`offPlugins`), such as `superpowers@claude-plugins-official`; your own sessions keep them.
- **Approving takes your click.** `approve` shows a macOS dialog with the item's id,
  title and why it was held; only Approve moves it, and Cancel, a 2-minute timeout or a failure leave it flagged.
  A held item stays held: `run`, `continue`, a reply and `_work` refuse it, and `retry` asks in the same dialog. Runs
  are denied `approve`, `continue`, `retry`, `run`, `next`, `unpause`, `_work` and `_continue` (through `autopilot.sh`
  or `blockodile`), and the run hook refuses them anywhere in a command, strictly: a PR body or a search naming one is
  refused too, so a run rewords it or uses a file. Off macOS there's no dialog (`doctor` says so).
  **Limit:** a run runs as you. Through its environment (`BASH_ENV`), a config of its own or `.state/` it can still
  get around this, as with a Claude session of its own it can get around every check here. These catch mistakes and
  plain attempts; what holds for every session is the policy hook, and the Lock (below).
- **No tokens in runs.** Provider tokens stay in `config.env` and are never exported. The run hook
  (`hooks/protect-autopilot.sh`) refuses `Read`, `Grep`, `Glob` and `LS` of that file, of autopilot's folder,
  and of any folder that contains the config. Give tokens the smallest scopes that work. Every path it checks is
  compared as the real path in small letters: a link, `..` or another letter case (this Mac's volume reads
  `CONFIG.ENV` as `config.env`) doesn't get around it.
- **Guards.** The hook also refuses edits to autopilot's own files. Autopilot hashes them (engine, hook,
  prompts, providers, `config.env`, `~/.blockodile/rules.json`, and the launcher and program of the CLI the
  policy hook runs) before and after every run; any change switches autopilot off until you
  review it and approve it: `blockodile herdr guards` or `trust-guards`. `blockodile update` is the exception: what
  it installs from `main` is trusted without asking. Autopilot
  stays off after that until you turn it on. `config.env` is code (bash sources it), so a changed one is not even read
  until you trust it: a run can't loosen the settings of the runs after it. Without the trusted manifest
  (`.state/guards.sha256`, which only `trust-guards` writes) nothing is trusted and nothing runs. The engine stores concurrency limits in `.state/limits.env`, which is parsed for two numbers, capped at 3 and never executed;
  the hook refuses commands that write any of these.
- **Settings in `settings.json`.** Autopilot's own settings can also live in
  `~/.config/blockodile/settings.json` (or `BLOCKODILE_SETTINGS`), under `"autopilot"`, on top of `config.env`
  (tokens, and the URLs and logins they are sent with, stay there): `tickets`, `codeHost`, `workspace`,
  `repos`, `trackerByRepo`, `reviewAuthors`, `reviewers`, `branchPrefix`, `maxTickets`, `maxReviews`, `tickEvery`, `runModel`, `runModelByKind`,
  `runEffort`, `runEffortByKind`, `runMinutes`, `runMinutesByRepo`, `wikiDirByRepo`, `prScreenshots`, `providerFallback`, `reviewRules`, `reviewRulesByRepo`, `reviewSkillsByRepo`, `reviewRounds`, `reviewPriority`, `permissionMode`, `contextWindowTokens`, `screenWithClaude`, the lists `extraAllowedTools`,
  `extraDeniedTools` and `offPlugins`, and the trackers' `jiraJql`, `jiraBoard`, `jiraStartStatus`, `jiraReviewStatus`, `jiraMergedStatus`,
  `linearFilter` (its JSON as a string), `linearTeam`, `linearStartStatus`, `linearReviewStatus`, `linearMergedStatus`,
  `githubIssuesQuery`, `githubProject`, `githubProjectStatus`, `githubStartStatus`, `githubReviewStatus`, `githubMergedStatus`,
  `githubStartLabel`, `githubReviewLabel` and `githubOwner`. Autopilot hands them to the providers, which read
  `config.env` themselves.
  That object is a guard too: its hash is in the manifest, so a changed, broken or removed one stops
  commands until you approve it (Cancel, Pause, Skip, Focus and Tail still work, so a run that changes it
  can't keep you from stopping one); unrelated keys can change freely. It is read as
  data, never sourced: each value is checked for its kind (whole numbers, true or false, an absolute or `~/`
  workspace, lists for the tool lists; `null` keeps the default) and quoted, and anything else stops commands the
  same way. limits.env's limits still win over `maxTickets` and `maxReviews`. The hook refuses writes to it.
- **Replies by comment (`talk: comments`).** A reply's words become a run's next message unscreened, as `reply`'s
  do. So only your own, unedited comments count, and none posted while an item on that thread ran.
  - **What's left:** a run of another item could still post on that thread as you, and resume one of your own items
    with words you didn't write. Nothing merges that way, and nothing flagged moves.
- **Automations.** An automation's instructions are your own text, so they are not screened: they go to the run as
  its task, as a ticket you wrote does. What keeps a run from giving later runs new orders, by what holds it:
  - **The engine itself:** `automation add`, `edit`, `run`, `pause`, `resume` and `remove` are refused inside a run:
    when any of the calling process's parents is a running item's recorded process, which what a run starts can't
    unset, and when `BLOCKODILE_RUN` is set; they are denied tools as well. A process that detached from its parents
    (started in the background so that launchd adopts it) escapes the first check.
  - **A click to resume:** an automation paused because it changed during a run, or a starter not read yet, is
    resumed only through a macOS dialog, as approve is: a run can type a command, not click.
  - **The engine, after the run (the backstop):** each run keeps its own note of what the automations were when it
    started. When it ends, any automation whose instructions, record, state or `memory/` are not what they were is
    **paused** with "it changed while a run was going (its instructions, its record or its memory): read them, then
    Resume", and you're notified. The engine's own pauses and resumes are noted as it makes them, so they don't count.
    A run queued before such a change doesn't start on it. A link, or anything but files and folders, in an
    automation's `memory/` keeps it from running.
  - **By path (the run hook):** `Edit` and `Write` in the automations folder reach only the `reports/` and `memory/`
    of the run's own automation. Another automation's folder, and all of it for a ticket's or a review's run, is
    refused, by the real path in small letters (a link, `..` or other capitals don't get around it).
  - **By the command's text only (the run hook):** read with its quotes, backslashes, `$'…'` escapes and line
    continuations undone: of `automation`, a run may only `list`, `log`, `starters` and `check`; a command named by a
    variable before `automation`, one that unsets or sets `BLOCKODILE_RUN`, `env -i`, `env -` or `exec -c` before
    the engine, and `env` alone are refused; and so is a shell command that names the automations folder together
    with a writing command, or is run from inside it. This narrows what a run can do but can't fully stop a
    determined one: Bash can always reach a file, or the engine, another way. That is why the checks in the engine
    are there.
  - **What that costs you:** your own edit of an automation (its `instructions.md`, its `memory/`, or `automation
    edit`) while any run is going pauses it too: the engine can't tell whose change it was. Resume it. And inside a
    run, a command that merely mentions `blockodile automation` with another word after it (`rg "blockodile
    automation" README.md`) is refused.
  - **What's left:** a shell command from another run that writes in an automation's `memory/` while that
    automation's own run is going isn't caught (that run writes its memory, and a hash can't tell whose write it
    was); reports and `runs.jsonl` aren't compared; a detached process (above) can still use the engine's commands
    (all but the resume that takes a click), and the engine notes its resume as its own; capitals outside ASCII in a protected folder's path
    aren't folded; and what a run wrote in its own `memory/` is read by the next run as notes, not orders, which is a
    sentence in its prompt, not a check.
- **Workspace.** Neither `WORKSPACE` nor a selected project folder may contain autopilot's folder or `config.env`; runs refuse to start if it does,
  since every search in the workspace would reach the tokens.
- **What the guards are not.** The hook checks shell commands by their text, which a determined run can get
  around, and a run is a program running as you: it can reach whatever your user can. For real isolation, run
  autopilot as its own OS user (its own home, `gh`/`glab` logins and `config.env`) or in a VM, and give that
  user only the repositories and tokens it needs.
- **Take over is you, unguarded.** `takeover <id>`, and Open session on the Herdr Board for a run that isn't going, resumes a run's session as your own interactive `claude`:
  none of the run's guards apply (no run hook, denied tools or `PERMISSION_MODE`), and it works on a
  transcript the run wrote, in a run directory whose `CLAUDE.md` and `.claude/` settings a run could have
  edited. Read what it proposes as you would a stranger's.
- **The policy hook, and the Lock.** `blockodile apply` merges the hook into each agent's own settings
  (`~/.claude/settings.json`; `~/.codex/hooks.json`, which Codex runs only once you trust it in its `/hooks`; Gemini
  CLI's and Cursor's), keeping everything else there, and `--off` takes out only its own. Each run carries the hook
  again in its own `--settings` with `disableAllHooks` off, which outranks your settings and a repo's (checked on Claude
  Code 2.1.337), and with `onFailure: "block"`: a hook that can't start blocks the call. In a run the
  hook refuses a `claude` started with `--settings`, `--setting-sources`, `disableAllHooks` or `CLAUDE_CONFIG_DIR`, and
  reading or writing `~/.claude/settings*.json`, the other agents' hook files and Blockodile's own install;
  `~/.blockodile/rules.json` and the CLI the hook runs are guard files. Settings → Safety
  → Lock with admin password (`sudo blockodile apply --lock`) writes each agent's managed settings with a root-owned
  copy of the CLI, which nothing running as you can switch off; Unlock (`--unlock`) takes it out.
  **Limits:** a run that gets past the text checks can still change `rules.json` (the guards catch it after the run)
  or your settings (after it, only a hook taken out or `disableAllHooks` turned on is noticed, as the warning). Sessions you start outside Autopilot get only the hook in your own settings, which a repo's settings can switch
  off. A determined run can get past the text checks (`claude -p --settings '{"disableAllHooks":true}'`, built at run
  time, leaves no file changed for the guards to catch). The Lock closes the last two. And a run can start a plain
  `claude -p` of its own: that session carries only your own settings' hook, so it is unguarded where you haven't run
  `blockodile apply` (you're warned) or where the repo switches hooks off.
- **Permission mode.** `PERMISSION_MODE=auto` lets Claude Code's classifier review risky commands. Without
  auto mode, use `acceptEdits` and allow-list the commands your runs need.

## Tests

```sh
test/run.sh
```

Fake `curl`, `gh` and `claude` answer from `test/fixtures`, so the tests need no accounts and start no real
runs: every provider, the queue, screening, a full run with its ticket updates, the guard check, and the hook.
