#!/usr/bin/env bash
# Bitbucket Cloud, REST API 2.0. Bitbucket can't list "PRs waiting for my review" across workspaces, so this
# looks in each repository of REPOS ("workspace/repo").
# Config: BITBUCKET_USER (your Atlassian email for an API token, or username for an app password), BITBUCKET_TOKEN.
. "$(dirname "$0")/../common.sh"
need BITBUCKET_USER BITBUCKET_TOKEN
AUTH=(-u "$BITBUCKET_USER:$BITBUCKET_TOKEN")
base=https://api.bitbucket.org/2.0

case "${1:-}" in
  review-requests)
    [ -n "$REPOS" ] || die "set REPOS (workspace/repo …): Bitbucket has no cross-repo review list"
    uuid="$(api GET "$base/user" | jq -r .uuid)" || exit 1
    for r in $REPOS; do
      api GET "$base/repositories/$r/pullrequests?state=OPEN&pagelen=50&q=$(urlenc "reviewers.uuid=\"$uuid\"")" \
        | jq -c --arg r "$r" '.values[] | select(.draft // false | not)
            | {repo: $r, number: .id, url: .links.html.href, title, author: (.author.nickname // .author.display_name), sha: .source.commit.hash}'
    done ;;
  pr-state)
    safe_repo "$2" "$3"
    api GET "$base/repositories/$2/pullrequests/$3" | jq -r 'if .state == "OPEN" then "OPEN" elif .state == "MERGED" then "MERGED" else "CLOSED" end' ;;
  pr-head) safe_repo "$2" "$3"; api GET "$base/repositories/$2/pullrequests/$3" | jq -c '{branch: .source.branch.name, sha: .source.commit.hash,
    url: .links.html.href, state, fork: (.source.repository.uuid == null or .source.repository.uuid != .destination.repository.uuid)}' ;;
  pr-text)
    safe_repo "$2" "$3"
    me="$(api GET "$base/user" 2>/dev/null | jq -r '.uuid // empty')"
    { api GET "$base/repositories/$2/pullrequests/$3" | jq -r "$PR_TEXT_JQ"'"# " + (.title | line) + "\n\n" + (.description // "" | esc)'
      api GET "$base/repositories/$2/pullrequests/$3/comments?pagelen=100" \
        | jq -r --arg me "$me" "$PR_TEXT_JQ"'.values[] | select(.deleted | not) | comment(.user.nickname // .user.display_name; .content.raw; .user.uuid == $me and unedited(.created_on; .updated_on))'
    } ;;
  mine) ;;  # My PRs are read on GitHub only so far
  mentions|replied) ;;  # @mentions are read on GitHub only so far
  merged) ;;  # so are my merged ones
  clone-url) echo "https://bitbucket.org/$2.git" ;;
  *) die "usage: review-requests | pr-state <repo> <n> | pr-head <repo> <n> | pr-text <repo> <n> | clone-url <repo>" ;;
esac
