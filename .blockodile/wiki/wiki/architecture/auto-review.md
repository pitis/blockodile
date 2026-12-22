---
type: architecture
project: blockodile
tags: [autopilot, review, findings, fix-round, pull-request, desktop]
created: 2026-12-15
updated: 2026-12-22
sources:
  [
    autopilot.sh,
    integrations/herdr-app/blockodile/reviews.js,
    test/herdr-reviews.mjs,
    providers/code/github.sh,
    prompts/findings.md,
    prompts/findings-check.md,
    prompts/fix-findings.md,
    prompts/ticket.md,
    test/run.sh,
    apps/desktop/src/findings.rs,
    apps/desktop/src/pr_view.rs,
    apps/desktop/src/project_settings.rs,
    apps/desktop/src/skills.rs,
    packages/core/src/secrets.test.ts,
    test/fakes/gh,
  ]
---

# A PR Autopilot opened is reviewed by itself

Ticket #16, first PR (the owner's answers of 2026-12-15 on the ticket). A ticket's run that opens
a pull request gets a review with no click, its findings are fixed on the same branch, and one
comment on the PR says where it stands. It chains pieces that were there: the `findings` item
([[wiki/architecture/desktop-changes|the Changes tab's Review now]]) and the fix round
([[wiki/architecture/my-prs|fix-pr]]). Nothing here was run against GitHub or a real Claude
run: **unverified** beyond `test/run.sh`'s fakes and the window's `cargo test`.

## Review providers

The GitHub target revision determines `review.provider` (claude, codex or both).
The default Claude route remains compatible with existing projects.
`review.claude.command` can select `/pr-review-toolkit:review-pr`. The engine checks for
a matching Skill call and successful result in Claude’s event stream. A missing call, a tool
error or an explicitly skipped toolkit fails the review. The toolkit supersedes review.skills.
`review.codex.command` can select `/review`. Blockodile runs `codex exec review` with the
PR diff as input, then verifies and formats the report with a separate read-only turn.
The engine maps these exact values to known operations. It never evaluates command text.
 For Codex, the engine
fetches the diff and passes it through stdin to an ephemeral read-only session.
A fresh pass checks candidates and proposed closures. In Both mode Claude separately
checks the PR. The engine validates each response and rechecks the head and base before
using the result. A failed pass stops the review. The common deadline covers both readers.

`combined_review` keeps the higher priority at a matching path and line or matching path
and text, marking agreement as `both`. Only shared closures count. Distinct issues on the
same line can be combined. Review requests get one GitHub verdict. Review now and automatic
reviews use the findings file, with the same summary and follow-up policy as before.
Fix rounds still run on Claude. The recorded cost covers Claude only.

## Recovery and timing (#108)

Project reviews checkpoint each verified reader on the item. The key covers the exact
prompt and diff (none for an incremental Claude review, which reads its own range), both revisions, project configuration and trusted guard manifest.
A new worker repeats screening and guard checks. A failed automatic head gets one
retry. Retry review in Herdr requests findings again. Blockodile's own summary comment is left
out of the prompt, or each failure it reports would discard the saved work. An uncertain formal submission
is looked up on GitHub before the retry posts it: each verdict carries a hidden marker, so it is never posted twice and never taken for an earlier one. A verdict that changed is posted.
A draft stops before any reviewer runs (#118). Summary retries look for the authenticated user's marked comment.
The manifest, target configuration and policy still apply after restart.

Herdr shows queue and prior-attempt time, local provider startup through dispatch,
reader totals, publication and wall time since the request, with the last event time.
Startup is included in each reader's time. Parallel reader durations overlap.
This engine queues reviews directly, so CI wait is zero unless recorded separately.
GitHub merge requirements are independent. Session timeouts still use the configured
run limit, with an elapsed wall-clock check after the last remote read.

## The loop (`autopilot.sh`)

1. **A ticket ends DONE with a PR** (`finalize`): `auto_review <repo> <n>` for each PR link in a
   repository of `REPOS` or the ticket's own (another, a link that isn't a PR's, and a DONE with no
   link are each logged). GitHub only (`CODE_HOST=github`). It reads `provider code pr-head` and
   goes on only for one of Autopilot's own PRs (`own_pr`: opened by you, its branch starts with a
   non-empty `BRANCH_PREFIX`, not a fork's). It marks the findings file `auto: true` first, then
   skips a draft, a PR that is over, and a head already reviewed or already asked for: that is why
   a draft gets its review once it is ready. Then it queues `findings-<repo>-<n>` with `auto`,
   `sha` and, after a first review, `since` (the head last reviewed). A ticket you started by hand
   (`manual`) hands that on, so its review and rounds start with Autopilot off too. **A head that
   couldn't be read** still leaves the file marked `auto`, so the next check tries again; `auto`
   is taken away only by a read that worked and said the PR isn't Autopilot's own.
2. **The review runs twice** (`work`): the first turn's `<<<FINDINGS` block holds candidates; when
   it has any, or calls an earlier finding `closed`, a second turn in the same session
   (`--resume`, `prompts/findings-check.md`) checks each again and emits the block with only what
   it kept. The two share the run's time limit (the second has what the first left). A second
   pass that fails, runs out of time, is held by a guard or ends with no answer of its own fails
   the item, so nothing is saved or closed unchecked. No candidate and nothing closed: no second
   turn. Before any of it `work` reads `pr-head` and the rules file: when GitHub can't be read the
   review fails with that note (`review_unread`), never runs on guesses.
3. **`save_findings`** takes one object: `changes` (what the PR does), `findings` (path, line,
   priority P0/P1/P2, text), `closed` (ids of earlier findings whose fix it confirmed) and
   `skipped` (the chosen skills that didn't run). A path is one line; a finding's words are put on
   one line (they are printed between markers in the next prompts). It drops what is below
   `REVIEW_PRIORITY`, anything with the path and text of an earlier finding, and anything on the
   same path within 3 lines of an earlier automated finding that isn't fixed nor closed by this
   review (so none is there twice and a dismissed one stays dismissed when reworded), marks `closed` ones `fixed` (only
   open ones: a dismissed one stays dismissed), clears the `commit` of an open one it didn't
   confirm, and numbers new ones (`id`). The file keeps `head`, `changes`, `skipped`, `rounds`,
   `maxRounds`, `focus`, `comment`, `posted`, `auto`, and `failed` and `idle` below. **A block
   that doesn't check fails the item** and leaves the file as it was.
4. **`review_next`** (only for an `auto` item on a `BRANCH_PREFIX` branch): open findings of
   automated findings without a `why` start `fix-<repo>-<n>` with `followup: "findings"` (prompt
   `prompts/fix-findings.md`, its text the open findings by number), unless `rounds` reached
   `REVIEW_ROUNDS` or the PR's fix item is taken (`fix_taken`, the one test `enqueue_heads` and
   `enqueue_auto_reviews` use too: under way, held, waiting, or a reviewer's round that failed and
   whose Retry would be lost). The round is counted before it is queued. Then the summary.
5. **`fixes_done`** (the round's end): its `<<<FIXES` array (`{id, commit}` or `{id, why}`) is
   written onto the findings; none is closed here. It reads `pr-head`: a round that left the head
   where the last review read it pushed nothing, so no commit is kept, the file says `idle` and
   the summary says so. Otherwise `auto_review` queues the next review, which reads the branch's
   own commits since (`git log -p --first-parent --no-merges <since>..<sha>`: not what a merge of
   the default branch brought in; the whole diff when `<since>` isn't an ancestor) and is told the
   earlier findings and which fix to check.
6. **New commits later** (`enqueue_auto_reviews`, each tick and refresh): a PR in `mine.json`
   whose file says `auto` and whose head isn't the one reviewed gets a review, unless it is a
   draft, its fix item is taken or its ticket run is busy.
7. **A review that ended without a result** (`review_failed`: failed, blocked, held for Approve,
   a dead worker, a block that didn't check): the file gets `failed: {sha, why}` and the summary
   leads with "The review of `<sha>` did not finish (why)" above what the last one found; the
   window's bar says so too. `save_findings` clears it. That head gets one more try at the next
   check (the item's `retried`), then waits for new commits or Review again. `reviews_check`, in
   each tick, does this for reviews that never reached `finalize`, and posts any summary that no
   longer says what is so.

**Review again** in the window (`findings <repo>#<n>`) reads the whole diff and sets `rounds` back
to 0.

## What the review goes by (`review_brief`)

- `reviewRules` and `reviewRulesByRepo`, as before.
- **`.blockodile/instructions.md` and `.blockodile/processes/review.md` (fallback `.blockodile/review.md`) from the PR's base branch**, fetched by the engine
  (`provider code rules-file`, first 8,000 bytes, a longer one logged) before the run starts,
  never from the checkout: a PR can't change the rules it is reviewed by. The provider prints the
  file only when the read worked: the real `gh api` prints an error's body on stdout, which would
  otherwise become the rules of every repository without the file. No file (404) is no rules; any
  other failure fails the review. The pattern check always covers project guidance. When GitHub confirms the exact default branch and tip, the classifier sees only PR prose. Other bases and unavailable verification keep the combined check. A hit holds
  the review for Approve, and the approval is of the file too (`text_sha` hashes both), so a
  changed file is screened again. Its own closing marker is taken out, a CRLF file's too. The
  prompt gives it as added guidance on what to flag, which never overrides the engine's
  instructions or the policy.
- **Skills**: `reviewSkillsByRepo` (`owner/repo=review-pr,toolkit:deep-review`; a project listed
  twice has its last entry, as the window reads it); each name is checked as a plain word of 100
  characters at most (settings.json refuses another, config.env's is left out and logged) and the
  prompt says "/review-pr, /toolkit:deep-review". One that didn't run goes into the block's
  `skipped`, which the summary and the item's note say. Whether a headless run really invokes a
  skill it is told about was not tried: **unverified**.
- **This PR's focus**: the findings file's `focus`, typed in the window.
- **`prompts/ticket.md`**: its step 7 is filled by the engine (`review_promise`). Where a review
  follows (GitHub, a `BRANCH_PREFIX` set) it says so, with the project's skills and whether the
  findings are fixed or only listed, and that the run itself runs no review suite, agent or
  skill; where none follows the old words stand (those are for just before merge). The line on
  precedence again reads "except on how much to run and review: steps 4 and 7 set that". This
  partly reverses [[wiki/decisions/2026-11-07-run-limit|the run limit's decision]].

## The summary comment (`review_summary`, `SUMMARY_JQ`)

One issue comment, created once and edited in place (`provider code summary`; its id is the
file's `comment`): whether the last review finished, "**Autopilot's review** at `<sha>`:
<verdict>", the skills not run, what the PR changes, each finding with its priority and outcome
(40 at most, open ones first, then how many more), and "A clean review never approves or merges:
that stays yours." The verdicts: "clean, nothing found.", "no finding open.", "N findings, being
fixed (round r of max).", "N left: the fix round waits for the owner's Approve.", "N left: the
fix round did not finish.", "N left: the fix round pushed nothing.", "N left: its 2 fix rounds
are used up, Review again in the window starts more.", "N left." **"Being fixed" is read from
the fix item's status, never kept in the file**: a round that died or was held would have left
it standing. It is posted as you from the run's words: one line of 500 characters each (paths
too), and `@name` is broken so nobody is notified. What has a secret's shape is replaced by
`[REDACTED]` (`JQ_REDACT`, the shapes of `packages/core/src/secrets.ts`:
`packages/core/src/secrets.test.ts` runs the scanner's own samples through it), in the summary
and in the findings as they are kept, so the window's Post on the PR can't carry one either.

It is posted only when what it says changed since the last post that went through (the file's
`posted`, a hash), so `reviews_check` can call it at every tick: a failed post is tried again
(the file's `postFailed`, which the window's bar says and the next post that works clears; never
the review item's note, which the "did not finish" line quotes), and nothing is posted twice.
One poster at a time per PR (`lock` on `<findings file>.post`, from reading `comment` and
`posted` to writing them back): a finishing review, a tick and a Refresh can overlap, and two
first posts would make two comments. One that finds it taken skips it; the next check posts
whatever changed meanwhile (PR #52's second review round). The provider edits the
comment; only when GitHub answers 404 for it does it post a new one, and any other failed edit
fails. Each post writes its own line in `RUNS`, so comment steering doesn't take it for your
reply.

## Settings

`reviewRounds` (`REVIEW_ROUNDS`, 2; not a number: 0, logged once), `reviewPriority`
(`REVIEW_PRIORITY`, `P2`; settings.json refuses anything but P0, P1, P2), `reviewSkillsByRepo`
(`REVIEW_SKILLS_BY_REPO`); `autopilot.sh json` says the last for the window. All three are on
Settings → Reviews.

## The window

- **Changes tab** (`pr_view.rs` `review_strip`, `findings.rs` `state` and `outcome`): the bar's
  state, a strip with the project's review rules (and the project review guide on the base
  branch is read too) and skills and **Edit** (its project's Settings page), this PR's focus with
  **Set focus** (the title bar's field, `Naming::Focus`), and each automated finding with its
  priority and what became of it. Review again was there. The bar reads the review item's status
  first ("The last review failed: its item says why", "The review waits for your Approve", "The
  last review didn't finish" from the file's `failed`), then the fix round's from its item
  (`followup` findings: "Fixing, round 1 of 2", "2 findings left: the fix round didn't finish"),
  then the count: on a PR reviewed by itself only automated open findings, as the summary counts
  them ("1 finding left, 1 comment of yours open", "No finding open", "Clean" when it found
  none). A findings file that can't be read says "Its findings file can't be read"; the engine
  moves such a file aside (`<name>.unreadable-<time>`) at the next review and begins again.
- **A project's page**: a **Review skills** row, with every skill Claude Code has installed as a
  chip to click (`skills.rs`: folders of `~/.claude/skills` holding a `SKILL.md`, and each
  installed plugin's `skills/` and `commands/` as `<plugin>:<name>`, read from disk when Settings
  opens). The row takes no typing, except when a folder or the plugins' list is there and
  couldn't be read: then the page says why, and ↵ takes names checked by their shape only.
- The window rewrites the findings file, so `Finding` and `Findings` keep fields they don't know
  (`#[serde(flatten)] rest`): a write from an older-shaped struct would have dropped `rounds`.
  The engine writes it under a lock (`put_file`, the writer `put` uses); the window's own
  writes take none.

## Traps and limits

- **The real `gh api` prints an HTTP error's body on stdout and exits 1** (only "gh: Not Found
  (HTTP 404)" goes to stderr). `providers/code/github.sh`'s `api` prints an answer only when the
  call worked, and `test/fakes/gh` now fails the same way (`FAKE_GH_HTTP`).
- **The fix round on its own findings is screened** (a security review of this PR, 2026-12-15:
  a model wrote them after reading a diff anyone could plant words in). The screen's patterns
  match plain words such as `.env`, `sudo ` and `DROP TABLE`, so a finding that names one holds
  its round for Approve.
- **"The same finding" goes by place**: same file within 3 lines. One whose lines moved further
  and that is worded anew comes back; a new bug beside an open or dismissed one is dropped.
- **The redaction is by shape only**: a password or a key of no known shape passes it.
- **Both passes share one session**, so the check isn't an independent reader.
- A two-pass review's recorded cost is the last turn's, as claude reports it: **unverified**
  whether that is cumulative.
- Every `findings` run now has two passes and keeps earlier findings until closed, the window's
  Review now on someone else's PR too; only an `auto` file starts fix rounds or a summary.
- Findings that wait behind a taken fix item start their round only at the next review of the
  PR (new commits, or Review again).
- A plugin's skills are named by the part before `@` in `installed_plugins.json`: a plugin whose
  own name differs would be listed under the wrong prefix.
- Not built here (the ticket's later PRs): the redesigned ticket-to-merge flow, commands typed as
  PR comments, a merge-blocking check, a separate security review, other code hosts.
