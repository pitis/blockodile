---
type: decision
project: blockodile
tags: [autopilot, cli, policy, agent, desktop]
created: 2026-11-13
updated: 2026-12-03
sources:
  [
    docs/superpowers/specs/2026-11-13-blockodile-agent-design.md,
    docs/superpowers/plans/2026-11-13-agent-policy-on-every-run.md,
    docs/superpowers/plans/2026-11-14-steering-by-comments.md,
    autopilot.sh,
    apps/cli/src/commands/status.ts,
    apps/cli/src/commands/apply.ts,
    test/run.sh,
  ]
---

# Blockodile becomes the agent

Status: decided 2026-11-13, then built in four parts, one at a time:
1. the policy on every run, merged 2026-11-14;
2. approving takes a click, split out of "one command" on 2026-11-14, merged 2026-11-14;
3. one command, merged 2026-11-14;
4. steering by comments.

The owner: "maybe i overdid it … instead of this IDE, can we make blockodile … an agent?" Since 2026-10-15 the
window took 263 commits (43k lines of Rust), the policy code 17 (`git log`, `wc -l`, measured 2026-11-13).

**Decided** (the owner's choices in the session, the spec has the rest):

- **What it is:** Blockodile is one agent each developer runs on their own laptop. It works their tickets into PRs
  and reviews what they're asked to, under the default policy plus this Mac's rules.
- **How it's built:** Autopilot's engine goes under the `blockodile` command (approach 1). A rewrite in TypeScript and
  a Claude Code plugin were turned down.
- **Two ways to steer it, each person picks one:** comments on the ticket and the PR, or the terminal with
  notifications.
- **The window** stays as an optional viewer of the same engine.
- **Approving a flagged item** takes a click in a macOS dialog. Runs are denied the command too.

**The policy on every run:**

- **When a run may start:** a run starts only where `status --json` says `applied`, asked of the installed CLI by
  its root-owned path. Otherwise the item stays queued with a `Waiting:` note (only on an item without a note of its
  own), and the person is told once (`$STATE/once/`).
- **Locked hooks: runs wait.** When Claude Code's managed settings set `allowManagedHooksOnly` (`status`'s
  `hooksLocked`), the reason says to run `sudo blockodile apply`, which writes the default's (it never locks hooks).
  - Claude Code's docs don't say whether a `--settings` hook (`protect-autopilot.sh`) still runs under
    `allowManagedHooksOnly`. **Unverified.**
  - It can't be tested without sudo, and Claude Code has no documented way to point at another managed-settings
    file.
- **Every run gets `BLOCKODILE_RUN=<item id>`,** so the hook treats it as unattended.

- **Fixed in its review:**
  - `hooksLocked` comes from the file, since a failed apply keeps the old knobs;
  - `applied` also needs a readable `rules.json`;
  - each cause has its own reason: not installed, status unreadable (its error in the log), a CLI
    from before the check, `rules.json`, not applied, locked;
  - a new reason replaces the old note and is told;
  - a start you ask for (Run, Continue, Reply, Unpause, Next) says why on each click, never that a
    slot is taken;
  - `_work` checks too;
  - `status` is asked without `BLOCKODILE_ROOT` or `BLOCKODILE_HOME`, which the hook never reads.

**Open:** someone with sudo confirms that `--settings` hooks run under the lock, and then the hold comes out.

**Approving takes a click (2026-11-14):**

- **How the dialog works:** `approve` asks in an `osascript` dialog, with its text passed as an argument
  (`on run argv`). Cancel is the default button, and it gives up after 120 s.
- **The dialog's program** (`AUTOPILOT_DIALOG`) is set only by config.env.
- **The OS is read with `/usr/bin/uname`,** because bash takes `OSTYPE` from the environment: with
  `OSTYPE=linux-gnu`, the dialog was skipped.
