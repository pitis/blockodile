---
type: architecture
project: blockodile
tags: [autopilot, claude-code, mod]
created: 2026-11-17
updated: 2026-12-03
sources:
  [
    mods/autopilot/hooks/register.tsx,
    mods/autopilot/hooks/rules.ts,
    mods/autopilot/tests,
    mods/autopilot/README.md,
    .claude-plugin/marketplace.json,
    .prettierignore,
  ]
---

# Autopilot as a Claude Code mod

An experiment: Autopilot's ticket runs with no engine, Herdr or window, as a mod (a plugin of
function hooks, Claude Code 2.1.326, early access) in `mods/autopilot/`. The repo root's
`.claude-plugin/marketplace.json` lists it, so `/plugin install autopilot --marketplace pitis/blockodile`
installs it.

## How it works

- **`session.start`** registers the agent type `autopilot:ticket` (`isolation: 'worktree'`, `background: true`,
  its system prompt `AGENT_PROMPT`, Autopilot's `prompts/ticket.md` adapted; the tools in `NEVER` withheld) and
  a 2-minute `$.clock.every` tick. It doesn't await the first tick, so no session's first prompt waits on `gh`.
  Then it registers `/blockodile` (`[on|off]`), the command that opens the pane. A refusal of either is a
  transcript line, not a skipped hook.
- **`tick`** does nothing until `/blockodile` has opened the mod in the session (state `opened`) or it's on:
  installed, it loads in every session. Then it refreshes your open issues (`gh issue list --author @me`, 30),
  and while on starts the queue's head if fewer than `AT_ONCE` (1) runs go, Start's included. The capacity
  check and `start`'s first line (`starting.add`) have no `await` between them, so two ticks can't both pass.
- **`start`** reads the issue fresh (`gh issue view`, with `state`: a closed one leaves the queue, you're
  told), spawns the agent with the issue between `<<<TICKET`/`TICKET>>>` markers (`ticketPrompt`), records the
  run (one row per issue) and only then takes the issue off the queue: a failed start keeps its place.
- **`turn.complete`** for a run's agent maps `reason` (`aborted` = stopped, `refusal`, `error`) or parses the
  last `AGENT: DONE|BLOCKED|FAILED` line (`parseResult`, tolerant of `**`/backticks and trailing text), keeps
  the end of its final message, and, for a new result not from a stop, comments BLOCKED and FAILED on the issue
  and notifies (a toast when no notification channel). A failed comment is reported.
- **The guard** (`tool.call`, `isGuarded`) holds a run and any agent under it, known three ways: `isRunAgent`
  walks `parentId` in `$.agent.list()`, a run's own record, and `children`, which an `agent.spawn` hook fills
  as a guarded agent starts one (`parentAgentId`). An agent the list doesn't hold is guarded too (fail closed).
  It refuses the tools in `NEVER` (Monitor runs shell commands it wouldn't read), any `command` text
  `blockedReason` refuses (Autopilot's `DENIED_TOOLS` as regexes; `git` patterns match the real subcommand
  after git's own options, quoted values and `--git-dir x` included; `sudo` where a command starts, after
  `env`, `FOO=1`, `xargs`, backticks, `$(` or `-exec`), and any call naming the mod's folder by its absolute or
  `~` path.
  Its `.catch` denies when it fails before calling `next`. Best effort on text, like Autopilot's.
- **`AUTOPILOT.md`** at the repo root, read first by a run, wins over the repo's other instructions and the
  prompt's own limits on checks and review (it's where review tools go), but can't lift the fixed rules.
- **The pane's open issues** leave out each issue whose run is going or ended DONE (`startable`): Runs lists
  it. One that ended another way (blocked, failed, stopped, no result) stays, with Queue and Start, so it can
  wait its turn: Run again starts at once, past `AT_ONCE`, as Start does. Every ended run has Run again, a
  DONE one's too (its PR closed unmerged, or a wrong DONE). An issue goes when its PR's merge closes it, at
  the next refresh.
- **Problems** go to state `problem`, shown in the pane until the next good refresh, and a toast once per
  distinct text: the status line is overwritten by every `showStatus`.
- **State** is the session's (`$.state`: `on`, `runs`, `issues`, `queued`, `unfolded`, `problem`, `opened`):
  it survives a hot reload; whether it survives a resumed session is **unverified**. The pane reads it.

## Traps

- **Claude Code reserves `autopilot`** (with `bugfix`, `dashboard`, `deep-research`, `docs`, `investigate`, as
  seen in the 2.1.326 binary) for plugin skills of its own: `$.command.register({ name: 'autopilot' })` is
  refused. **`command.run` fires only for a command Claude Code knows**, registered or built in: an unregistered
  `/autopilot` answers "Unknown command" and never reaches the mod, though the test kit runs any `command.run`
  hook. So the mod registers `/blockodile` (fixed 2026-11-17: in a 2.1.326 session `/autopilot` answered
  "Unknown command", so nothing opened the mod).
- **A refused registration throws**, for a built-in's, a user's, a plugin's or an MCP server's name, or one
  another plugin took first. Uncaught, it skips the rest of `session.start` (it once took the tick's
  `$.clock.every` with it), and outside a watched `--plugin-dir` only the debug log says why (read from the binary, **unverified** live). Both of the mod's
  registrations `.catch` it into a transcript line (`$.ui.log`): "Autopilot couldn't register …".
- **A Box's text squeezes its siblings:** a row's long title cut its Start button (`[ Star`) until the buttons'
  Box took `flexShrink={0}`.
- **`$.ui.status` is shown after the plugin's name**: text starting `autopilot:` reads twice.
- **`$.ui.view({ agentId })` answers `{ deny }`** ("no agent under that id") once a run's agent is gone, as after
  you stop it: the press then unfolds its final message.
- **`claude plugin validate` refuses a local named `on`** inside `register` (it shadows `on(...)`), and a state
  contract must write each key's shape inline in `interface PluginState`.
- **Imports between the mod's files have no extension** (`'./rules'`): `.ts` fails the type check.
- **The test kit:** a stand-in for a call on `$` answers `{ value }`; `agent.spawn` is an event that answers
  `{ model }` itself, its input arrives as the Agent tool's (`subagent_type`), and the engine drops a hook's
  `agentId`, so a test can't watch a run start. The test `$` has no `state`: check the pane with `find`.
- **`.prettierignore`'s Autopilot lines are unanchored** (`hooks`, `README.md`): two `!mods/autopilot/…` lines
  re-include the mod.

## Not here

Screening of every ticket (it takes only issues you wrote), review requests, Linear and Jira, steering by
comments, a run time limit, take-over, guard hashes, waiting for the policy hook, a queue that outlives the
session.
