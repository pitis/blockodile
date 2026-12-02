---
type: architecture
project: blockodile
tags: [autopilot, agent, comments, providers]
created: 2026-11-14
updated: 2026-12-03
sources:
  [
    autopilot.sh,
    providers/common.sh,
    providers/tickets/github.sh,
    providers/tickets/jira.sh,
    providers/tickets/linear.sh,
    providers/code/github.sh,
    test/run.sh,
    docs/superpowers/specs/2026-11-13-blockodile-agent-design.md,
    docs/superpowers/plans/2026-11-14-steering-by-comments.md,
  ]
---

# Steering by comments

Section 3 of [[wiki/decisions/2026-11-13-blockodile-agent|Blockodile becomes the agent]]. `TALK` (config.env)
or `talk` (settings.json's guarded `autopilot` object, and a row on the window's Runs page) is `terminal`, the
default, or `comments`. Any other value is the terminal, and `doctor` warns.

## The note

`finalize` posts it under `talk_on`, which needs `TALK=comments`, plus a tracker with `replies` for a ticket or a
code host with them for a PR. Only GitHub, Jira and Linear have them:
`shortcut: comments only on GitHub, Jira and Linear; add the other hosts when a team asks`.

- **On the ticket:** a blocked ticket's questions or single question, and a ticket run that failed with no PR.
- **On the PR:** a ticket run that's behind or failed with a PR, and a fix round that failed or got blocked. For a
  ticket it's this run's own PR (the marker's first link, not the record's `.prs`, which may be an earlier, merged
  one), and only one in `REPOS`, since a run may name a stranger's PR. These say
  `Autopilot stopped: <the run's words>`.
- **Every note ends with `REPLY_HERE`.** The run's words go out only when `public_words` passes them: `JQ_PLAIN`,
  500 characters at most. Otherwise the note says `its log has the details`.
- **`post_note` records `.thread`** (`{key}`, or `{repo, number, url}`) **and `.noteAt`.** `.noteAt` is the time
  `comment` printed, as the tracker gave it, in UTC. `work` deletes both whenever a run starts.
- **When a note can't be recorded,** say it timed out after the post or its time can't be read, the person is
  notified to answer with `blockodile reply`.
- **One note per thread:** a newer note on the same ticket or PR drops `.noteAt` from the others, so one reply
  resumes one item.
- **`finalize` appends every run to `$STATE/runs.jsonl`:** `{id, key, repo, number, prs, started, finished}`, with
  `finished` taken after its posts (`shortcut:` never pruned). A record keeps only its latest run, and a fix round
  or mention rewrites it.
- **Never a note:** reviews, mentions and findings (their kind never reaches that code), a flag (set in `work`,
  never in `finalize`), "worker died", or an unreadable ticket.

## The reply

`take_replies` runs after `close_answered` in `tick`, `scan` and `refresh`, under `TALK=comments` only.

- **What it reads:** items that are `blocked`, `failed` or `behind`, have `.noteAt`, `.thread` and `.session`, and
  have no pid (a session you took over). It first asks the PR's state, the thread's or the ticket's own: merged or
  closed drops `.noteAt`. Then it reads `replies <thread> <noteAt>`: your comments after the note, as
  `{at, edited, text}`.
- **What it takes:** the first reply, by time, that's unedited, outside every run window on that thread, at most
  `REPLY_MAX` long, with some text in it.
  - `RUNS_JQ`'s `runs($t)` gives the windows, over the items and `runs.jsonl`. They come from items with the same
    key, or the same repo and number: a mention on a GitHub ticket's issue, and that ticket on a mention's thread.
    They also come from items whose `.prs` holds the PR.
  - A window ends at the run's note.
  - The held item's own runs are left out, since its note came after them and the Mac's clock may run ahead.
  - `close_answered` shares the windows, so Autopilot's notes never close a waiting mention.
- **What taking it does:** it writes `reply_msg "on its ticket|on its PR"` as `.resumeMsg`, then `queued`,
  `manual`, and deletes `.noteAt`. This happens only while `.noteAt` is still the one read, the item is still held,
  and no pid holds it. A run that started, a retry or a fix round rewritten meanwhile is past it.
  `reply_msg` is also the `reply` command's message, with "from the window".
- **When it takes none:**
  - none counts: `once "reply-$id"` says why. It tells once while the run goes ("reply again once it's done") and
    once when it's over, or once per edited or too-long reply.

## Providers

- `comment` prints the posted comment's time. GitHub's goes through `gh api …/issues/N/comments -f body=`.
- `replies` is in GitHub tickets, Jira and Linear, and in the GitHub code host on `<repo> <n> <since>`. `replied`
  stays for `close_answered`.
- `UTC_JQ` turns Jira's `+0100` and milliseconds into `…Z`.
- "Yours" means:
  - GitHub: `user.login`;
  - Jira: the `accountId` from `/myself`;
  - Linear: `user.isMe`.
- "Edited" means:
  - GitHub: `created_at != updated_at`;
  - Jira: `created != updated`, to the second;
  - Linear: `editedAt`.
- A time `utc` can't read fails the read, and never drops the comment.
- Jira and Linear read 100 comments a ticket (`shortcut:`).

## One engine per person

`doctor` reads the `…/autopilot.sh` the launchd plist runs and warns when it isn't this engine
(`shortcut: launchd only`). A second Mac running the same person's agent isn't supported: each engine knows only its
own runs, so the other's posts would look like your replies.

**Unverified:** the real Jira, Linear and GitHub APIs. Only the fakes in `test/fakes` have been run.
