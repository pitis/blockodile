---
type: architecture
project: blockodile
tags: [autopilot, settings, guards, security]
created: 2026-11-01
updated: 2026-12-31
sources:
  [
    autopilot.sh,
    integrations/herdr-app/blockodile/settings.js,
    apps/cli/rust/src/settings.rs,
    integrations/herdr-app/blockodile/main.js,
    integrations/herdr-app/blockodile/project.js,
    providers/common.sh,
    hooks/protect-autopilot.sh,
    hooks/ticket-session.py,
    hooks/ticket-policy.py,
    hooks/ticket-delivery.sh,
    test/codex-ticket.sh,
    test/run.sh,
    README.md,
    config.example.env,
    apps/desktop/src/settings_view.rs,
  ]
---

# Autopilot's settings in settings.json

Herdr → Settings → This Mac edits `autopilot.herdrSession`, overriding `HERDR_SESSION`
(default `autopilot`). Use 1–64 ASCII letters, digits, dots, underscores or dashes, starting
with a letter or digit. Save when idle checks all projects for running items and recorded
processes. Keep the page open while it waits. Cancel to keep editing. Previous sessions
and their tabs stay in Herdr. Review changes asks for trust before the engine applies
the name. Approval checks activity again under the lock shared with starts and takeovers.
If a run began meanwhile, retry approval once idle. Restart the Blockodile tab and reopen
This Mac. Verification requires a matching engine session and the same trusted guard sum
at tab startup and on the fresh queue snapshot.

