#!/usr/bin/env bash
# Jira Cloud tickets (REST API v3).
# Config: JIRA_URL (https://you.atlassian.net), JIRA_EMAIL, JIRA_TOKEN (id.atlassian.com → API tokens),
#         JIRA_JQL, JIRA_START_STATUS, JIRA_REVIEW_STATUS, JIRA_BOARD (optional: `board`, the window's Board tab).
. "$(dirname "$0")/../common.sh"
need JIRA_URL JIRA_EMAIL JIRA_TOKEN
AUTH=(-u "$JIRA_EMAIL:$JIRA_TOKEN")
base="${JIRA_URL%/}"
DEFAULT_JQL='assignee = currentUser() AND statusCategory = "To Do" ORDER BY priority DESC, created ASC'
JQL="${JIRA_JQL:-$DEFAULT_JQL}"

# Atlassian Document Format (descriptions, comments) to plain text.
ADF='def txt: if type == "array" then map(txt) | join("")
  elif type == "object" then
    if .type == "text" then .text elif .type == "hardBreak" then "\n" elif .type == "mention" then (.attrs.text // "")
    else ((.content // []) | map(txt) | join("")) + (if (.type | IN("paragraph", "heading", "listItem", "codeBlock", "blockquote")) then "\n" else "" end) end
  else "" end;'

# board_get <path>: GET the agile API's board JIRA_BOARD (+ path) into $r, or die with Jira's reason.
board_get() {
  r="$(api GET "$base/rest/agile/1.0/board/$JIRA_BOARD$1")" \
    || die "couldn't read board $JIRA_BOARD: $(jq -r '.errorMessages // [] | join("; ")' <<<"$r" 2>/dev/null | grep . || echo "check JIRA_BOARD and JIRA_TOKEN")"
}

transition() {
  local key="$1" want="$2" id
  id="$(api GET "$base/rest/api/3/issue/$key/transitions" | jq -r --arg s "${want,,}" \
    '[.transitions[] | select((.name | ascii_downcase) == $s or (.to.name | ascii_downcase) == $s)][0].id // empty')" || exit 1
  [ -n "$id" ] || die "$key has no transition to \"$want\" from its current status"
  api POST "$base/rest/api/3/issue/$key/transitions" "$(jq -nc --arg id "$id" '{transition: {id: $id}}')" >/dev/null
}

case "${1:-}" in
  list)
    api GET "$base/rest/api/3/search/jql?jql=$(urlenc "$JQL")&fields=summary,issuetype&maxResults=50" \
      | jq -c --arg b "$base" '.issues[] | {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // "")}' ;;
  show)
    safe_key "$2"
    api GET "$base/rest/api/3/issue/$2?fields=summary,description,comment,issuetype" | jq -c --arg b "$base" "$ADF"'
      {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // ""),
       text: ("# " + .fields.summary + "\n\n" + (.fields.description | txt)
              + ([.fields.comment.comments[]? | "\n--- comment by " + (.author.displayName // "?") + ":\n" + (.body | txt)] | join("")))}' ;;
  done)  # true when its status is in the Done category (#201): its status alone.
    safe_key "$2"
    api GET "$base/rest/api/3/issue/$2?fields=status" | jq -r '.fields.status.statusCategory.key // empty | . == "done"' ;;
  start) safe_key "$2"; transition "$2" "${JIRA_START_STATUS:-In Progress}" ;;
  review) safe_key "$2"; transition "$2" "${JIRA_REVIEW_STATUS:-In Review}" ;;
  merged)  # Its PRs are merged: to the status named $3, only from the start or review status (anything else, a person
           # moved it on or back), and never an epic, whose key a PR can carry. Prints "moved from <status>" or "skipped: <why>".
    safe_key "$2"
    [ -n "${3:-}" ] || die "usage: merged <key> <status>"
    r="$(api GET "$base/rest/api/3/issue/$2?fields=status,issuetype")" || exit 1
    now="$(jq -r '.fields.status.name // ""' <<<"$r")" from="${JIRA_START_STATUS:-In Progress}" to_review="${JIRA_REVIEW_STATUS:-In Review}"
    if jq -e '.fields.issuetype | (.name // "" | ascii_downcase) == "epic" or (.hierarchyLevel // 0) > 0' <<<"$r" >/dev/null; then
      echo "skipped: an epic"
    elif [ "${now,,}" = "${from,,}" ] || [ "${now,,}" = "${to_review,,}" ]; then
      transition "$2" "$3" && echo "moved from $now"
    else echo "skipped: $now"; fi ;;
  comment)
    safe_key "$2"
    api POST "$base/rest/api/3/issue/$2/comment" \
      "$(jq -nc --arg t "$3" '{body: {type: "doc", version: 1, content: [$t | split("\n")[] | select(length > 0)
        | {type: "paragraph", content: [{type: "text", text: .}]}]}}')" | jq -r "$UTC_JQ"'.created | utc' ;;  # a paragraph a line: ADF shows no line break in a text
  replies)  # My comments after $3, oldest first. shortcut: the newest 100 comments; page them if a ticket has more.
    safe_key "$2"; since_ok "${3:-}"
    me="$(api GET "$base/rest/api/3/myself" | jq -r .accountId)" || exit 1
    api GET "$base/rest/api/3/issue/$2/comment?orderBy=-created&maxResults=100" | jq -c --arg me "$me" --arg s "$3" "$ADF$UTC_JQ"'
      [.comments[] | select(.author.accountId == $me) | {at: (.created | utc), edited: (.created[0:19] != (.updated // "")[0:19]), text: (.body | txt | sub("\\s+$"; ""))}
        | select(.at > $s)] | sort_by(.at)[]' ;;
  key)  # a pasted link on JIRA_URL's host (another site's ABC-1 is another ticket than yours): .../browse/KEY,
        # .../issues/KEY (a list view), or any page whose query has selectedIssue=KEY (a board, the backlog)
    path='^https://([^/?#]+)/([^?#]*/)?(browse|issues)/([A-Z][A-Z0-9_]*-[0-9]+)([/?#]|$)'
    query='^https://([^/?#]+)/[^#]*[?&]selectedIssue=([A-Z][A-Z0-9_]*-[0-9]+)([&#]|$)'
    if [[ "${2:-}" =~ $path ]]; then k="${BASH_REMATCH[4]}"
    elif [[ "${2:-}" =~ $query ]]; then k="${BASH_REMATCH[2]}"
    else die "not a link to a Jira ticket"; fi
    host="${base#*://}"
    [ "${BASH_REMATCH[1]}" = "${host%%/*}" ] || die "not a link to a ticket on $base"
    echo "$k" ;;
  move)  # Takes the ticket to the status named $3 (the window's Board tab, by dragging).
    safe_key "$2"
    [ -n "${3:-}" ] || die "usage: move <key> <status>"
    transition "$2" "$3" ;;
  board)  # the team's board (JIRA_BOARD: the number in its link, .../boards/<n>): its issues whose status is in the To Do
          # category, or with `all` what's not done and what got done in the last two weeks, by rank. `ready`: ▶ can start
          # it. `done`: it's finished. A board with sprints would list its backlog and future sprints too (per Jira's API docs), so it
          # is cut to the active sprint (openSprints: started, not completed). That is a Scrum board, or a team-managed one
          # (whose type reads "simple") that answers for its active sprints; a Kanban board has none.
    [[ "${JIRA_BOARD:-}" =~ ^[0-9]+$ ]] || die "set JIRA_BOARD (config.env) or jiraBoard (settings.json): the number in your board's link (.../boards/<n>)"
    board_get ""
    sprint=""
    case "$(jq -r '.type // empty' <<<"$r")" in
      scrum) sprint=' AND sprint in openSprints()' ;;
      simple) api GET "$base/rest/agile/1.0/board/$JIRA_BOARD/sprint?state=active&maxResults=1" >/dev/null 2>&1 \
                && sprint=' AND sprint in openSprints()' ;;
    esac
    # Two reads, so what's going can't crowd out of the page what can start.
    # shortcut: the first 50 of each in board order; page with startAt when a team needs more.
    queries=('statusCategory = "To Do"')
    [ "${2:-}" != all ] || queries+=('(statusCategory = "In Progress" OR (statusCategory = Done AND updated >= -14d))')
    for jql in "${queries[@]}"; do
      board_get "/issue?jql=$(urlenc "$jql$sprint")&fields=summary,issuetype,status,assignee&maxResults=50"
      jq -e '.issues | arrays' <<<"$r" >/dev/null 2>&1 || die "board $JIRA_BOARD: Jira's answer has no issues"
      jq -c --arg b "$base" '.issues[] | {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // ""),
        status: (.fields.status.name // ""), assignee: (.fields.assignee.displayName // ""),
        ready: (.fields.status.statusCategory.key == "new"), done: (.fields.status.statusCategory.key == "done")}' <<<"$r"
    done ;;
  *) die "usage: list | board [all] | move <key> <status> | show <key> | done <key> | key <link> | start <key> | review <key> | merged <key> <status> | comment <key> <text> | replies <key> <since>" ;;
esac
