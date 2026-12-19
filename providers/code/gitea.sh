#!/usr/bin/env bash
# Gitea or Forgejo (1.19+), REST API v1.
# Config: GITEA_URL (https://git.example.com), GITEA_TOKEN (Settings → Applications → access token, read:repository).
. "$(dirname "$0")/../common.sh"
need GITEA_URL GITEA_TOKEN
AUTH=(-H "Authorization: token $GITEA_TOKEN")
base="${GITEA_URL%/}"

case "${1:-}" in
  review-requests)
    # Drafts are a title prefix in Gitea.
    api GET "$base/api/v1/repos/issues/search?type=pulls&state=open&review_requested=true&limit=50" \
      | jq -c '.[] | select(.title | test("^(WIP|Draft)[:\\] ]"; "i") | not)
          | {repo: .repository.full_name, number, url: .html_url, title, author: .user.login}' \
      | while read -r pr; do
          sha="$(api GET "$base/api/v1/repos/$(jq -r .repo <<<"$pr")/pulls/$(jq -r .number <<<"$pr")" | jq -r .head.sha)" || continue
          jq -c --arg sha "$sha" '. + {sha: $sha}' <<<"$pr"
        done ;;
  pr-state)
    safe_repo "$2" "$3"
    api GET "$base/api/v1/repos/$2/pulls/$3" | jq -r 'if .merged then "MERGED" elif .state == "closed" then "CLOSED" else "OPEN" end' ;;
  pr-head) safe_repo "$2" "$3"; api GET "$base/api/v1/repos/$2/pulls/$3" | jq -c '{branch: .head.ref, sha: .head.sha, url: .html_url,
    state: (if .merged == true then "MERGED" else .state end), fork: (.head.repo.id == null or .head.repo.id != .base.repo.id)}' ;;
  pr-text)
    safe_repo "$2" "$3"
    me="$(api GET "$base/api/v1/user" 2>/dev/null | jq -r '.login // empty')"
    { api GET "$base/api/v1/repos/$2/pulls/$3" | jq -r "$PR_TEXT_JQ"'"# " + (.title | line) + "\n\n" + (.body // "" | esc)'
      api GET "$base/api/v1/repos/$2/issues/$3/comments" \
        | jq -r --arg me "$me" "$PR_TEXT_JQ"'.[] | comment(.user.login; .body; .user.login == $me and unedited(.created_at; .updated_at))'
    } ;;
  mine) ;;  # My PRs are read on GitHub only so far
  mentions|replied) ;;  # @mentions are read on GitHub only so far
  merged) ;;  # so are my merged ones
  clone-url) echo "$base/$2.git" ;;
  *) die "usage: review-requests | pr-state <repo> <n> | pr-head <repo> <n> | pr-text <repo> <n> | clone-url <repo>" ;;
esac
