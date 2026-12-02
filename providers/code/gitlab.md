The code host is GitLab; pull requests are merge requests (MRs). Use the `glab` CLI (already logged in):
- Open an MR: `glab mr create --repo <group/project> --target-branch <default branch> --source-branch <branch> --title "<title>" --description "$(cat <file>)" --yes`.
- Request reviewers: `glab mr update <n> --repo <group/project> --reviewer <username,username>`.
- CI: `glab ci status --repo <group/project> --branch <branch>`; a failing job's log: `glab ci trace <job id> --repo <group/project>`.
- Read an MR: `glab mr view <n> --repo <group/project> --comments`, `glab mr diff <n> --repo <group/project>`.
- Post a review: comments with `glab mr note <n> --repo <group/project> --message "<text>"`, then `glab mr approve <n> --repo <group/project>` to approve,
  or say clearly in the note that changes are requested. Inline comments: `glab api projects/<url-encoded group/project>/merge_requests/<n>/discussions -X POST`
  with `body` and a `position` (`position_type=text`, `base_sha`, `start_sha`, `head_sha` from the MR's `diff_refs`, `new_path`, `new_line`).
- Merge conflicts: `glab mr view <n> --repo <group/project> --output json` → `has_conflicts`.
