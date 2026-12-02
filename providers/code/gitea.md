The code host is Gitea (or Forgejo). Use its REST API with `curl -n` (credentials come from `~/.netrc`, never put them on the command line). The API base is the clone's origin host: `git -C <clone> remote get-url origin` → `https://<host>/api/v1`.
- Open a PR: `curl -n -X POST <api>/repos/<owner/repo>/pulls -H 'Content-Type: application/json' -d @<json>` with `{"base": "<default branch>", "head": "<branch>", "title": "...", "body": "..."}`.
- Request reviewers: `POST <api>/repos/<owner/repo>/pulls/<n>/requested_reviewers` with `{"reviewers": ["login"]}`.
- CI: `GET <api>/repos/<owner/repo>/commits/<sha>/status`.
- Read a PR: `GET <api>/repos/<owner/repo>/pulls/<n>`, its comments `GET <api>/repos/<owner/repo>/issues/<n>/comments`, the diff `GET <api>/repos/<owner/repo>/pulls/<n>.diff`.
- Post a review: `POST <api>/repos/<owner/repo>/pulls/<n>/reviews` with
  `{"event": "APPROVED|REQUEST_CHANGES|COMMENT", "body": "...", "commit_id": "<head sha>", "comments": [{"path": "...", "new_position": 12, "body": "..."}]}`.
- Merge conflicts: `GET <api>/repos/<owner/repo>/pulls/<n>` → `mergeable`.
