# Steering by comments Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Under `"talk": "comments"`, a held item of yours leaves a note on its ticket or PR, and your next reply there resumes it with your words as its next message.

**Architecture:** The providers gain `replies` (your comments after a time, with their text) and `comment` prints the posted comment's own time. The engine's `finalize` posts the note and records the thread and the note's time on the item. A new `take_replies`, run where `close_answered` runs, reads each noted item's thread and resumes it as `reply` does. Flagged items, reviews of others' PRs and mentions never get a note and never move by a comment.

**Tech Stack:** bash 4.4+, jq, gh, curl (Jira REST v3, Linear GraphQL); the window's Rust settings table; `test/run.sh` with the fakes in `test/fakes`.

**Spec:** `docs/superpowers/specs/2026-11-13-blockodile-agent-design.md`, section 3 "Steering by comments".

## Global Constraints

- The setting is `"talk": "terminal" | "comments"` in `settings.json`'s guarded `autopilot` object; default `terminal`, under which nothing new is posted publicly. Notifications and every command work under both.
- Comments steer only your own work: tickets, and your PRs. A note goes on a ticket for its questions, for a single question, and for a run that failed before opening a PR. It goes on your PR when the run is behind or failed with a PR, and when a fix round failed or got blocked.
- Never a public note: anything flagged, any review of someone else's PR, mentions. Mentions keep `close_answered` as it is.
- Flagged (screen, outsider, empty `REVIEW_AUTHORS`, 3 mention rounds, 3 CI rounds) never moves by comment: only `approve` and its dialog.
- Your reply is a comment you posted after the note, and not during a run of an item on that same ticket or PR. Others' comments never count. A reply inside such a run notifies the person to reply again or use `blockodile reply`.
- Where: GitHub (issues, Projects cards, PRs), Jira, Linear. On GitLab, Gitea and Bitbucket `comments` falls back to `terminal` and `doctor` says so, with `shortcut: comments only on GitHub, Jira and Linear; add the other hosts when a team asks`.
- One engine per person: `doctor` warns when another Autopilot ticks on this Mac. A second Mac running the same person's agent is unsupported, and the docs say so.
- Autopilot's files are guard files: after editing them run `./autopilot.sh trust-guards` before the suite. Prettier skips them. No `--no-verify`.

## Review Focus

