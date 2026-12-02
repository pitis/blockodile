# Blockodile, the agent — design

2026-11-13. Status: built.

## Intent

Blockodile becomes one agent that every developer runs on their own laptop. It takes
their tickets and turns them into pull requests, and it reviews the pull requests people ask them
to review, the way Autopilot does today (`prompts/ticket.md`, `prompts/review.md`, the repository's
own `CLAUDE.md`). Every one of its runs obeys the policy. The desktop window stops being the
way in: it stays as an optional viewer.

**Why.** The owner: "maybe i overdid it … instead of this IDE, can we make blockodile … an agent?"
Since 2026-10-15 the window (`apps/desktop`, 43k lines of Rust) took 263 commits; the policy code
took 17. Much of the window rebuilds
what Pane, Herdr and ThinkRail already do. The two parts only Blockodile has already run without it:
Autopilot's engine (`autopilot.sh`, ~2.4k lines with providers, prompts and hooks) and the policy
hook (`blockodile hook`).

## Goals

1. **One command.** `blockodile` runs both the agent (Autopilot's engine) and the policy (today's CLI).
2. **Two ways to steer it, the person picks which** (the owner: "A and B, user decides"):
   - **comments**: it talks on the ticket and the PR, and your reply there moves the item on;
   - **terminal**: notifications, and `blockodile status | approve | reply | …`.
3. **The policy governs every run.** No policy, no run.
4. **The window keeps working** as an optional viewer of the same engine (the owner chose this over
   freezing or deleting it).

## Non-goals

- Rewriting Autopilot in TypeScript (approach 2 below): later, only if bash becomes the limit.
- An agent that runs anywhere but your Mac, API keys, Slack, or a web page for the agent's queue.
- New ticket trackers or code hosts; removing Herdr (runs still happen in Herdr tabs).
- New window features. The window only follows the engine.

## Anti-goals (a failure even if it works)

- **The agent approving or steering itself.** It posts as you (your `gh`, Jira and Linear logins),
  so "a comment by you" is something a fooled run can write.
- **A run without the policy hook**, for any reason, including a failure to check.
- **A second policy engine.** The agent's runs go through the same `blockodile hook` as everything else.
- **The window becoming required again.** Nothing the agent needs exists only in the window.

## Constraints

- Runs use the CLIs on the laptop with the person's own logins, never an API key (owner, 2026-11-02).
- Autopilot's files are guarded (`.state/guards.sha256`): editing them requires `trust-guards`.
- The hook fails closed: exit 2, never 1.
- `sudo blockodile apply` installs into a root-owned dir (`/Library/Application Support/Blockodile/`,
  `/opt/blockodile/`) and writes Claude Code's managed settings. Those apply to every Claude Code
  session, `claude -p` included, so every Autopilot run should already go through the policy hook on an
  applied machine (**unverified** on an Autopilot run).
- **Trap:** with the policy's `lockHooks`, `apply` writes `allowManagedHooksOnly: true`
  (`apps/cli/src/agents/claude-code.ts`; the default never sets it). Claude Code then most likely ignores the hook Autopilot
  passes in `--settings` (`hooks/protect-autopilot.sh`), so the runs lose Autopilot's own guard
  (**unverified**).
- There's no CI: `make check` and `test/run.sh` are the whole gate.
- One PR at a time, each merged before the next starts from `main`.

## Approaches

1. **Autopilot's engine under the `blockodile` command.** *Picked by the owner.* The CLI gets the
   agent's commands and runs the existing engine, installed beside it. New code covers only steering
   by comments, the per-person setting, and the policy being guaranteed on every run. The window
   keeps calling the same engine. Two languages remain (bash and TypeScript), but the engine and its
   tests already work.
2. **Rewrite Autopilot in TypeScript inside the CLI.** One language, Vitest tests, policy code
   shared. About 2.4k lines of bash and six providers to rewrite: weeks of work, and a risk to an engine
   that works today, for the same behaviour.
3. **A Claude Code plugin.** A skill holds the ticket flow and Claude Code runs it on a schedule.
   This loses the check of a ticket's text before acting, the guarded files, run time limits and the
   queue, and ties the agent to Claude Code. Dropped.

## The design

### 1. The policy on every run (first PR)

- **What must be true before a run starts** (my call): `apply` has installed Claude Code's managed
  hook on this machine, and `rules.json` is one the hook can read. `status --json` gains an
  `applied` field that says this; today nothing reports it.
- **When it isn't true,** or the check fails, nothing starts. The item stays queued, the person gets one
  notification ("Blockodile's policy isn't applied: run `sudo blockodile apply`"), `doctor` says why,
  and the next tick checks again. The engine never adds the policy hook to `--settings` itself: `sudo
  apply` is the one way in, so there is one path to test (my call).
