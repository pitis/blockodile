#!/usr/bin/env bash
# Linear issues (GraphQL API).
# Config: LINEAR_API_KEY (Settings → Security & access → Personal API keys), LINEAR_FILTER (an IssueFilter as JSON),
#         LINEAR_START_STATUS, LINEAR_REVIEW_STATUS, LINEAR_TEAM (optional: `board`, the window's Board tab).
. "$(dirname "$0")/../common.sh"
need LINEAR_API_KEY
AUTH=(-H "Authorization: $LINEAR_API_KEY")
DEFAULT_FILTER='{"assignee": {"isMe": {"eq": true}}, "state": {"type": {"eq": "unstarted"}}}'
FILTER="${LINEAR_FILTER:-$DEFAULT_FILTER}"
# TICKETS_SCOPE, from autopilot.sh: a project's own team (ENG in ENG-123), which `list` keeps to and `board` shows.
if [ -n "${TICKETS_SCOPE:-}" ]; then
  [[ "$TICKETS_SCOPE" =~ ^[A-Z][A-Z0-9_]{0,19}$ ]] || die "bad Linear team key"
  FILTER="$(jq -c --arg k "$TICKETS_SCOPE" '. + {team: {key: {eq: $k}}}' <<<"$FILTER")" || die "LINEAR_FILTER isn't JSON"
  LINEAR_TEAM="$TICKETS_SCOPE"
fi

# gql <query> <variables JSON>: prints .data, fails on GraphQL errors.
gql() {
  api POST https://api.linear.app/graphql "$(jq -nc --arg q "$1" --argjson v "$2" '{query: $q, variables: $v}')" \
    | jq -e 'if .errors then error(.errors[0].message) else .data end'
}
issue_vars() { jq -nc --arg id "$1" '{id: $id}'; }

set_state() {
  local data sid
  data="$(gql 'query($id: String!) { issue(id: $id) { id team { states { nodes { id name } } } } }' "$(issue_vars "$1")")" || exit 1
  sid="$(jq -r --arg s "${2,,}" '[.issue.team.states.nodes[] | select((.name | ascii_downcase) == $s)][0].id // empty' <<<"$data")"
  [ -n "$sid" ] || die "$1's team has no state \"$2\""
  gql 'mutation($id: String!, $s: String!) { issueUpdate(id: $id, input: {stateId: $s}) { success } }' \
    "$(jq -nc --arg id "$(jq -r .issue.id <<<"$data")" --arg s "$sid" '{id: $id, s: $s}')" | jq -e '.issueUpdate.success==true' >/dev/null
}

