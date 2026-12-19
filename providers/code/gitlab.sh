#!/usr/bin/env bash
# GitLab (gitlab.com or self-managed), REST API v4.
# Config: GITLAB_TOKEN (a personal access token with read_api), GITLAB_URL (default https://gitlab.com).
. "$(dirname "$0")/../common.sh"
need GITLAB_TOKEN
AUTH=(-H "PRIVATE-TOKEN: $GITLAB_TOKEN")
base="${GITLAB_URL:-https://gitlab.com}"; base="${base%/}"
mr() { api GET "$base/api/v4/projects/$(urlenc "$1")/merge_requests/$2${3:-}"; }

case "${1:-}" in
  review-requests)
    me="$(api GET "$base/api/v4/user" | jq -r .username)" || exit 1
    api GET "$base/api/v4/merge_requests?state=opened&scope=all&reviewer_username=$(urlenc "$me")&per_page=50" \
      | jq -c '.[] | select((.draft // .work_in_progress // false) | not)
          | {repo: (.references.full | sub("![0-9]+$"; "")), number: .iid, url: .web_url, title, author: .author.username, sha}' ;;
  pr-state)
    safe_repo "$2" "$3"
    mr "$2" "$3" | jq -r '.state | if . == "opened" or . == "locked" then "OPEN" elif . == "merged" then "MERGED" else "CLOSED" end' ;;
  pr-head) safe_repo "$2" "$3"; mr "$2" "$3" | jq -c '{branch: .source_branch, sha, url: .web_url,
    state: (.state | ascii_upcase), fork: (.source_project_id == null or .source_project_id != .target_project_id)}' ;;
  pr-text)
    safe_repo "$2" "$3"
    me="$(api GET "$base/api/v4/user" 2>/dev/null | jq -r '.username // empty')"
    { mr "$2" "$3" | jq -r "$PR_TEXT_JQ"'"# " + (.title | line) + "\n\n" + (.description // "" | esc)'
      mr "$2" "$3" "/notes?per_page=100&sort=asc" \
        | jq -r --arg me "$me" "$PR_TEXT_JQ"'.[] | select(.system | not) | comment(.author.username; .body; .author.username == $me and unedited(.created_at; .updated_at))'
    } ;;
  mine) ;;  # My PRs are read on GitHub only so far
  mentions|replied) ;;  # @mentions are read on GitHub only so far
  merged) ;;  # so are my merged ones
  clone-url) echo "$base/$2.git" ;;
  *) die "usage: review-requests | pr-state <repo> <n> | pr-head <repo> <n> | pr-text <repo> <n> | clone-url <repo>" ;;
esac
