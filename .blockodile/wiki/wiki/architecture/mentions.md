---
type: architecture
project: blockodile
tags: [autopilot, desktop, menu-bar, github]
created: 2026-11-11
updated: 2026-12-03
sources:
  [
    autopilot.sh,
    providers/code/github.sh,
    prompts/mention.md,
    test/run.sh,
    apps/desktop/src/bar_panel.rs,
    apps/desktop/src/model.rs,
  ]
---

# @mentions

Someone else's @mention of you on a PR or issue in `REPOS` becomes an item whose run answers on the
thread: `enqueue_mentions`, `close_answered`, `replied_after` and `mentions-on|off`. Every mention is
one item of its own: it never resumes a ticket's session or starts a review. Beside
[[wiki/architecture/my-prs|My PRs]] on the panel's Reviews tab.

Built by an Autopilot run (2026-11-11), reviewed and fixed 2026-11-12 with the owner's three calls
below.

- **Off until switched on** (the owner, 2026-11-12: it posts as them). `mentions-on` writes
  `$STATE/MENTIONS_ON` and drops `mentions-since`, so the next read only notes the time: **off
  means left alone**, never kept for later. `mentions-off` also skips the mention items waiting to
  start ("Mentions switched off"), and works while a change waits for approval, as Pause does.
  `mentions-on` says so when `REPOS` is empty. `json` says `mentions: true|false`; the panel's
  switch is the second one on the Reviews tab's Autopilot card.
- **What counts** (`providers/code/github.sh mentions <since>`): a comment, or a new issue's or
  PR's own text, by someone else that tags `@<me>` (not `@<me>-bot`, not inside a quoted `>`
  line), made after `since`, on what GitHub search finds with `mentions:<me> updated:>=<since>
  repo:<each of REPOS>`. Each line says whether its author is an owner, member or collaborator,
  and who off the team wrote anywhere in the thread (`threadOutsiders`). On a PR of mine the
  inline comments are the fix rounds' (they answer each one), so they aren't read here. Review
  bodies aren't read. **A failed read of any thread fails the whole read**: the engine reads
  again from the same time.
- **Only `REPOS`**: with `REPOS` empty nothing counts, because on their own repository anyone is an
  OWNER, so "trusted" would mean nothing.
- **Each read goes 15 minutes back**: GitHub's search finds a comment some time after it is made
  (lag **unverified**). A thread's item keeps `since`, its newest mention taken, so a mention is
  never taken twice.
- **The item** (`enqueue_mentions`, on tick, `scan` and `refresh`): `mention-<repo>-<n>`, one
  per thread, in the reviews' lane, with `askedBy`, `since`, `mentions` (bodies escaped as
  pr-text's) and a `round` count. A new mention on a thread whose item is queued, flagged or
  blocked is taken into it; one whose run is running or paused waits: `mentions-since` stays at
  it, so it is read again once that run is over. A done, failed or skipped one starts a new round.
  The first read only writes `mentions-since`.
- **Waits for approval** (`flagged`) when an outsider wrote the mention or anywhere in the
  thread (the run reads it all), or after 3 rounds on the thread (two Autopilots could answer each
  other). Its notification says it waits.
- **The run** (`prompts/mention.md`): its text, and what is screened, is the mentions and the
  whole thread (`pr-text`, which now reads an issue too through `issueOrPullRequest`; your own
  comments are skipped by the screen, as for reviews). All of it is data. It replies on the thread
  (posting as the owner), posts nothing and ends DONE "no reply needed" for a cc, an FYI or a
  thanks (the owner's call), or ends BLOCKED, which shows in *Needs you*. Its reply is public: only
  from this thread and repository. Denied: the reviews' tools (no commit, push, PR edit or close)
  and `gh pr review`, `gh pr merge`, `gh issue close`, `gh issue edit`, `gh auth token`.
- **Closing by itself** (`close_answered`, before the polls): a blocked, flagged or not yet started
  mention is `skipped` once its PR is merged or closed (an issue has no PR state, so only a reply
  closes it), or once you replied after it (`replied` gives your comments' and reviews' times).
  **Autopilot's runs post as you**: a time inside another item's run on the same thread
  (`started` to `finished`) isn't your answer. For a blocked item "after" means after its own run
  ended. A done mention's DONE link (`…#issuecomment-…`) is cut at `#` by `run_pr_state`, so it
  leaves the list once its PR ends.
- **Tested** (`test/run.sh` "# mentions"): each rule above, each seen failing with its fix undone,
  except the run's prompt wording. The window: `mentions` parsed (absent means off), the kind's
  lane, noun and label, the actions' argv, Off going ahead of an approval.
- **Unverified:** a live search on GitHub and its lag, and the panel's switch on screen.
- **Not built:** a closed issue doesn't close its mention (only a reply does); the panel lists
  running mentions under "Reviewing for others".
