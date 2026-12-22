---
type: architecture
project: blockodile
tags: [herdr, qa, merge, pull-request, review]
created: 2026-12-22
updated: 2026-12-22
sources:
  [
    apps/terminal-pr/src/requirements.rs,
    apps/terminal-pr/src/terminal_pr.rs,
    autopilot.sh,
    integrations/herdr-app/blockodile/reviews.js,
    integrations/herdr-app/blockodile/settings.js,
    integrations/herdr-app/blockodile/settings-store.mjs,
    test/herdr-console.sh,
  ]
---

# What a merge requires

From #61. A project lists what a pull request needs before Blockodile merges it. Reviews and a ticket's
details show the list, and **Merge PR** waits for it. The Markdown in `processes/` stays guidance.

```json
{
  "pullRequest": {
    "required": { "review": true, "screenshots": ["apps/web"], "wiki": ["src", "*.sql"] }
  }
}
```

Required tests stay in `.blockodile/qa.json` (`required`). Nothing is required until a project asks. Edit both in
Settings → Repository (Reviews, QA checks). Paths are files, folders or patterns as git reads them.

| Requirement    | Passed                                                                | Otherwise                                               |
| -------------- | --------------------------------------------------------------------- | ------------------------------------------------------- |
| QA: `<check>`  | it passed on this commit, with the same definition                    | failed or unavailable: failed. Stale or not run: waiting |
| `review`       | a Blockodile review of this commit finished on this Mac               | its run failed: failed. Queued, older or none: waiting  |
| `screenshots`  | an image in the PR's text or a comment, posted after the last change to a listed file | none: failed. Older: waiting. No listed file changed: not needed |
| `wiki`         | a file in the project's Wiki folder changed too                       | failed. No listed file changed: not needed              |

- **One evaluator.** `requirements::check` in the Rust helper gives the list (`--herdr-app checks`, read only, no
  approval) and gates Merge again after the macOS approval, so the two can't disagree.
- **Trusted configuration.** It is read from the default branch, just fetched. A pull request that edits its own copy
  changes nothing. A configuration that can't be read, or has a setting it doesn't know, blocks
  Merge.
- **Nothing is stored.** Each answer is worked out for the exact head, so a push makes earlier results stale. A
  review also counts only for the base it was run against.
- **Open findings are counted, never a gate.** You may have declined one. `review.enabled: false` stops only automatic
  reviews: a required review then waits for **Review PR**.
- **Screenshots** count from the author, or from an owner, member or collaborator. An image is recognised, not judged,
  and is compared with the commit's own time, not with when it was pushed.
  Where screenshots can't be taken, don't require them.
- The merge itself is always a person's click.

## The boundary with GitHub

These rules hold in Blockodile's own Merge. They don't stop a merge on github.com, with `gh`, or from another Mac: QA
results and reviews live on the Mac that ran them. To enforce a rule for everyone, use GitHub's branch protection or
rulesets with required status checks. GitHub's rules still apply to Blockodile's Merge
([[wiki/architecture/sync-before-merge|sync before merge]]).
