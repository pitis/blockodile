---
type: architecture
project: blockodile
tags: [autopilot, review, findings, fix-round, pull-request, desktop]
created: 2026-12-15
updated: 2026-12-15
sources:
  [
    autopilot.sh,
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
  ]
---

# A PR Autopilot opened is reviewed by itself

Ticket #16, first PR (the owner's answers of 2026-12-15 on the ticket). A ticket's run that opens
a pull request gets a review with no click, its findings are fixed on the same branch, and one
comment on the PR says where it stands. It chains pieces that were there: the `findings` item
([[wiki/architecture/desktop-changes|the Changes tab's Review now]]) and the fix round
([[wiki/architecture/my-prs|fix-pr]]). Nothing here was run against GitHub or a real Claude
run: **unverified** beyond `test/run.sh`'s fakes and the window's `cargo test`.

## The loop (`autopilot.sh`)

1. **A ticket ends DONE with a PR** (`finalize`): `auto_review <repo> <n>` for each PR link in a
   repository of `REPOS` or the ticket's own (another is logged and left). GitHub only
   (`CODE_HOST=github`). It reads `provider code pr-head` and goes on only for one of Autopilot's
   own PRs (`own_pr`: opened by you, its branch starts with `BRANCH_PREFIX`, not a fork's), then
   skips a draft, a PR that is over, and a head already reviewed or already asked for, marks the findings file `auto: true`, and queues
   `findings-<repo>-<n>` with `auto`, `sha` and, after a first review, `since` (the head last
   reviewed). A ticket you started by hand (`manual`) hands that on, so its review and rounds
   start with Autopilot off too.
2. **The review runs twice** (`work`): the first turn's `<<<FINDINGS` block holds candidates; when
   it has any, a second turn in the same session (`--resume`, `prompts/findings-check.md`) checks
   each again and emits the block with only what it kept. A second pass that fails, runs out of
   time or is held by a guard fails the item, so unchecked candidates are never saved. No
   candidate: no second turn.
3. **`save_findings`** takes one object: `changes` (what the PR does), `findings` (path, line,
   priority P0/P1/P2, text) and `closed` (ids of earlier findings whose fix it confirmed). It drops
   what is below `REVIEW_PRIORITY`, anything with the path and text of an earlier finding (so none
   is there twice and a dismissed one stays dismissed), marks `closed` ones `fixed`, clears the
   `commit` of an open one it didn't confirm, and numbers new ones (`id`). The file keeps `head`,
   `changes`, `rounds`, `maxRounds`, `fixing`, `focus`, `comment`, `auto`.
4. **`review_next`** (only for an `auto` item): open findings of Claude's without a `why` start
   `fix-<repo>-<n>` with `followup: "findings"` (prompt `prompts/fix-findings.md`, its text the
   open findings by number), unless `rounds` reached `REVIEW_ROUNDS` or a round of the PR's is
   under way. Then the summary. It checks the branch's prefix again before writing the round, and
   `work` drops `auto` from a review whose PR isn't Autopilot's own, whatever the file says.
5. **`fixes_done`** (the round's end): its `<<<FIXES` array (`{id, commit}` or `{id, why}`) is
   written onto the findings; none is closed here. `auto_review` queues the next review, which
   reads `git diff <since>..<sha>` and is told the earlier findings and which fix to check.
6. **New commits later** (`enqueue_auto_reviews`, each tick and refresh): a PR in `mine.json`
   whose file says `auto` and whose head isn't the one reviewed gets a review, unless it is a
   draft or its fix round or ticket run is busy.

A review that failed isn't queued again for the same head (the item keeps its `sha`). **Review
again** in the window (`findings <repo>#<n>`) reads the whole diff and sets `rounds` back to 0.

## What the review goes by (`review_brief`)

- `reviewRules` and `reviewRulesByRepo`, as before.
- **`.blockodile/review.md` from the PR's base branch**, fetched by the engine
  (`provider code rules-file`, first 8,000 bytes) before the run starts, never from the checkout:
  a PR can't change the rules it is reviewed by. It is screened with the PR's text
  (`screen_text`): a hit holds the review for Approve, and the approval is of the file too
  (`text_sha` hashes both), so a changed file is screened again. The prompt gives it as added
  guidance on what to flag, which never overrides the engine's instructions or the policy.
- **Skills**: `reviewSkillsByRepo` (`owner/repo=review-pr,toolkit:deep-review`); each name is
  checked as a plain word and the prompt says "/review-pr, /toolkit:deep-review". Whether a
  headless run really invokes a skill it is told about was not tried: **unverified**.
- **This PR's focus**: the findings file's `focus`, typed in the window.
- `prompts/ticket.md` no longer tells the ticket's run that review suites aren't for it: it says
  the review that follows runs them.

## The summary comment (`review_summary`, `SUMMARY_JQ`)

One issue comment, created once and edited in place (`provider code summary`; its id is the
file's `comment`): "**Autopilot's review** at `<sha>`: <verdict>", what the PR changes, each
finding with its priority and outcome, and "A clean review never approves or merges: that stays
yours." It is posted as you from the run's words: one line of 500 characters each, and `@name`
is broken so nobody is notified. What has a secret's shape is replaced by `[REDACTED]`
(`JQ_REDACT`, the shapes of `packages/core/src/secrets.ts`: change them together), in the summary
and in the findings as they are kept, so the window's Post on the PR can't carry one either; the
prompts ask for a place and an explanation, not pasted code. Written before the run's line in
`RUNS`, so comment steering doesn't take it for a reply.

## Settings

`reviewRounds` (`REVIEW_ROUNDS`, 2), `reviewPriority` (`REVIEW_PRIORITY`, `P2`),
`reviewSkillsByRepo` (`REVIEW_SKILLS_BY_REPO`); `autopilot.sh json` says the last for the window.
All three are on Settings → Reviews.

## The window

- **Changes tab** (`pr_view.rs` `review_strip`, `findings.rs` `state` and `outcome`): the bar's
  state ("A review is running", "Fixing, round 1 of 2", "2 findings left", "Clean"), a strip with
  the project's review rules and skills and **Edit** (its project's Settings page), this PR's
  focus with **Set focus** (the title bar's field, `Naming::Focus`), and each of Claude's findings
  with its priority and what became of it. Review again was there.
- **A project's page**: a **Review skills** row, with every skill Claude Code has installed as a
  chip to click (`skills.rs`: folders of `~/.claude/skills` holding a `SKILL.md`, and each
  installed plugin's `skills/` and `commands/` as `<plugin>:<name>`, read from disk when Settings
  opens), or typed and checked against that list.
- The window rewrites the findings file, so `Finding` and `Findings` keep fields they don't know
  (`#[serde(flatten)] rest`): a write from an older-shaped struct would have dropped `rounds`.

## Traps and limits

- **The fix round on its own findings is screened** (a security review of this PR, 2026-12-15:
  a model wrote them after reading a diff anyone could plant words in). The screen's patterns
  include `.env` and `rm -rf`, so a finding that names one holds its round for Approve.
- **The redaction is by shape only**: a password or a key of no known shape passes it.
- **Both passes share one session**, so the check isn't an independent reader.
- A two-pass review's recorded cost is the last turn's, as claude reports it: **unverified**
  whether that is cumulative.
- Every `findings` run now has two passes and keeps earlier findings until closed, the window's
  Review now on someone else's PR too; only an `auto` file starts fix rounds or a summary.
- A plugin's skills are named by the part before `@` in `installed_plugins.json`: a plugin whose
  own name differs would be listed under the wrong prefix.
- Not built here (the ticket's later PRs): the redesigned ticket-to-merge flow, commands typed as
  PR comments, a merge-blocking check, a separate security review, other code hosts.