- **`lockHooks`: under the lock, runs wait** (the builder's call, 2026-11-13).
  - **What we don't know:** whether hooks passed in `--settings` still run under
    `allowManagedHooksOnly`. Claude Code's docs say only that user, project, local and plugin hooks
    are blocked, and nothing about `--settings`.
  - **Why it can't be tested here:** there is no documented way to point Claude Code at another
    managed-settings file, and this Mac has no passwordless sudo.
  - **So it fails closed:** when the managed settings lock hooks, the engine starts no run, and
    says why.
  - **Follow-up:** once someone with sudo confirms the hooks still run, this hold comes out.
  - **Unacceptable:** a run without either hook.
- **Runs carry their item's id:** each run gets `BLOCKODILE_RUN=<item id>`. The hook already treats
  a session with it as unattended, but `autopilot.sh` never set it.

### 2. One command (second PR)

- **Installed with the CLI.** `sudo blockodile apply` copies the engine (`autopilot.sh`, `prompts/`,
  `providers/`, `hooks/`) into the install dir, root-owned like the CLI's bundle, so a run can't edit it.
- **Per-person files stay with the person.** Config and state move out of the engine's folder
  through the variables the engine already reads: `AUTOPILOT_CONFIG` becomes
  `~/.config/blockodile/config.env` (beside today's `settings.json`) and `AUTOPILOT_STATE` becomes
  `~/.local/state/blockodile/` (ruled while building it, 2026-11-14). That isn't `~/.blockodile/agent/`, because
  the policy hook blocks every agent session from `~/.blockodile/**`, your own included, and you
  couldn't ask Claude to read a run's log; the approval's review also showed that protecting the
  folder doesn't stop a determined run. A developer working on Autopilot itself can still run it from the
  repo, as today.
- **Daily commands**, each passing argv straight to the engine (never a shell string):
  `start <ticket link or key>`, `approve <id>`, `reply <id> <text>`, `continue <id>`, `retry <id>`,
  `skip <id>`, `cancel <id>`, `pause [id]`, `resume`, `tail <id>`.
- **`status`** keeps today's policy output and adds the agent's queue below it: running, waiting on
  you (with the command or comment that moves each one), queued. `--json` gains an `agent` key.
- **Approving takes a person's click** (the owner's choice, 2026-11-13).
  - **Why:** a run has a shell and runs as you, so it can type any command you can. Today nothing
    stops it running `autopilot.sh approve` on another flagged item: `approve` isn't in
    `DENIED_TOOLS`, and `protect-autopilot.sh` blocks it only alongside a write.
  - **Both layers:**
    - **Denied to runs.** `approve`, `continue`, `retry`, `run` and `start`, through `blockodile`
      or `autopilot.sh`, join `DENIED_TOOLS` and the protect hook's checks, as `trust-guards` is
      denied today. This catches a run that types the command plainly.
    - **A macOS dialog.** Before it changes anything, the engine's `approve` shows the item's id,
      title and why it was held, with Approve and Cancel. Only a click on Approve moves it; Cancel,
      a timeout or a failed dialog leave it flagged. A run can't click the dialog.
    - **Limit (found in review, 2026-11-14), corrected:** this doesn't hold against a run that
      hides the command. A run runs as you, and it has three ways around the dialog: its
      environment (`BASH_ENV` runs before the script's first line), a config and manifest of its own,
      or writing `.state/` directly. Moving the state under `~/.blockodile` would stop only the last
      of these, where the run's own command names the path.
    - **The underlying truth:** a run that can do any of this can also start a Claude session of its
      own, without Autopilot's denied tools. So no check inside Autopilot is a boundary against a
      determined run. What holds for every session is the policy hook, section 1's gate. The
      dialog and the refusals stop mistakes and plain attempts, and the docs say exactly that.
    - **A real boundary is the owner's call:** runs as another macOS user, or an engine and state the
      run's user can't touch.
  - **Every way in asks:** the window's Approve button shows the same dialog, because it calls the
    same engine command.
  - **Without a screen** (Linux), only the protect hook's refusal applies, and `doctor` and the
    approval message say so. Over SSH to a Mac the dialog still shows on the Mac's screen, and the
    approval waits for it (`shortcut: no human check without a macOS screen; add one when a team
    runs the agent on Linux`).
  - **Tested** with an `osascript` stand-in (`test/fakes/osascript` exists): Approve moves the item;
    Cancel, a timeout and a failure don't; each denied command is refused inside a run.
- **Setup:** `blockodile agent install | uninstall | doctor`, for the per-user launchd tick and its
  checks. They run as the person: `sudo` is for `apply` only.
- **Names** (my call): users see "Blockodile" or "the agent". The engine keeps its file names, since
  renaming them would trip every guard hash and churn the window's code for no gain.

### 3. Steering by comments (third PR)

- **The setting:** `"talk": "terminal" | "comments"` in `settings.json`'s guarded `autopilot` object.
  The default is `terminal`, today's behaviour, under which nothing new is posted publicly (my call).
  Notifications and every command work under both.
- **Comments steer only your own work** (my call): tickets assigned to you and PRs the agent opened
  for you. Under `comments`, a held item of yours that isn't flagged gets a note where it belongs:
  - a ticket's questions on the ticket (already posted there today);
  - a ticket run that failed before opening a PR, on the ticket;
  - your PR that's behind, failed, or blocked in a fix round, on that PR.

  Your next reply on that thread resumes the item, and your words become its message, as `reply` and
  `continue` work today.
- **Never a public note, terminal and notification only:**
  - anything flagged;
  - any review of someone else's PR;
  - mentions, where your reply still closes the item, as `close_answered` does today.

  Posting as you that a colleague's text looked suspicious, or that you haven't approved reviewing
  their PR, is the wrong message to send in your name.
- **Flagged, in the code, is every hold that waits for Approve:** the screen found the text
  suspicious; an outsider wrote it; `REVIEW_AUTHORS` is empty (the default, so every review request
  waits); a mention thread reached 3 rounds; or CI is still red after 3 rounds. None of these moves
  by comment. Each needs `blockodile approve <id>` and its dialog, under both settings.
- **What counts as your reply:** a comment of yours, posted after the note, and not during a
  run of an item on that same ticket or PR. This is the rule `close_answered` already applies to
  mentions. Others' comments never count. A reply that falls inside such a run isn't dropped in
  silence: the person gets a notification to reply again or use `blockodile reply` (my call). Runs of
  other items don't block it. Those could still post on this thread as you, but the worst they can do
  is resume one of your own items with words you didn't write. Nothing merges, and nothing flagged
  moves.
- **One engine per person.** Each engine knows only its own runs. `doctor` warns when a repo copy and
  an installed copy both tick on this machine; a second Mac running the same person's agent is
  unsupported, and the docs say so.
- **Where it works:** GitHub (issues, Projects cards and PRs), Jira and Linear. Each ticket provider and
  the GitHub code host gain a `replies <key or PR> <since>` operation returning your comments' times and
  text. The GitHub code host already has `replied`, which gives times only. On GitLab, Gitea and
  Bitbucket, `comments` falls back to `terminal`, and `doctor` says so
  (`shortcut: comments only on GitHub, Jira and Linear; add the other hosts when a team asks`).
- **Tested in `test/run.sh`:**
  - a reply resumes the item;
  - a reply made during a run on that thread doesn't, and the person is told;
  - others' comments don't count;
  - a flagged item ignores every comment;
  - no note is posted on someone else's PR or for a flagged item;
  - under `terminal`, replies are never read.

### 4. The window

- It keeps driving the engine through `autopilot.sh`. Section 2 points it at the installed engine and
  the person's config and state (`Cli::from_env` already reads `AUTOPILOT_HOME`, `AUTOPILOT_CONFIG` and
  `AUTOPILOT_STATE`).
- It gets no new features. Each PR above keeps it working and says how that was checked.

### Order

1. The policy on every run (merged 2026-11-14).
2. Approving takes a click (merged 2026-11-14). This was split out of "one command" on 2026-11-14: it's its own
   feature, and it fixes a gap that exists today.
3. One command (merged 2026-11-14). The state went to `~/.local/state/blockodile`, not `~/.blockodile`: the
   policy hook blocks every agent session from `~/.blockodile/**`.
4. Steering by comments.
5. **Separately, after these:** the website's film shows the agent (a ticket comes in, a rule
   blocks the run, the PR opens) instead of the IDE. Its copy is a
   promise, so it gets its own mock-up and the owner's approval first.

The repo's `CLAUDE.md` and `README.md` are rewritten to describe Blockodile as the agent plus the
policy, in the part that makes that true (one command).

## Left to the builder

- How `apply` lays out the engine in the install dir, and how a developer's repo copy and an installed
  copy stay apart.
- How the protect hook comes back under `lockHooks`, if it has to.
- The exact `status` layout, the dialog's wording and timeout, and the wording of the notes posted
  on threads.
- How each provider pages through comments.