The owner's choice (2026-11-01): Autopilot reads its own settings from the window's
`~/.config/blockodile/settings.json` (`BLOCKODILE_SETTINGS`), the `"autopilot"` object, on top of
config.env, which keeps the tokens and the URLs and logins they are sent with. A run can write that file, so the
object is a guard: `jq -cS .autopilot` (read once: what is hashed is what is applied) has a
`<sha>  <path>#autopilot` line in `.state/guards.sha256`, and a new, changed, broken or removed one
stops commands (as an untrusted config.env does) until `trust-guards`; the window's keys around it
(chords, `overlayModifier`) change freely. Values are assignments `jq` writes with `@sh` for a fixed list of keys, each checked for its kind first
(whole numbers, `tickEvery` at least 60; `screenWithClaude` true/false or 0/1; `workspace` absolute or
`~/`, expanded; `runEffortByKind` a string of `kind=effort` pairs, each a known kind and one of Claude Code's
five efforts, as it reaches claude's command line ([[wiki/decisions/2026-12-02-run-effort-and-turbo-cache|a kind's effort]]);
`runModelByKind` likewise `kind=model` pairs, a model's name starting with a letter or digit (#39: `MODEL_PAIR`, the
window's `MODEL_WORD`, held to the same text by a test; `:` and `@` for Bedrock and Vertex ids, a trailing `[1m]`); a run's
model is its kind's (a Bug ticket's `bug=`, a red CI's fix round's `ci=` first), else `runModel`; by default `ci=sonnet
mention=sonnet` (#39); the kinds, `ci` included, are effort's too, and `wiki` (a project's wiki run, #37) is one of them;
`wikiDirByRepo` `owner/repo=<folder>` pairs, the folder inside the repository (`wikidirs`, the engine's `WIKI_DIR_PAIR`; the
window's `Kind::WikiDirs`; a pair whose project isn't in `REPOS` is a warning in the snapshot);
other keys strings or arrays of them; the tool lists arrays), `null` keeping the default; anything
else fails the whole read and stops commands. Found in review: without the checks a trusted string
`tickEvery` reached bash arithmetic, which runs a subscript as a command, `2.0` slipped past the
`maxTickets` cap, `null` turned off the injection screen, and `~/` was a relative directory. Untrusted,
Cancel, Pause, Skip, Focus and Tail still work (both gates), so a run that edits the section can't keep
the owner from stopping one. The menu bar's `limits.env` still wins over the limits. `hooks/protect-autopilot.sh` refuses writes to it (reads are fine: no tokens). Tested in test/run.sh
(`# settings.json`, and the hook's cases). Editing autopilot.sh and the hook trips the guards:
`trust-guards` after pulling.

Keys: `tickets`, `trackerByRepo` (each project's own tracker: `owner/repo=github`, `=off`,
`=jira:KEY` or `=linear:KEY`, checked as its own kind, `trackers`), `codeHost`, `workspace`, `repos`, `reviewAuthors`, `reviewers`, `branchPrefix`,
`maxTickets`, `maxReviews`, `tickEvery`, `runModel`, `runModelByKind`, `runEffort`, `runEffortByKind`, `runMinutes`, `runMinutesByRepo`, `wikiDirByRepo`, `prScreenshots`, `reviewRules`, `reviewRulesByRepo`, `reviewSkillsByRepo`, `reviewRounds`, `reviewPriority`, `permissionMode`,
`contextWindowTokens`, `screenWithClaude` (a boolean becomes 1 or 0, an array space-joined words),
the lists `extraAllowedTools`, `extraDeniedTools` and `offPlugins` (bash arrays; the last names plugins a run's `--settings` turn off), and the trackers' (words):
`jiraJql`, `jiraBoard`, `jiraStartStatus`, `jiraReviewStatus`, `jiraMergedStatus`, `linearFilter` (its JSON as a
string), `linearTeam`, `linearStartStatus`, `linearReviewStatus`, `linearMergedStatus`, `githubIssuesQuery`,
`githubProject`, `githubProjectStatus`, `githubStartStatus`, `githubReviewStatus`, `githubMergedStatus`,
`githubStartLabel`, `githubReviewLabel`, `githubOwner`. Not here: tokens with the URLs and logins
they are sent with (`JIRA_URL`, `JIRA_EMAIL`, `GITLAB_URL`, `GITEA_URL`, `BITBUCKET_USER`: where a
token goes stays beside it), and `HERDR_SESSION`, which the window also reads from config.env.

**Providers get them too:** a provider is its own script and sources config.env itself, so on its
own it would never see a `repos` set here (GitHub issue links and Bitbucket's review list would use
config.env's `REPOS`). `provider` passes the trusted assignments (`SETTINGS_SH`,
emptied when the read fails) as `AUTOPILOT_SETTINGS`, and `providers/common.sh` evals them after
config.env. They are `settings_shell`'s quoted assignments, never a value as code, and whoever can
set a provider's environment could already set `BASH_ENV`. Tested: a `jiraBoard` here reaches
`board`, a `jiraJql` reaches the list, and one holding `$(…)` is a string there.

**The window's Settings pages Tracker, Runs, Reviews and Safety** ([[wiki/architecture/desktop-settings|Settings]];
`settings_view.rs`): each key with what it
does (config.example.env's words), its id, and its value in the file or "config.env's" when unset.
↵ edits it in its row (↵ writes, Esc leaves it, empty writes `null`: config.env's applies); a flag
is a switch that cycles on, off, config.env's; a key with a few choices has a chip for each. What is typed is checked as
`settings_shell` checks it (`autopilot_value`: whole numbers below 1e9, `tickEvery` at least 60, a
path absolute or `~/`, lists comma-separated into an array, no control or bidi character), so a
value the window writes never stops Autopilot's read; a test holds the tab's keys and kinds to
`settings_shell`'s table in autopilot.sh, and the shapes it writes were run through that jq
program (accepted, `null` skipped). Each write says Autopilot stops until you approve the change,
which the window then asks for at its top ([[wiki/decisions/2026-11-07-approval-in-the-window|the
approval in the window]]). Found in review: a click on another row mid-edit left the typing on it,
so ↵ wrote it into that row (a flag got a string, which stops Autopilot's whole read): any other
pick ends the typing (`Page::pick`, tested) and a flag is never typed. Also: the file is
read again before each pick (a hand edit counts), the same value again isn't written (it would
only change the hash and stop Autopilot), a list holding an item with a comma is refused (it
would come back as two), and the picked row shows its whole value, wrapped, since a cut end could
hide an item from the owner about to trust it. `tickEvery` reaches launchd or cron only at
`autopilot.sh install`, and the menu bar's `limits.env` wins over `maxTickets`/`maxReviews`: their
rows say so.

`talk` is a word like `tickets`. The engine treats anything but `terminal` or `comments` as the terminal,
and `doctor` warns. The window offers the two as chips on its Runs page.
[[wiki/architecture/steering-by-comments|Steering by comments]] has what it does.

## Codex ticket delivery

In Settings → Runs, `ticketModelByRepo` selects the worker by repository. A mapping such as
`pitis/blockodile=gpt-6.3-astra` selects medium effort for ticket work and Codex review.
Workflow → Development selects a helper per repository. GPT-6 Luna at low effort screens ticket
text when screening is enabled and classifies review findings for draft delivery. Set
`codexHelperByRepo` to `owner/repo=worker` to reuse the implementation model for both tasks.
The default is `owner/repo=gpt-6-luna`. The helper never edits code or decides publication.

One ephemeral Codex process works in the detached ticket worktree from freshly fetched main.
It searches files and edits them natively. The worker uses a strict Codex permission profile
with minimal runtime reads, workspace writes and network access disabled for commands.
`hooks/ticket-policy.py` checks tracked paths against the local policy before launch. The worker
excludes Git metadata, sensitive paths and dependencies and keeps build entry points read-only.
Codex applies a rule on a link to the file behind it, and does not start when it can't read
`AGENTS.md`. A link to an ordinary tracked file therefore has no rule of its own; any other link is blocked.
`project_root_markers=[]` keeps Codex from looking for instructions above the worktree, in the project's own checkout.
It checks paths, patch contents and changes to ignored files at each handoff. Policy checks
share the ticket deadline. Workspace manifests and Makefiles stay protected at every depth.
Formatting, checks and in-tree Git hooks use an offline Codex sandbox with a temporary home.
This repository uses a fixed WXT test port and selects Webpack for the offline Next.js build
because the default tools probe or open local sockets. Normal builds keep Turbopack. New files enter the diff with intent to add.
The sandbox also hides other processes, the shared temporary folder, Git metadata and the folders above the worktree.
`hooks/ticket-check.py` puts a `mktemp` that stays in the temporary home first on `PATH`, and passes output on through a pipe: Node aborts when its output is a
file the sandbox can't see. It also points `DEVELOPER_DIR` at the Command Line Tools when they are installed and the project has no Xcode or Swift package files: with Xcode
selected, each `/usr/bin/git` started `xcodebuild` and took over 1.6 s. A test that needs what the
sandbox hides skips itself when `CODEX_SANDBOX_NETWORK_DISABLED` is set (Codex sets it for any command without network) and prints `SKIPPED IN SANDBOX: <what>`.
The PR lists those lines under "Not run in the ticket sandbox": run `make check` outside it before merging.

When the checks fail and it isn't a compiler error, the ticket runs them once more on the same patch: a speed
test can miss its limit on a busy Mac. The PR says when the first run failed. A failure that repeats goes to the
worker with its output, for at most two corrections, and fails the ticket after that. The rerun takes a new baseline of ignored files first, because the first run's
build output would otherwise count as a change by the worker.
The private tool in `hooks/ticket-session.py` reports readiness or a blocker. An independent
reviewer sees the diff while the implementation session waits for feedback. Ending the run
closes the session. A retry starts fresh unless a verified publication checkpoint applies.

The repository must also appear in `ticketPrRepos` to publish a draft. The ticket worker
in `autopilot.sh` reads the verified main configuration and requires an enabled Codex reviewer.
It runs one review before publication, applies at most one batch of fixes and runs the checks
in `hooks/ticket-delivery.sh`. A local handoff has no PR. The owner merges a published PR.

Older `ticketSourcesByRepo` settings have no effect. File reads consume no Blockodile turn
budget. The run deadline still applies. Compiler and Clippy errors can trigger up to two
minimal corrections using redacted diagnostics and current tracked sources. Each correction
repeats the full checks without another review or findings batch. Test failures stop delivery.

Successful checks save a checkpoint on the ticket before the publication guard gate. If a guard
changes, inspect it and restore trust before choosing Retry. Publication resumes only for the
same ticket, opted-in project, Astra model, enabled Codex reviewer, worktree, main commit and
checked diff. A mismatch leaves the worktree available for inspection. After commit, Retry
reuses the saved commit. If the worker stopped before recording that commit, Retry checks
that the worktree is clean and the commit has main as its only parent and exactly the tested
diff. The ticket key must match the one used for implementation and review both when checks
finish and when the commit is recorded. Successful draft publication clears the checkpoints.
