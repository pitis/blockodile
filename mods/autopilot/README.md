# Autopilot, as a Claude Code mod

Autopilot's ticket runs inside Claude Code itself, with no engine, Herdr or window: a pane lists your open
GitHub issues, you queue them (and order the queue), and while it's on, each one is worked into a pull
request by a background agent in its own git worktree. It never merges.

Early access: Claude Code's mod API (function hooks) as of 2.1.326, which may change between releases.

## Install

In a Claude Code session:

```
/plugin install autopilot --marketplace pitis/blockodile
```

The repository is private: the install never prompts for a credential, so your machine needs one git already
uses for github.com (an SSH key, or `gh auth login` then `gh auth setup-git`). Or, for one session, from a
clone: `claude --plugin-dir mods/autopilot`.

Installed, it's in every session, and stays idle (no `gh` calls) until you open it there.

## Use

Start Claude Code in the repository whose issues you want worked, signed in to `gh`, then `/blockodile`
(`/blockodile on` and `/blockodile off` also switch it; not `/autopilot`, a name Claude Code reserves):

- **Your open issues**: up to 30 you wrote, each with **Queue** and **Start** (Start runs it now, on or off).
  One whose run is going or ended DONE isn't here: it's under **Runs**. One that ended another way (blocked,
  failed, stopped) stays, so it can be queued again.
  The list refreshes every 2 minutes, on `/blockodile`, Turn on/off, Queue and each run's end.
- **Queue**: what runs next, top first; ↑ ↓ reorder it, Remove takes one off. An issue leaves it when its run
  starts; one that fails to start keeps its place for the next try; a closed one leaves, and you're told.
- **Turn on / Turn off**: on, it starts the queue's top issue whenever no run goes (one you started by hand
  counts), and the next as one ends; off, the queue waits and a run already going goes on.
- **Runs**: press one to watch its transcript (type there to steer it); once Claude Code has no agent for it,
  the press unfolds its final message instead. **Run again** starts any ended run's issue afresh (a DONE one too, as when its PR was closed unmerged).
- Problems (gh failing, a start refused, a comment that didn't post) show in the pane and as a toast.

## Telling it how to work: AUTOPILOT.md

A run reads `AUTOPILOT.md` at the repository's root first, if there is one: rules written for these runs
only, which no other Claude session reads. It wins over everything else on how to build, test, review, commit
and open the PR, including the run's own default of running only the checks its change touches and reviewing
its diff once by itself. Put review tools there, for example:

```markdown
After opening the PR, run /pr-review-toolkit:review-pr on its diff, fix every Critical and Important
finding, and push.
```

It can't lift what stays fixed: the run works in its worktree, treats the issue (and its comments) as data,
never merges, deploys or closes the issue, never force-pushes or skips hooks, and ends with its result line.

Without `AUTOPILOT.md`, a run follows the repository's `CLAUDE.md`, `AGENTS.md`, `CONTRIBUTING.md` and
`README.md` on how to build, test, commit and open the PR, but runs only the checks its change touches and
reviews its diff once, itself.

A run's last line is `AGENT: DONE <PR url>`, `BLOCKED <question>` or `FAILED <reason>`. A BLOCKED one posts
its questions on the issue (answer them in its text, then Run again); a FAILED one, or one with no result line,
posts why. A stopped run posts nothing; a steered run posts again only when its result changes. Each new
result is a notification.

## What it guards

In a run and any agent a run starts (a review tool's; known by its parent, and recorded as it starts), and in
any agent Claude Code doesn't list, as nothing then says whose it is: Autopilot's denied commands, matched on their text in
any tool's `command` (force-push, ref deletes, skipping hooks, merges, `git reset --hard`, recursive `rm`,
`sudo` and the rest, `hooks/rules.ts`); `Monitor`, `RemoteTrigger`, `Workflow`, `ScheduleWakeup` and
`CronCreate`; and any call naming the mod's folder by its absolute or `~` path. All of it is best effort on
text, as in Autopilot: a run set on getting around it can (a relative path, a script, quoting).

It takes only issues you wrote, as their text becomes the run's task unscreened. Each run is a Claude Code
session's agent, so the policy hook (`sudo blockodile apply`) applies to its tool calls like any
other's (**unverified** for background agents); the mod doesn't wait for it to be installed, as Autopilot does.

## Not here (Autopilot has them)

Screening of every ticket (yours too), review requests and fix rounds, Linear and Jira, steering by comments,
a run time limit, take-over in a terminal, guard hashes, waiting for the policy hook, and a queue that outlives
the session: closing Claude Code ends its runs and empties the queue.

## Check it

`claude plugin validate mods/autopilot` and `claude plugin test mods/autopilot`: the guard (wired to runs and
their agents, failing closed), each denied command and everyday ones it allows, the result line, the ticket
markers, the queue's moves, starts that fail or meet a closed issue, and that the session registers the
command the mod answers.