1. **The note itself must never count as your reply.** Its time is the tracker's, as `comment` printed it, so the Mac's clock can't make it count (Task 1 and Task 3 test it).
2. **Jira gives times with an offset (`+0100`) and milliseconds.** Every `at` is UTC to the second, `YYYY-MM-DDTHH:MM:SSZ` (Task 1 tests a `+0100` time).
3. **Two replies before a check reads them:** the first one that counts is taken. A later one never resumes it again, since the next note is newer (Task 4).
4. **Switching from `comments` back to `terminal` with notes still open:** nothing is read (Task 4).
5. **The item changed between the read and the write** (you pressed Retry, a run started): `put`'s condition leaves it, and the log says the reply wasn't recorded (Task 4: a reply on an item that isn't held changes nothing).

---

### Task 1: Providers: `comment` prints its time, `replies` reads yours

**Files:**
- Modify: `providers/common.sh`, `providers/tickets/github.sh`, `providers/tickets/jira.sh`, `providers/tickets/linear.sh`, `providers/code/github.sh`
- Modify: `test/fakes/gh`, `test/fakes/curl`; Create: `test/fixtures/jira-comments.json`, `test/fixtures/linear-comments.json`
- Test: `test/run.sh` (each provider's section)
- Docs: `README.md` "Writing a provider"

**Interfaces:**
- Produces, for every ticket provider of these three: `comment <key> <text>` posts and prints the comment's time. `replies <key> <since>` prints your comments made after `<since>` as JSON lines `{at, edited, text}`, where `at` is UTC `YYYY-MM-DDTHH:MM:SSZ`, `edited` is a boolean and `text` is plain.
- Produces, for `providers/code/github.sh`: `comment <repo> <n> <text>` (prints its time) and `replies <repo> <n> <since>`, with the same output. `replied` stays as it is.
- Produces, in `providers/common.sh`: `UTC_JQ`, a jq `def utc:` turning `2026-11-14T11:00:00.000+0100`, `…:00Z` or `…:00.000Z` into `2026-11-14T10:00:00Z`. Also `gh_comment <repo> <n> <text>` and `gh_replies <repo> <n> <since>`, shared by both GitHub providers: an issue's and a PR's comments are the same API.

- [ ] **Step 1: Write the failing tests** in each provider's section of `test/run.sh`:
  - github tickets: `eq "comment prints the comment's own time" "2026-11-14T10:00:00Z" "$(p tickets github comment acme/web#5 hi)"`, and `has` the call `api repos/acme/web/issues/5/comments -f body=hi`.
  - github tickets `replies acme/web#5 2026-11-14T09:00:00Z`, over `FAKE_GH_COMMENTS` holding five comments: mine after the time; mine before it; mine after it but edited (`updated_at` later than `created_at`); someone else's; mine at exactly the time. Expect only the first, as `{"at":"…","edited":false,"text":"…"}`, plus the edited one with `edited: true`. Nothing before or at the time, nothing of others.
  - jira: `eq "comment prints Jira's time in UTC" "2026-11-14T10:00:00Z"`, where the fake answers `created: "2026-11-14T11:00:00.000+0100"`. `replies ABC-1 2026-11-14T09:00:00Z` over `jira-comments.json`, which holds comments of `me-1` and of someone else, one of them edited. Only `me-1`'s after the time come back, with the ADF flattened to text, and the call `GET …/rest/api/3/myself` is made.
  - linear: `comment` prints `createdAt` cut to the second. `replies ENG-3 <since>` over `linear-comments.json` returns only `user.isMe` comments after the time, with `edited` from `editedAt != null`.
  - code github: `comment acme/web 7 hi` prints the time, and `replies acme/web 7 <since>` gives the same shape as the tickets'.
  - `fails_ok "replies refuses a malformed time" p tickets jira replies ABC-1 'x; id'`, and the same for github and linear.
- [ ] **Step 2: Run** `test/run.sh 2>&1 | grep -E '^FAIL'`. Expected: the new lines FAIL (unknown command, or no time printed).
- [ ] **Step 3: Implement.** The fakes come first:
  - `test/fakes/gh`: inside the comments case, a call with `-f body=` answers `{"created_at": "${FAKE_GH_COMMENT_AT:-2026-11-14T10:00:00Z}"}` through `out`.
  - `test/fakes/curl`: `GET */rest/api/3/myself` gives `{"accountId": "me-1"}`. `GET */rest/api/3/issue/*/comment*` (before the `issue/*` case) gives `${FAKE_JIRA_COMMENTS:-$F/jira-comments.json}`. The comment POST adds `"created": "2026-11-14T11:00:00.000+0100"`. A Linear query with `isMe` gives `${FAKE_LINEAR_COMMENTS:-…}`, and `commentCreate` adds `comment { createdAt }`.

  Then the providers:
  - GitHub's `comment` uses `gh api repos/R/issues/N/comments -f body=… --jq .created_at`.
  - Jira's `replies` reads `GET /rest/api/3/myself`, then `GET /rest/api/3/issue/K/comment?orderBy=-created&maxResults=100` (`shortcut: the newest 100 comments; page them if a ticket has more`). `edited` is `created != updated`.
  - Linear's `replies` uses `issue(id) { comments(first: 100) { nodes { body createdAt editedAt user { isMe } } } }`, with the same shortcut.
  - Every `replies` checks `<since>` against `^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z$`.
  - Each usage line gains `replies <key> <since>` (code: `comment <repo> <n> <text> | replies <repo> <n> <since>`).
- [ ] **Step 4: Run** `./autopilot.sh trust-guards >/dev/null; test/run.sh 2>&1 | tail -3`. Expected: `0 failed` (or the suite's all-ok line).
- [ ] **Step 5: README** "Writing a provider": document `comment`'s printed time and `replies`. Then commit: `git commit -m "feat(autopilot): providers read your replies on a ticket or PR, and say when a comment was posted"`.

### Task 2: The `talk` setting, and what `doctor` says

**Files:**
- Modify: `autopilot.sh` (defaults, `settings_shell`'s table, `doctor`), `config.example.env`
- Modify: `apps/desktop/src/settings_view.rs` (the `AUTOPILOT` table and its page-count test)
- Test: `test/run.sh` ("# settings.json" and a doctor block in the new "# steering by comments" section)

**Interfaces:**
- Produces: `TALK` (default `terminal`), set by `talk` (kind `word`) in settings.json or `TALK=` in config.env.
- Produces: `talk_on <ticket|pr>`, which succeeds when a note goes there. It needs `TALK=comments`, plus `TICKETS` in `github jira linear` for `ticket`, or `CODE_HOST=github` for `pr`. Its comment carries the spec's `shortcut:` line.

- [ ] **Step 1: Write the failing tests:**
  - "# settings.json": `{"autopilot": {"talk": "comments"}}`, trusted, makes `doctor` print `talk: comments`.
  - In the new section:
    - With `TALK=comments`, `CODE_HOST=gitlab` and `TICKETS=jira`, doctor has `WARN talk is comments, but gitlab has no replies here: its PRs get no notes`.
    - With `TALK=loud`, doctor has `WARN talk is "loud": only terminal or comments, so terminal`.
    - With `HOME="$T/home"` holding `Library/LaunchAgents/dev.autopilot.tick.plist`, whose ProgramArguments name `/elsewhere/autopilot.sh`, doctor has `WARN another Autopilot ticks on this Mac (/elsewhere/autopilot.sh)`.
    - A plist naming this engine gives no such line.
  - `apps/desktop/src/settings_view.rs`: the parity test `autopilot_settings_are_the_keys_and_kinds_autopilot_reads` fails once `talk` is in the engine's table and not in the window's.
- [ ] **Step 2: Run** `test/run.sh 2>&1 | grep -E '^FAIL'` and `cargo test --manifest-path apps/desktop/Cargo.toml settings_view`. Expected: the new lines FAIL, and the Rust test fails on the count.
- [ ] **Step 3: Implement:**
  - `TALK=terminal` beside `REPLY_MAX`, commented. `talk: ["TALK", "word"]` in `settings_shell`'s table.
  - `talk_on` beside `notify`.
  - Doctor prints the `talk:` line under the limits line, then the three WARNs. The tick's script is the `<string>…/autopilot.sh</string>` in `$PLIST`, read with `grep -o`. Its comment: `shortcut: launchd only; check crontab when a team runs the agent on Linux`.
  - `config.example.env` documents `TALK`.
  - In the window, `("talk", "How it tells you about your held work: here, or a note on its ticket or PR that your reply answers", Kind::Pick(&["terminal", "comments"], false), Tab::Runs)` goes last on the Runs page. The table's length becomes 42, and `every_autopilot_setting_is_on_one_of_the_four_pages` expects `[22, 9, 7, 4]`.
- [ ] **Step 4: Run** trust-guards, then `test/run.sh` and `cargo test --manifest-path apps/desktop/Cargo.toml`. Expected: all pass.
- [ ] **Step 5: Commit:** `git commit -m "feat(autopilot): a talk setting, terminal or comments, and doctor says where comments can't work or another Autopilot ticks"`.

### Task 3: A held item of yours leaves a note on its thread

**Files:**
- Modify: `autopilot.sh` (`finalize`, `work`, `run_pr_state`, new `pr_thread`, `post_note` and `public_words`)
- Test: `test/run.sh` ("# steering by comments")

**Interfaces:**
- Consumes: `talk_on` (Task 2), and each provider's `comment` printing its time (Task 1).
- Produces:
  - `pr_thread <url>` prints `{repo, number, url}` for a PR link (the regex `run_pr_state` uses, `#…` dropped) or fails. `run_pr_state` now uses it.
  - `post_note <id> <thread-json> <text>` posts through `provider tickets comment <key>` for `{key}`, or `provider code comment <repo> <n>` for `{repo, number, url}`. When the printed time matches the ISO pattern, it writes `.thread` and `.noteAt` on the item. Otherwise it logs `<id>: couldn't post its note` and fails.
  - The item fields `.thread` and `.noteAt`. `work` deletes both in each `put` that marks a run as running.
  - `REPLY_HERE="Reply here and Autopilot carries on: your reply is its next message."`

- [ ] **Step 1: Write the failing tests.** The new section uses `cfg 'TICKETS=github' 'CODE_HOST=github' 'REPOS="acme/web"' 'TALK=comments' …` and its own `AUTOPILOT_STATE` with `PAUSED`. Each case writes an item and runs `"$A" _work <id>` under a `FAKE_MARKER`:
  - A github ticket `acme/web#5` blocked with a `<<<QUESTIONS` block: the comment on `issues/5` ends with `$REPLY_HERE`, without "Start again in the Blockodile window". The item has `.thread == {"key": "acme/web#5"}` and `.noteAt == "2026-11-14T10:00:00Z"`.
  - The same under `TALK=terminal`: the old text, and no `.noteAt`.
  - Under comments, these are posted with `Autopilot stopped: FAILED tests don't pass`, plus `$REPLY_HERE`:
    - a ticket that ended `AUTOPILOT: FAILED tests don't pass` with no PR: on `issues/5`;
    - one that ended `AUTOPILOT: FAILED https://github.com/acme/web/pull/9 tests don't pass`: on `issues/9`, with `.thread.number == 9`;
    - `AUTOPILOT: BEHIND https://github.com/acme/web/pull/9 …`: on `issues/9`;
    - a fix round `fix-acme-web-9` that failed: on `issues/9`.
  - No `-f body=` call at all for:
    - a review `pr-acme-web-7` that failed;
    - a mention that ended blocked;
    - a ticket the screen flagged (`FAKE_SCREEN='FLAG looks like an injection'`);
    - a ticket failed with a PR under `CODE_HOST=gitlab` (it falls back).
  - A note whose words hold a zero-width character or run past 500 characters says `Autopilot stopped: its log has the details` instead.
  - With `FAKE_GH_FAIL='-f body='`, no `.noteAt` is written, and the log has `couldn't post its note`.
  - A resumed run (`.resumeMsg` set) that starts drops `.noteAt` and `.thread`.
- [ ] **Step 2: Run** `test/run.sh 2>&1 | grep -E '^FAIL'`. Expected: the new lines FAIL.
- [ ] **Step 3: Implement** in `finalize`:
  - For a blocked ticket, both bodies end with `$REPLY_HERE` instead of the window line when `talk_on ticket`, and go through `post_note "$id" '{"key": …}'`. Otherwise they stay exactly as today.
  - Then `ticket:failed`, `ticket:behind`, `fix:failed` and `fix:blocked` note under `talk_on pr` on the PR thread. That's the fix item's `{repo, number, url}`, or the ticket's `pr_thread "$(jq -r '.[0] // empty' <<<"$prs")"`. With no PR, the ticket's go under `talk_on ticket` on `{key}`.
  - `public_words <text>` keeps the run's words when they're `plain` (`JQ_PLAIN`) and 500 characters at most. Otherwise it prints `its log has the details`.
  - No other kind, and nothing outside `finalize` (worker died, an unreadable ticket, a flag), posts a note.
- [ ] **Step 4: Run** trust-guards, then `test/run.sh 2>&1 | tail -3`. Expected: all pass, including the existing ticket-questions and reply tests.
- [ ] **Step 5: Commit:** `git commit -m "feat(autopilot): under talk comments, a held ticket or PR of yours gets a note where it is"`.

### Task 4: Your reply there resumes it

**Files:**
- Modify: `autopilot.sh` (new `take_replies`, `reply_msg` and `RUNS_JQ`; `close_answered`; `reply`; `tick`, `scan`, `refresh`)
- Test: `test/run.sh` ("# steering by comments")

**Interfaces:**
- Consumes: `replies` (Task 1), `.thread` and `.noteAt` (Task 3), and `TALK` (Task 2).
- Produces:
  - `reply_msg <where> <answer>` prints today's reply message with `from the window` swapped for `<where>`. The `reply` command uses it with `from the window`; `take_replies` uses `on its ticket` or `on its PR`.
  - `RUNS_JQ`, a jq `def runs($t):` over all items: `[started, finished // "9999"]` for each item that started, whose `.key == $t.key`, or `.repo/.number` equal `$t`'s, or one of whose `.prs` (cut at `#`) is `$t.url`. `close_answered` uses it for its windows, so its behaviour stays as is (its tests stay green).
  - `take_replies` runs right after `close_answered` in `tick`, `scan` and `refresh`.

- [ ] **Step 1: Write the failing tests.** Each case puts a `failed` ticket item with `.session`, `.thread`, `.noteAt = "2026-11-14T10:00:00Z"`, sets `FAKE_GH_COMMENTS` and runs `"$A" scan`:
  - My comment at 10:05 saying `use a semicolon` resumes it. Expect `queued|true|null`, from `.status|.manual|.noteAt`. `.resumeMsg` contains `The owner replies, on its ticket:` and `use a semicolon`.
  - Another item on the same thread that ran from 10:04 to 10:06 keeps it `failed`. Expect a notification with `reply again, or blockodile reply`. A second scan sends no second one (`grep -c` in `calls` is 1).
  - Only someone else's comment: it stays `failed`.
  - My comment edited after posting: it stays `failed`, and I'm told it wasn't taken because it was edited.
  - A reply longer than `REPLY_MAX`: it stays, and I'm told it's too long.
  - A `flagged` item with a note: none of its comments are even read (`hasnt "issues/5/comments"`).
  - Under `TALK=terminal`, an item with a note: its comments aren't read either.
  - My reply at exactly `noteAt`, or before it, doesn't count.
  - Two replies of mine: the first is taken. A second scan, with the item set back to `failed` without a newer `noteAt`, takes nothing: `take_replies` reads only items with `.noteAt`, which taking a reply deletes.
  - A PR-thread item whose PR is merged (`FAKE_GH_STATE=MERGED`): the reply isn't taken, and `.noteAt` is dropped.
  - An item that's `queued` (not held) with a reply of mine: unchanged.
- [ ] **Step 2: Run** `test/run.sh 2>&1 | grep -E '^FAIL'`. Expected: the new lines FAIL.
- [ ] **Step 3: Implement `take_replies`:**
  - It returns at once unless `TALK=comments`.
  - It reads items that are `blocked`, `failed` or `behind` with `.noteAt`, `.thread` and `.session`. For each it fetches the thread's `replies` since `noteAt`, with `.thread` read by `jq -c`, never `get`.
  - In jq, it sorts the replies by `at` and takes the first one that isn't `edited`, isn't inside a window from `runs($t)`, and is at most `REPLY_MAX` bytes (`utf8bytelength`).
  - On a PR thread, `provider code pr-state` comes first: MERGED or CLOSED drops `.noteAt` and logs.
  - The write is `put` under `if .status == $was and (.pid // null) == null then .resumeMsg=$m | .status="queued" | .manual=true | del(.noteAt) else . end`. Then it checks `.resumeMsg` holds the text, and logs `<id>: your reply on its <ticket|PR> resumes it`.
  - With none taken but some not taken, `once "reply-$id"` tells why, keyed so it's one notification per run window or per edited or too-long reply. Taking a reply runs `cleared "reply-$id"`.
- [ ] **Step 4: Run** trust-guards, then `test/run.sh 2>&1 | tail -3`. Expected: all pass, the mentions' `close_answered` tests included.
- [ ] **Step 5: Commit:** `git commit -m "feat(autopilot): under talk comments, your next reply on a held item's ticket or PR resumes it with your words"`.

### Task 5: Docs and the gate

**Files:** `README.md`, `CLAUDE.md`, `docs/superpowers/specs/2026-11-13-blockodile-agent-design.md` (Order), `docs/vault/` (`wiki/architecture/autopilot-settings.md`, a decision note, `index.md`, `log.md`, per `docs/vault/CLAUDE.md`)

- [ ] **Step 1:** README:
  - "With Blockodile" or "Commands": steering by comments. Say what gets a note, what never does, what counts as your reply, and where it works.
  - One engine per person: a second Mac with the same person's agent is unsupported.
  - Safety: a run of another item could still post on the thread as you, and resume one of your own items with words you didn't write. Nothing merges, and nothing flagged moves.
- [ ] **Step 2:** In CLAUDE.md, "Next:" becomes the website's film. The spec's Order marks section 3 as this PR. The vault gets its settings page, a decision note with this plan's rulings, `index.md` and `log.md`.
- [ ] **Step 3:** `pnpm format && make check`, then `test/run.sh` and `cargo test --manifest-path apps/desktop/Cargo.toml`. Expected: all green.
- [ ] **Step 4:** Commit: `git commit -m "docs: steering by comments, and one engine per person"`.

## Rulings made in this plan (the builder's calls the spec leaves open)

- **`comment` prints the tracker's own time for the note, and only replies after it count.**
  - Why: a time taken from the Mac's clock could make the note itself count as your reply, and resume the run with Autopilot's own words.
  - Cost if wrong: one more output from `comment`, which today's callers ignore.
- **An edited reply doesn't count, and you're told.**
  - Why: anyone with write access can edit your comments, the way `pr-text` already treats them, and a resumed run's message isn't screened.
  - Cost if wrong: you fix a typo in your reply before a check reads it, and you have to reply again.
- **Replies are read where `close_answered` reads (tick, scan, refresh). A taken reply is `manual`, as `reply` is.**
  - Why: while Autopilot is off it starts with the next start that frees a slot, as a reply from the terminal would wait for its slot.
  - Cost if wrong: a reply taken while you're off waits longer than you expect.
- **Only a run's end (`finalize`) posts a note.** "worker died", an unreadable ticket and a flag post none.
  - Why: those aren't a run asking or stopping, and a flag must never be public.
- **A reply on a PR that's merged or closed isn't taken**, as `reply` refuses one, and the note is dropped.
- **One notification per run window, or per edited or too-long reply**, not one per comment.
  - Why: a fix round posts several comments as you on the same PR.
- **The window gains the `talk` row on its Runs page.**
  - Why: its test holds its settings table to the engine's, and this is the setting, not a new feature.
