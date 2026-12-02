The code host is GitHub. Use the `gh` CLI (already logged in):
- Open a PR: `gh pr create --repo <owner/repo> --base <default branch> --head <branch> --title "<title>" --body-file <file>`.
- Request reviewers: `gh pr edit <n> --repo <owner/repo> --add-reviewer <login,login>`.
- CI: `gh pr checks <n> --repo <owner/repo>` (no `--watch`); a failing job's log: `gh run view <run id> --log-failed`.
- Read a PR: `gh pr view <n> --repo <owner/repo> --comments`, `gh pr diff <n> --repo <owner/repo>`.
- Post a review: `gh pr review <n> --repo <owner/repo> --approve|--request-changes|--comment --body-file <file>`.
  Inline comments: `gh api repos/<owner/repo>/pulls/<n>/reviews -X POST --input <json>` with
  `{"commit_id": "<head sha>", "event": "APPROVE|REQUEST_CHANGES|COMMENT", "body": "...", "comments": [{"path": "...", "line": 12, "body": "..."}]}`.
- Merge conflicts: `gh pr view <n> --repo <owner/repo> --json mergeable`.
