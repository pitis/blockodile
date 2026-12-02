The code host is Bitbucket Cloud. It has no official CLI: use `curl -n` against `https://api.bitbucket.org/2.0` (credentials come from `~/.netrc`, never put them on the command line):
- Open a PR: `curl -n -X POST https://api.bitbucket.org/2.0/repositories/<workspace/repo>/pullrequests -H 'Content-Type: application/json' -d @<json>`
  with `{"title": "...", "description": "...", "source": {"branch": {"name": "<branch>"}}, "destination": {"branch": {"name": "<default branch>"}}, "reviewers": [{"uuid": "{...}"}]}`.
- CI: `curl -n https://api.bitbucket.org/2.0/repositories/<workspace/repo>/commit/<sha>/statuses`.
- Read a PR: `.../pullrequests/<n>`, `.../pullrequests/<n>/comments`, the diff: `.../pullrequests/<n>/diff`.
- Post a review: a comment `POST .../pullrequests/<n>/comments` with `{"content": {"raw": "..."}}` (inline: add `"inline": {"path": "...", "to": <line>}`),
  then `POST .../pullrequests/<n>/approve` or `POST .../pullrequests/<n>/request-changes`.
- Merge conflicts: `git merge-tree` against origin/<default branch> in the clone.