case "${1:-}" in
  list)
    # Urgent (1) first, no priority (0) last.
    gql 'query($f: IssueFilter) { issues(filter: $f, first: 50, orderBy: createdAt) { nodes { identifier title url priority labels { nodes { name } } } } }' \
      "{\"f\": $FILTER}" | jq -c '.issues.nodes | sort_by(if .priority == 0 then 5 else .priority end) | .[]
        | {key: .identifier, title, url, type: ([.labels.nodes[].name] | join(", "))}' ;;
  show)
    safe_key "$2"
    gql 'query($id: String!) { issue(id: $id) { identifier title url description comments { nodes { body editedAt user { name isMe } } } } }' "$(issue_vars "$2")" \
      | jq -c "$PR_TEXT_JQ"'.issue | {key: .identifier, title, url, type: "",
          text: ("# " + (.title | line) + "\n\n" + (.description // "" | esc) + ([.comments.nodes[] | comment(.user.name // "?"; .body; .user.isMe == true and .editedAt == null)] | join("")))}' ;;
  done)  # true when completed or cancelled (#201): its state alone.
    safe_key "$2"
    gql 'query($id: String!) { issue(id: $id) { state { type } } }' "$(issue_vars "$2")" \
      | jq -r '.issue.state.type == "completed" or .issue.state.type == "canceled"' ;;
  start|restore)
    safe_key "$2"
    want="${LINEAR_START_STATUS:-In Progress}"
    if [ "$1" = restore ] || [ "${3:-}" = yes ]; then
      data="$(gql 'query($id: String!) { issue(id: $id) { state { name type } } }' "$(issue_vars "$2")")" || exit 1
      current="$(jq -er '.issue.state.name | strings | select(length>0)' <<<"$data")" || exit 1
      if [ "$1" = restore ]; then
        [ "$current" = "$3" ] || exit 0
        set_state "$2" "$4"; exit $?
      fi
      [ "$current" != "$want" ] || exit 0
      set_state "$2" "$want" || exit 1
      jq -c '.issue.state | if (.type|IN("unstarted","backlog")) then .name else "Todo" end' <<<"$data"
    else set_state "$2" "$want"; fi ;;
  review) safe_key "$2"; set_state "$2" "${LINEAR_REVIEW_STATUS:-In Review}" ;;
  merged)  # Its PRs are merged: to the state named $3, only from the start or review state (anything else, a person
           # moved it on or back). Prints "moved from <state>" or "skipped: <why>".
    safe_key "$2"
    [ -n "${3:-}" ] || die "usage: merged <key> <status>"
    now="$(gql 'query($id: String!) { issue(id: $id) { state { name } } }' "$(issue_vars "$2")" | jq -r '.issue.state.name // ""')" || exit 1
    from="${LINEAR_START_STATUS:-In Progress}" to_review="${LINEAR_REVIEW_STATUS:-In Review}"
    if [ "${now,,}" = "${from,,}" ] || [ "${now,,}" = "${to_review,,}" ]; then set_state "$2" "$3" && echo "moved from $now"
    else echo "skipped: $now"; fi ;;
  comment)
    safe_key "$2"
    uuid="$(gql 'query($id: String!) { issue(id: $id) { id } }' "$(issue_vars "$2")" | jq -r .issue.id)" || exit 1
    gql 'mutation($id: String!, $b: String!) { commentCreate(input: {issueId: $id, body: $b}) { success comment { createdAt } } }' \
      "$(jq -nc --arg id "$uuid" --arg b "$3" '{id: $id, b: $b}')" | jq -r "$UTC_JQ"'.commentCreate.comment.createdAt | utc' ;;
  replies)  # My comments after $3, oldest first. shortcut: the first 100 comments; page them if an issue has more.
    safe_key "$2"; since_ok "${3:-}"
    gql 'query($id: String!) { issue(id: $id) { comments(first: 100) { nodes { body createdAt editedAt user { isMe } } } } }' "$(issue_vars "$2")" \
      | jq -c --arg s "$3" "$UTC_JQ"'[.issue.comments.nodes[] | select(.user.isMe == true)
          | {at: (.createdAt | utc), edited: (.editedAt != null), text: (.body // "")} | select(.at > $s)] | sort_by(.at)[]' ;;
  key)  # a pasted issue link in the API key's workspace (another one's ENG-3 is another issue than yours):
        # https://linear.app/<workspace>/issue/KEY[/<title>]
    re='^https://linear\.app/([A-Za-z0-9_-]+)/issue/([A-Z][A-Z0-9]*-[0-9]+)([/?#]|$)'
    [[ "${2:-}" =~ $re ]] || die "not a Linear issue link"
    ws="${BASH_REMATCH[1]}" key="${BASH_REMATCH[2]}"
    mine="$(gql 'query { organization { urlKey } }' '{}' | jq -r .organization.urlKey)" || exit 1
    [ "$ws" = "$mine" ] || die "not an issue in your Linear workspace ($mine)"
    echo "$key" ;;
  move)  # Takes the ticket to the state named $3 (the window's Board tab, by dragging).
    safe_key "$2"
    [ -n "${3:-}" ] || die "usage: move <key> <status>"
    set_state "$2" "$3" ;;
  board)  # the team's board (LINEAR_TEAM: its key, ENG in ENG-123): its issues not started yet (Todo), or with `all` any not
          # finished and what finished in the last two weeks, anyone's, in the board's order. `ready`: ▶ can start it. `done`: it's finished. `mine`: it's assigned to you. With a cycle running, that cycle's only: a cycle is Linear's sprint, as the Jira board keeps to
          # the active sprint.
    [[ "${LINEAR_TEAM:-}" =~ ^[A-Za-z0-9_]+$ ]] || die "set LINEAR_TEAM (config.env) or linearTeam (settings.json): your team's key (ENG in ENG-123)"
    LINEAR_TEAM="${LINEAR_TEAM^^}"  # keys are upper case, and eq is case-sensitive
    team="$(gql 'query($k: String!) { teams(filter: {key: {eq: $k}}) { nodes { id activeCycle { id } } } }' \
      "$(jq -nc --arg k "$LINEAR_TEAM" '{k: $k}')")" || exit 1
    jq -e '.teams.nodes | length == 1' <<<"$team" >/dev/null || die "no Linear team with the key $LINEAR_TEAM"
    f="$(jq -c --arg all "${2:-}" '.teams.nodes[0] | {team: {id: {eq: .id}}}
      + (if $all == "all" then {or: [{state: {type: {nin: ["completed", "canceled"]}}}, {state: {type: {eq: "completed"}}, completedAt: {gte: "-P14D"}}]}
         else {state: {type: {eq: "unstarted"}}} end)
      + if .activeCycle then {cycle: {id: {eq: .activeCycle.id}}} else {} end' <<<"$team")"
    # shortcut: Linear can't order by the board's order, so a page (its most, 250) comes by creation date and is sorted
    # here: a team with more open than that may miss some at the top. Page with after: when one does.
    gql 'query($f: IssueFilter) { issues(filter: $f, first: 250) { nodes { identifier title url sortOrder state { name type } assignee { name isMe } labels { nodes { name } } } } }' \
      "{\"f\": $f}" | jq -c '.issues.nodes | sort_by(.sortOrder) | .[] | {key: .identifier, title, url,
        type: ([.labels.nodes[].name] | join(", ")), status: (.state.name // ""), assignee: (.assignee.name // ""), mine: (.assignee.isMe == true),
        ready: (.state.type == "unstarted"), done: (.state.type == "completed")}' ;;
  *) die "usage: list | board [all] | move <key> <status> | show <key> | done <key> | key <link> | start <key> | review <key> | merged <key> <status> | comment <key> <text> | replies <key> <since>" ;;
esac
