#!/usr/bin/env bash
# Jira Cloud tickets: Atlassian's REST API v3 with a token, else the Atlassian connection Claude Code already has (its
# MCP, through ../mcp.sh), which answers the same.
# Config: JIRA_TOKEN (id.atlassian.com → API tokens) with JIRA_URL (https://you.atlassian.net) and JIRA_EMAIL, or none
#         (JIRA_URL then only where the connection reaches several sites);
#         JIRA_JQL, JIRA_START_STATUS, JIRA_REVIEW_STATUS, JIRA_BOARD (optional, with a token: `board`, the window's
#         Board tab). TICKETS_SCOPE, from autopilot.sh: a project's own Jira project (DEV in DEV-12), which `list` and
#         `board` keep to.
. "$(dirname "$0")/../common.sh"
DEFAULT_JQL='assignee = currentUser() AND statusCategory = "To Do" ORDER BY priority DESC, created ASC'
JQL="${JIRA_JQL:-$DEFAULT_JQL}"
SCOPE="${TICKETS_SCOPE:-}"
[[ -z "$SCOPE" || "$SCOPE" =~ ^[A-Z][A-Z0-9_]{0,19}$ ]] || die "bad Jira project key"

# in_scope <jql>: the query kept to SCOPE's project, its ORDER BY still last.
in_scope() {
  local q="$1" order="" re='^(.*[^[:space:]])[[:space:]]+(order[[:space:]]+by[[:space:]].*)$'
  [ -n "$SCOPE" ] || { echo "$q"; return; }
  shopt -s nocasematch
  [[ "$q" =~ $re ]] && q="${BASH_REMATCH[1]}" order=" ${BASH_REMATCH[2]}"
  shopt -u nocasematch
  echo "project = \"$SCOPE\" AND ($q)$order"
}

# What the commands below ask Jira, each answered as the REST API answers it.
if [ -n "${JIRA_TOKEN:-}" ]; then
  need JIRA_URL JIRA_EMAIL
  AUTH=(-u "$JIRA_EMAIL:$JIRA_TOKEN")
  base="${JIRA_URL%/}"
  search() { api GET "$base/rest/api/3/search/jql?jql=$(urlenc "$1")&fields=$2&maxResults=50"; }
  issue() { api GET "$base/rest/api/3/issue/$1?fields=$2"; }
  transitions() { api GET "$base/rest/api/3/issue/$1/transitions"; }
  transition_id() { api POST "$base/rest/api/3/issue/$1/transitions" "$(jq -nc --arg id "$2" '{transition: {id: $id}}')" >/dev/null; }
  add_comment() { api POST "$base/rest/api/3/issue/$1/comment" "$(jq -nc --argjson b "$2" '{body: $b}')"; }
  my_id() { api GET "$base/rest/api/3/myself" | jq -r .accountId; }
  comments() { api GET "$base/rest/api/3/issue/$1/comment?orderBy=-created&maxResults=100"; }