- **Commands refused to runs:** `approve`, `continue`, `retry`, `run`, `next`, `unpause`, `_work`
  and `_continue`, through `autopilot.sh` or `blockodile`.
  - Claude Code's `Bash(*…*)` deny patterns and the protect hook both refuse them, anywhere in a
    command and case-sensitively.
  - **Strict on purpose:** a PR body or a search that names one is refused too, and the run rewords it
    or uses a file.
  - **Why:** an anchored version, tried in review, let `env …`, a quoted path and `nohup` through, and
    the automated security review flagged it.
- **A held item stays held:** `start`, `work`, `continue` and `reply` refuse a flagged one, and
  `retry` asks in the dialog.
- **The limit, corrected in review:** this doesn't stop a determined run.
  - The ways around it: `BASH_ENV`, a config and manifest of its own, or writing `.state/` directly.
  - A run that can do that can also start a Claude session of its own.
  - Only the policy hook holds for every session. A real boundary (another macOS user, or an
    engine the run's user can't touch) is the owner's call.
- **Unverified:** that the dialog shows when the window, a GPUI app, calls `approve`.

**One command (2026-11-14):**

- **Where the files go:** `apply` installs the engine in `<install dir>/lib/agent/`. It knows it's
  installed when `../blockodile.mjs` sits beside it, and then keeps your config in
  `~/.config/blockodile/config.env` and its state in `~/.local/state/blockodile/`.
- **Not `~/.blockodile/agent`, as the spec first said.** The policy hook blocks every agent session
  from `~/.blockodile/**`, the owner's own included, and protecting it doesn't stop a determined
  run (the approval's limit, above).
- **The commands:** `blockodile`'s agent commands run the installed engine. `agent install --from`
  moves an existing Autopilot in, and the same launchd label replaces the old tick.
- **The window** drives the installed engine when there is one, and `AUTOPILOT_HOME` still wins.
- **`status --json` says only `agent.installed`,** because the engine asks for it before every run.
- **Review fixes:**
  - **The run hook's path is quoted.** Installed in "Application Support", `sh` split it, and exit
    127 is an allow, so every installed run went unguarded.
  - **The protect hook also refuses writes into the state folder,** wherever it lives
    (`AUTOPILOT_STATE` is exported). It also refuses `blockodile agent` and `blockodile reply`.
  - **`agent install --from` merges the old state** without overwriting, since any engine run makes
    the folder.
  - **`make app` pins the repo only while no engine is installed.**

**Steering by comments (2026-11-14):** [[wiki/architecture/steering-by-comments|Steering by comments]] has how it works.

- **The note's time is the tracker's,** as `comment` prints it, and only later replies count. By the Mac's clock,
  the note itself could pass for your reply, and resume the run with Autopilot's own words.
- **An edited reply doesn't count, and you're told.** Others with write access can edit your comments, as `pr-text`
  already treats them, and a resumed run's message isn't screened.
- **Replies are read where `close_answered` reads** (tick, scan, refresh). A reply taken is `manual`, as a `reply`
  is.
- **Only a run's end posts a note.** A flag, "worker died" and an unreadable ticket never do.
- **A reply on a PR that's merged or closed isn't taken,** as `reply` refuses one.
- **One notification per run window, or per edited or too-long reply,** because a fix round posts several comments
  as you on one PR.
- **The window gets the `talk` row on its Runs page.** Its test holds its settings table to the engine's, and the
  row is the setting, not a new feature.
- **Review fixes:**
  - **The runs that post as you on a thread are all kept** (`runs.jsonl`), and each ends at its note. Before this,
    another item's note, or a comment from an earlier fix round, was taken as your reply. Two items on one PR
    could resume each other forever, and an Autopilot note closed a waiting mention.
  - **One note per thread answers a reply,** so one reply resumes one item, not two runs on one branch.
  - **A GitHub ticket's issue and a mention there are one thread.**
  - **A ticket's PR note goes on this run's own PR, and only one in `REPOS`.**
  - **Taking a reply needs the same note still open,** so a retry or rewrite meanwhile wins. Its PR's state is
    checked first. A session you took over is left alone.
  - **A note that can't be recorded is told,** and a reply during a run still going says to reply once it's done.