else
  MCP_SERVICE=Atlassian MCP_ELSE=", or set JIRA_TOKEN"
  . "$(dirname "$0")/../mcp.sh"
  ATL=mcp.atlassian.com
  # The site: JIRA_URL's, else the one the connection reaches, found once.
  if [ -n "${JIRA_URL:-}" ]; then base="${JIRA_URL%/}"
  elif [ -s "$MCP_HOME/jira-site" ]; then base="$(cat "$MCP_HOME/jira-site")"
  else
    base="$(mcp_tool $ATL getAccessibleAtlassianResources '{}' | jq -r '[.[]?.url // empty] | join(" and ")')" || exit 1
    [[ "$base" != *" and "* ]] || die "the Atlassian connection reaches $base: set JIRA_URL to the one to use"
    [[ "$base" =~ ^https://[A-Za-z0-9.-]+$ ]] || die "the Atlassian connection reaches no Jira site"
    echo "$base" > "$MCP_HOME/jira-site.$BASHPID" && mv "$MCP_HOME/jira-site.$BASHPID" "$MCP_HOME/jira-site"
  fi
  # call <tool> <jq object of its arguments> [jq args]: on this site.
  call() { mcp_tool $ATL "$1" "$(jq -nc --arg c "${base#https://}" "{cloudId: \$c} + $2" "${@:3}")"; }
  search() { call searchJiraIssuesUsingJql '{jql: $q, fields: ($f | split(",")), maxResults: 50}' --arg q "$1" --arg f "$2" \
    | jq -c '{issues: (.issues.nodes? // .issues)}'; }
  issue() { call getJiraIssue '{issueIdOrKey: $k, fields: ($f | split(",")), responseContentFormat: "adf"}' --arg k "$1" --arg f "$2" \
    | jq -ec 'if .issues then .issues.nodes[0] else . end'; }  # none found: fails
  transitions() { call getTransitionsForJiraIssue '{issueIdOrKey: $k}' --arg k "$1"; }
  transition_id() { call transitionJiraIssue '{issueIdOrKey: $k, transition: {id: $id}}' --arg k "$1" --arg id "$2" >/dev/null; }
  # Nothing where the answer has no time: post_note then says no reply there will be read, as by the Mac's clock the
  # note itself could pass for one.
  add_comment() {
    call addCommentToJiraIssue '{issueIdOrKey: $k, commentBody: ($b | tojson), contentFormat: "adf"}' --arg k "$1" --argjson b "$2" \
      | jq -Rsc '(try fromjson catch null) | objects | select(.created)'
  }
  # Found once, as each call is a run of its own.
  my_id() {
    # Written aside, then moved: two trackers may ask at once. Named here: in the pipe $BASHPID is another.
    local f="$MCP_HOME/jira-me" tmp="$MCP_HOME/jira-me.$BASHPID"
    [ -s "$f" ] || { mcp_tool $ATL atlassianUserInfo '{}' | jq -er '.account_id | strings' > "$tmp" && mv "$tmp" "$f"; } \
      || { rm -f "$tmp"; return 1; }
    cat "$MCP_HOME/jira-me"
  }
  comments() { issue "$1" comment | jq -c '.fields.comment // {comments: []}'; }
fi

# Atlassian Document Format (descriptions, comments) to plain text.
ADF='def txt: if type == "array" then map(txt) | join("")
  elif type == "object" then
    if .type == "text" then .text elif .type == "hardBreak" then "\n" elif .type == "mention" then (.attrs.text // "")
    else ((.content // []) | map(txt) | join("")) + (if (.type | IN("paragraph", "heading", "listItem", "codeBlock", "blockquote")) then "\n" else "" end) end
  else "" end;'

# board_get <path>: GET the agile API's board JIRA_BOARD (+ path) into $r, or die with Jira's reason (a token's only).
board_get() {
  r="$(api GET "$base/rest/agile/1.0/board/$JIRA_BOARD$1")" \
    || die "couldn't read board $JIRA_BOARD: $(jq -r '.errorMessages // [] | join("; ")' <<<"$r" 2>/dev/null | grep . || echo "check JIRA_BOARD and JIRA_TOKEN")"
}

transition() {
  local key="$1" want="$2" id
  id="$(transitions "$key" | jq -r --arg s "${want,,}" \
    '[.transitions[] | select((.name | ascii_downcase) == $s or (.to.name | ascii_downcase) == $s)][0].id // empty')" || exit 1
  [ -n "$id" ] || die "$key has no transition to \"$want\" from its current status"
  transition_id "$key" "$id"
}

case "${1:-}" in
  list)
    search "$(in_scope "$JQL")" summary,issuetype \
      | jq -c --arg b "$base" '.issues[] | {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // "")}' ;;
  show)  # Your own comments, never edited, are headed "--- your comment:"; Jira doesn't say who edited the description.
    safe_key "$2"
    me="$(my_id)" || me=""
    issue "$2" summary,description,comment,issuetype | jq -c --arg b "$base" --arg me "$me" "$ADF$PR_TEXT_JQ"'
      {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // ""),
       text: ("# " + (.fields.summary | line) + "\n\n" + (.fields.description | txt | esc)
              + ([.fields.comment.comments[]? | comment(.author.displayName // "?"; .body | txt;
                  $me != "" and .author.accountId == $me and unedited(.created; .updated))] | join("")))}' ;;
  done)  # true when its status is in the Done category (#201): its status alone.
    safe_key "$2"
    issue "$2" status | jq -r '.fields.status.statusCategory.key // empty | . == "done"' ;;
  start|restore)
    safe_key "$2"
    want="${JIRA_START_STATUS:-In Progress}"
    if [ "$1" = restore ] || [ "${3:-}" = yes ]; then
      data="$(issue "$2" status,issuetype)" || exit 1
      current="$(jq -er '.fields.status.name | strings | select(length>0)' <<<"$data")" || exit 1
      if [ "$1" = restore ]; then
        [ "$current" = "$3" ] || exit 0
        transition "$2" "$4"; exit $?
      fi
      [ "$current" != "$want" ] || exit 0
      transition "$2" "$want" || exit 1
      jq -c '.fields.status | if .statusCategory.key=="new" then .name else "To Do" end' <<<"$data"
    else transition "$2" "$want"; fi ;;
  review) safe_key "$2"; transition "$2" "${JIRA_REVIEW_STATUS:-In Review}" ;;
  merged)  # Its PRs are merged: to the status named $3, only from the start or review status (anything else, a person
           # moved it on or back), and never an epic, whose key a PR can carry. Prints "moved from <status>" or "skipped: <why>".
    safe_key "$2"
    [ -n "${3:-}" ] || die "usage: merged <key> <status>"
    r="$(issue "$2" status,issuetype)" || exit 1
    now="$(jq -r '.fields.status.name // ""' <<<"$r")" from="${JIRA_START_STATUS:-In Progress}" to_review="${JIRA_REVIEW_STATUS:-In Review}"
    if jq -e '.fields.issuetype | (.name // "" | ascii_downcase) == "epic" or (.hierarchyLevel // 0) > 0' <<<"$r" >/dev/null; then
      echo "skipped: an epic"
    elif [ "${now,,}" = "${from,,}" ] || [ "${now,,}" = "${to_review,,}" ]; then
      transition "$2" "$3" && echo "moved from $now"
    else echo "skipped: $now"; fi ;;
  comment)
    safe_key "$2"
    add_comment "$2" "$(jq -nc --arg t "$3" '{type: "doc", version: 1, content: [$t | split("\n")[] | select(length > 0)
      | {type: "paragraph", content: [{type: "text", text: .}]}]}')" | jq -r "$UTC_JQ"'.created | utc' ;;  # a paragraph a line: ADF shows no line break in a text
  replies)  # My comments after $3, oldest first. shortcut: the newest 100 comments; page them if a ticket has more.
    safe_key "$2"; since_ok "${3:-}"
    me="$(my_id)" || exit 1
    comments "$2" | jq -c --arg me "$me" --arg s "$3" "$ADF$UTC_JQ"'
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
          # it. `done`: it's finished. `mine`: it's assigned to you. A board with sprints would list its backlog and future sprints too (per Jira's API docs), so it
          # is cut to the active sprint (openSprints: started, not completed). That is a Scrum board, or a team-managed one
          # (whose type reads "simple") that answers for its active sprints; a Kanban board has none.
          # A project's own Jira project (TICKETS_SCOPE): a search of that project, by priority, in place of a board, as
          # Claude Code's connection has no board API.
    # Two reads, so what's going can't crowd out of the page what can start.
    # shortcut: the first 50 of each in board order; page with startAt when a team needs more.
    queries=('statusCategory = "To Do"')
    [ "${2:-}" != all ] || queries+=('(statusCategory = "In Progress" OR (statusCategory = Done AND updated >= -14d))')
    sprint=""
    if [ -z "$SCOPE" ]; then
      [ -n "${JIRA_TOKEN:-}" ] || die "set this project's Jira project (Settings → the project → Tickets from)"
      [[ "${JIRA_BOARD:-}" =~ ^[0-9]+$ ]] || die "set JIRA_BOARD (config.env) or jiraBoard (settings.json): the number in your board's link (.../boards/<n>)"
      board_get ""
      case "$(jq -r '.type // empty' <<<"$r")" in
        scrum) sprint=' AND sprint in openSprints()' ;;
        simple) api GET "$base/rest/agile/1.0/board/$JIRA_BOARD/sprint?state=active&maxResults=1" >/dev/null 2>&1 \
                  && sprint=' AND sprint in openSprints()' ;;
      esac
    fi
    me="$(my_id)" || me=""  # unread: the board still comes, `mine` unsaid
    # Both reads at once (through the connection each is a Claude Code call of seconds), printed in their order.
    dir="$(mktemp -d)" || exit 1; pids=()
    for i in "${!queries[@]}"; do
      jql="${queries[$i]}"
      ( if [ -n "$SCOPE" ]; then r="$(search "$(in_scope "$jql ORDER BY priority DESC, created ASC")" summary,issuetype,status,assignee)" || exit 1
        else board_get "/issue?jql=$(urlenc "$jql$sprint")&fields=summary,issuetype,status,assignee&maxResults=50"; fi
        jq -e '.issues | arrays' <<<"$r" >/dev/null 2>&1 || die "board ${JIRA_BOARD:-$SCOPE}: Jira's answer has no issues"
        jq -c --arg b "$base" --arg me "$me" '.issues[] | {key, title: .fields.summary, url: ($b + "/browse/" + .key), type: (.fields.issuetype.name // ""),
          status: (.fields.status.name // ""), assignee: (.fields.assignee.displayName // ""), mine: (if $me == "" then null else .fields.assignee.accountId == $me end),
          ready: (.fields.status.statusCategory.key == "new"), done: (.fields.status.statusCategory.key == "done")}' <<<"$r" ) > "$dir/$i" &
      pids+=($!)
    done
    for p in "${pids[@]}"; do wait "$p" || { wait; rm -rf "$dir"; exit 1; }; done
    for i in "${!queries[@]}"; do cat "$dir/$i"; done
    rm -rf "$dir" ;;
  *) die "usage: list | board [all] | move <key> <status> | show <key> | done <key> | key <link> | start <key> | review <key> | merged <key> <status> | comment <key> <text> | replies <key> <since>" ;;
esac
