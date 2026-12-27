#!/usr/bin/env bash
# GitHub issues as tickets, through the gh CLI (gh auth login). Two modes:
#   issues:   GITHUB_ISSUES_QUERY, a search query (default: open issues assigned to you, in REPOS when set);
#             GITHUB_START_LABEL / GITHUB_REVIEW_LABEL are added on start / when the PR is up (optional).
#   projects: GITHUB_PROJECT="<owner>/<number> ..." (Projects boards, space separated): issues in GITHUB_PROJECT_STATUS
#             (default "Todo") assigned to you, of the repos in REPOS when it is set; GITHUB_START_STATUS / GITHUB_REVIEW_STATUS move the card (default In
#             Progress / In Review) on each board that has it. A repo in REPOS with no card on any of them keeps its
#             tickets as plain issues: they count too, and take the labels instead.
# `board` reads both, anyone's: what can start, or with `all` every status (the window's Board tab). `list`, what Autopilot
# takes by itself, only what's assigned to you.
# Keys look like owner/repo#123.
. "$(dirname "$0")/../common.sh"
command -v gh >/dev/null || die "needs the gh CLI"
# TICKETS_SCOPE, from autopilot.sh's check: one repository's own issues, on no board.
if [ -n "${TICKETS_SCOPE:-}" ]; then
  [[ "$TICKETS_SCOPE" =~ ^[A-Za-z0-9._-]+/[A-Za-z0-9._-]+$ ]] || die "bad repository $TICKETS_SCOPE"
  REPOS="$TICKETS_SCOPE"; GITHUB_PROJECT=""
fi

split_key() { safe_key "$1"; repo="${1%#*}"; num="${1##*#}"; [[ "$num" =~ ^[0-9]+$ ]] || die "bad key $1"; }

# Every card of a board, in the shape of `gh project item-list`, which GitHub charges 101 of the 5000 points an hour for
# each 100 cards: it asks for 100 fields of each and lists inside those. Only the fields read here cost 4.
CARDS_QUERY='query BoardCards($owner: String!, $number: Int!, $endCursor: String) { repositoryOwner(login: $owner) {
  ... on ProjectV2Owner { projectV2(number: $number) { items(first: 100, after: $endCursor) { pageInfo { hasNextPage endCursor } nodes { id
    status: fieldValueByName(name: "Status") { ... on ProjectV2ItemFieldSingleSelectValue { name } }
    prs: fieldValueByName(name: "Linked pull requests") { ... on ProjectV2ItemFieldPullRequestValue { pullRequests(first: 10) { pageInfo { hasNextPage } nodes { url state } } } }
    fieldValues(first: 50) { nodes { ... on ProjectV2ItemFieldIterationValue { startDate duration } } }
    content { __typename ... on PullRequest { repository { nameWithOwner } } ... on Issue { number title url repository { nameWithOwner }
      labels(first: 10) { nodes { name } } assignees(first: 10) { nodes { login } } } } } } } } } }'
# PROJECT_ITEMS_CACHE (sync_merged's): a folder that keeps each board's cards for one check. A card moved in that check
# still reads as it was: a second PR of its ticket moves it to the same status again.
project_items() {
  local f="${PROJECT_ITEMS_CACHE:+$PROJECT_ITEMS_CACHE/${1//\//_}.json}" out
  [ -z "$f" ] || [ ! -s "$f" ] || { cat "$f"; return; }
  out="$(gh api graphql --paginate -f owner="${1%/*}" -F number="${1#*/}" -f query="$CARDS_QUERY")" || return 1
  out="$(jq -cs 'if length == 0 or any(.[]; .data.repositoryOwner.projectV2 == null) then error("no such project") else . end | {items: [.[].data.repositoryOwner.projectV2.items.nodes[] | {id, status: .status.name,
      protected: (.prs.pullRequests.pageInfo.hasNextPage or any(.prs.pullRequests.nodes[]?; .state!="CLOSED")),
      "linked pull requests": [.prs.pullRequests.nodes[]?.url], labels: [.content.labels.nodes[]?.name], assignees: [.content.assignees.nodes[]?.login],
      content: (.content // {} | {type: .__typename, number, title, url, repository: .repository.nameWithOwner})}
    + ([.fieldValues.nodes[] | select(.startDate)] | to_entries | map({key: "iteration \(.key)", value}) | from_entries)]}' <<<"$out")" || return 1
  [ -z "$f" ] || printf '%s\n' "$out" > "$f"
  printf '%s\n' "$out"
}

# jq with these arguments over each board's items: JSON lines, each key once (a card can be on two boards), or nothing
# and a failure if a board can't be read, so one board's trouble never looks like a shorter list.
each_board() {
  local p out rc err
  err="$(mktemp)"
  # The window shows an error's last line, so gh's reason has to be on it.
  out="$(for p in $GITHUB_PROJECT; do project_items "$p" 2>"$err" | jq -c "$@" || die "can't read $p: $(tail -1 "$err")"; done)"; rc=$?
  rm -f "$err"; [ "$rc" = 0 ] || exit 1
  jq -cn 'reduce inputs as $t ([]; if any(.[]; .key == $t.key) then . else . + [$t] end) | .[]' <<<"$out"
}

# Whether repo $1's tickets come from GitHub, as autopilot.sh's `ours` reads it: its own tracker in TRACKER_BY_REPO, else
# TICKETS. A check (TICKETS_SCOPE) asks about its one repo whatever it's on now, and with neither TICKETS nor
# TRACKER_BY_REPO set (a run by hand) every repo counts.
from_github() {
  local pair t="${TICKETS:-}"
  [ -z "${TICKETS_SCOPE:-}" ] && [ -n "$t${TRACKER_BY_REPO:-}" ] || return 0
  for pair in ${TRACKER_BY_REPO:-}; do [[ "${pair,,}" != "${1,,}="* ]] || { t="${pair#*=}"; break; }; done
  [ "$t" = github ]
}

# Goes first in each_board's jq program: a line per repo the board has cards from, for loose_issues.
COVERS='(.items | map(.content.repository // empty) | unique[] | {key: ("covers:" + .), covers: .}), '

# The issues of each repo in REPOS that no board has a card from ($1, each_board's lines) and whose tickets come from
# GitHub (from_github), as tickets with status $2: Open
# or Done; the rest is for gh issue list. An open one with a PR that closes it is In Review: it has no column of its own to
# say so, and ▶ or a check would start the same work again.
# A repo's name comes from its issues' links: gh takes other spellings of REPOS, and a board's cards have GitHub's own, so
# a repo on a board can't pass for a loose one, whose issues `list` would start by themselves.
# shortcut: 100 issues a repo, and a repo with more loses the rest; raise --limit then.
loose_issues() {
  local covered status="$2" r out err why
  covered="$(jq -cs 'map(.covers // empty)' <<<"$1")"; shift 2
  err="$(mktemp)"
  for r in $REPOS; do
    jq -e --arg r "$r" 'index([$r])' <<<"$covered" >/dev/null && continue
    # One on another tracker: its issues would be dropped (`ours`), and with them turned off the read fails the board.
    from_github "$r" || continue
    out="$(gh issue list --repo "$r" --state open --limit 100 --json number,title,url,labels,assignees,closedByPullRequestsReferences "$@" 2>"$err")" \
      || { why="$(tail -1 "$err")"; rm -f "$err"; die "can't read $r: $why"; }
    jq -c --argjson covered "$covered" --arg status "$status" --arg me "${me:-}" '.[]
      | (.url | capture("^https?://[^/]+/(?<r>[^/]+/[^/]+)/issues/").r) as $r
      | select($covered | index([$r]) | not)
      | (if $status == "Open" and ((.closedByPullRequestsReferences // []) | length) > 0 then "In Review" else $status end) as $now
      | {key: ($r + "#" + (.number | tostring)), title, url, type: ([.labels[].name] | join(", ")),
         status: $now, assignee: ([.assignees[].login] | join(", ")), mine: (if $me == "" then null else [.assignees[].login] | index([$me]) != null end),
         ready: ($now == "Open"), done: ($now == "Done"),
         prs: [(.closedByPullRequestsReferences // [])[].url]}' <<<"$out" \
      || { rm -f "$err"; die "can't read $r"; }
  done
  rm -f "$err"
}

# Each board's tickets in $1, then the loose issues in $2: all of them, or nothing if one read failed (each ran in a subshell).
print_tickets() {
  jq -c 'select(.covers | not)' <<<"$1"
  [ -z "$2" ] || echo "$2"
}

# Moves the card at URL $2 on board $1 to the status option named $3: 0 moved, 2 no such card on this board, 1 failed.
# Sets repo_on_a_board (set_status's) when the board has other cards from $repo.
move_card() {
  local items item
  items="$(project_items "$1")" || return 1
  item="$(jq -r --arg u "$2" '[.items[] | select(.content.url == $u)][0].id // empty' <<<"$items")" || return 1
  if [ -z "$item" ]; then
    jq -e --arg r "$repo" 'any(.items[]; .content.repository == $r)' <<<"$items" >/dev/null && repo_on_a_board=1
    return 2
  fi
  if [ "${MERGE_ONLY:-}" = 1 ]; then
    jq -e --arg id "$item" --arg a "${GITHUB_START_STATUS:-In Progress}" --arg b "${GITHUB_REVIEW_STATUS:-In Review}" '
      any(.items[]; .id==$id and ((.status // "" | ascii_downcase) | IN(($a|ascii_downcase),($b|ascii_downcase))))' <<<"$items" >/dev/null || return 2
  fi
  if [ -n "${restore_ids:-}" ]; then
    jq -e --arg id "$item" --argjson ids "$restore_ids" --arg s "$expected" '
      ($ids==null or ($ids|index($id)!=null)) and any(.items[]; .id==$id and
        (.status // "" | ascii_downcase)==($s|ascii_downcase))' <<<"$items" >/dev/null || return 2
  fi
  if [ "${record_start:-}" = yes ]; then
    jq -e --arg id "$item" --arg s "${3,,}" --argjson done "$started_ids" '
      ($done|index($id)!=null) or any(.items[]; .id==$id and (.status // "" | ascii_downcase)==$s)' <<<"$items" >/dev/null && return 0
  fi
  edit_card "$1" "$item" "$3" || return 1
  if [ "${record_start:-}" = yes ]; then
    jq -nc --arg id "$item" '$id'
  fi
}

edit_card() {
  local owner="${1%/*}" number="${1#*/}" item="$2" pid field
  pid="$(gh project view "$number" --owner "$owner" --format json --jq .id)" || return 1
  field="$(gh project field-list "$number" --owner "$owner" --format json \
    | jq -c --arg s "${3,,}" '[.fields[] | select(.name == "Status")][0] | {id, option: ([.options[] | select((.name | ascii_downcase) == $s)][0].id)}')" || return 1
  [ "$(jq -r .option <<<"$field")" != null ] || { echo "$(basename "$0"): no status \"$3\" in $1" >&2; return 1; }
  gh project item-edit --id "$item" --project-id "$pid" --field-id "$(jq -r .id <<<"$field")" \
    --single-select-option-id "$(jq -r .option <<<"$field")" >/dev/null || return 1
}

# Read all projects before writing. A pending board needs either an addition (null)
# or the ready status on the specific card we just added. Never edit a replacement.
ensure_card() {
  local p items url="https://github.com/$repo/issues/$num" id card plan="$1" found="" boards=()
  read -ra boards <<<"${GITHUB_PROJECT:-}"
  for p in "${boards[@]}"; do
    items="$(project_items "$p")" || return 1
    card="$(jq -c --arg u "${url,,}" '[.items[] | select((.content.url // ""|ascii_downcase)==$u)][0]' <<<"$items")" || return 1
    if [ "$card" != null ]; then
      found=1
      plan="$(jq -c --arg p "$p" --argjson c "$card" '
        if .[$p]!=null and .[$p]==$c.id and ($c.status // "")=="" then . else del(.[$p]) end' <<<"$plan")"
    elif [ "$1" = null ] && { [ "${#boards[@]}" = 1 ] ||
      jq -e --arg r "${repo,,}" 'any(.items[]; (.content.repository // "" | ascii_downcase)==$r)' <<<"$items" >/dev/null; }; then
      plan="$(jq -c --arg p "$p" '.[$p]=null' <<<"$plan")"
    fi
  done
  [ -n "$found" ] || [ "$plan" != null ] || return 3
  for p in "${boards[@]}"; do
    jq -e --arg p "$p" 'has($p)' <<<"$plan" >/dev/null || continue
    id="$(jq -r --arg p "$p" '.[$p] // empty' <<<"$plan")"
    if [ -z "$id" ]; then
      id="$(gh project item-add "${p#*/}" --owner "${p%/*}" --url "$url" --format json --jq .id)" && [ -n "$id" ] || continue
      plan="$(jq -c --arg p "$p" --arg id "$id" '.[$p]=$id' <<<"$plan")"
    fi
    edit_card "$p" "$id" "${GITHUB_PROJECT_STATUS:-Todo}" || continue
    plan="$(jq -c --arg p "$p" 'del(.[$p])' <<<"$plan")"
  done
  if jq -e 'length>0' <<<"$plan" >/dev/null; then echo "$plan"; return 1; fi
  return 0
}

# Moves the issue's card to the status option named $2, on each board in GITHUB_PROJECT that has it. One board's failure
# doesn't stop the others: nothing tries a move again, so they'd stay behind. 3: no board has this repo, so no card to move.
set_status() {
  local p rc found="" failed="" repo_on_a_board=""
  for p in $GITHUB_PROJECT; do
    move_card "$p" "https://github.com/$repo/issues/$num" "$2"; rc=$?
    case "$rc" in 0) found=1 ;; 2) ;; *) failed+=" $p" ;; esac
  done
  [ -z "$failed" ] || die "couldn't move $1 to \"$2\" on:$failed"
  [ -n "$found${restore_ids:-}" ] && return 0
  [ -z "$repo_on_a_board" ] || die "no card for $1 in $GITHUB_PROJECT"
  return 3
}

mark() {
  local rc=3
  split_key "$1"
  [ -z "${GITHUB_PROJECT:-}" ] || { set_status "$1" "$2"; rc=$?; }
  [ "$rc" = 3 ] || return "$rc"
  [ -z "$3" ] || gh issue edit "$num" --repo "$repo" --add-label "$3" >/dev/null
}

case "${1:-}" in
  merge-cards)
    each_board --arg a "${GITHUB_START_STATUS:-In Progress}" --arg b "${GITHUB_REVIEW_STATUS:-In Review}" '
      .items[] | select(.content.type=="Issue" and ((.status // "" | ascii_downcase) | IN(($a|ascii_downcase),($b|ascii_downcase))))
      | .content as $i | select($i.url==("https://github.com/"+$i.repository+"/issues/"+($i.number|tostring)))
      | {key:($i.repository+"#"+($i.number|tostring)),prs:(."linked pull requests" // [])}' ;;
  list)
    if [ -n "${GITHUB_PROJECT:-}" ]; then
      me="$(gh api user --jq .login)" || exit 1
      # In REPOS when set, as `board` and `key` have it (in any letter case: gh takes other spellings): a card of a
      # repo Autopilot may not work in isn't started by itself either, and a project switched off in the window stays off.
      lines="$(each_board --arg s "${GITHUB_PROJECT_STATUS:-Todo}" --arg me "$me" --arg repos "$REPOS" "$COVERS"'(.items[]
        | select(.content.type == "Issue" and .status == $s and ((.assignees // []) | index($me)))
        | select($repos == "" or (.content.repository as $r | $repos | ascii_downcase | split(" ") | index([$r | ascii_downcase])))
        | {key: (.content.repository + "#" + (.content.number | tostring)), title: .content.title, url: .content.url, type: ((.labels // []) | join(", "))})')" || exit 1
      loose="$(loose_issues "$lines" Open --assignee @me | jq -c 'select(.ready)')" || exit 1
      print_tickets "$lines" "$loose"
    else
      q="${GITHUB_ISSUES_QUERY:-is:open is:issue assignee:@me}"
      for r in $REPOS; do q+=" repo:$r"; done
      gh search issues --json number,title,url,repository,labels --limit 50 -- "$q" \
        | jq -c '.[] | {key: (.repository.nameWithOwner + "#" + (.number | tostring)), title, url, type: ([.labels[].name] | join(", "))}'
    fi ;;
  show)  # Your own description and comments (nobody else ever edited them) are headed "--- your comment:", as pr-text's.
    split_key "$2"
    me="$(gh api user -q .login 2>/dev/null)"
    gh api graphql --paginate -f o="${repo%%/*}" -f r="${repo#*/}" -F n="$num" -f query='query($o: String!, $r: String!, $n: Int!, $endCursor: String) {
      repository(owner: $o, name: $r) { issue(number: $n) { title url body author { login } userContentEdits(first: 20) { ...E }
        timelineItems(first: 20, itemTypes: [RENAMED_TITLE_EVENT]) { totalCount nodes { ... on RenamedTitleEvent { actor { login } } } }
        comments(first: 100, after: $endCursor) { pageInfo { hasNextPage endCursor } nodes { body author { login } userContentEdits(first: 20) { ...E } } } } } }
      fragment E on UserContentEditConnection { totalCount nodes { editor { login } } }' \
      | jq -cs --arg k "$2" --arg me "$me" "$PR_TEXT_JQ"'def mine: $me != "" and .author.login == $me
          and .userContentEdits.totalCount <= 20 and all(.userContentEdits.nodes[]; .editor.login == $me);
        # Your title too, unless someone else renamed it, or who did cannot be read. Its own header ends before a
        # description someone else edited, which stays theirs.
        def title_mine: $me != "" and .author.login == $me and (.timelineItems | (.totalCount | type == "number" and . <= 20) and all(.nodes[]; .actor.login == $me));
        map(.data.repository.issue) | .[0] as $i
        | {key: $k, title: $i.title, url: $i.url, type: "",
           text: ((if $i | title_mine then "--- your comment:\n" else "" end) + "# " + ($i.title | line) + "\n\n"
             + (if ($i | mine) == ($i | title_mine) then "" elif $i | mine then "--- your comment:\n" else "--- description, edited by others:\n" end)
             + ($i.body // "" | esc)
             + ([.[].comments.nodes[] | comment(.author.login; .body; mine)] | join("")))}' ;;
  done)  # true when the issue is closed (#201): its state alone.
    split_key "$2"
    gh issue view "$num" --repo "$repo" --json state | jq -r '.state == "CLOSED"' ;;
  ensure) split_key "$2"; ensure_card "${3:-null}" ;;
  start) record_start="${3:-}" started_ids="${4:-[]}" mark "$2" "${GITHUB_START_STATUS:-In Progress}" "${GITHUB_START_LABEL:-}" ;;
  restore)
    split_key "$2"
    [ -n "${GITHUB_PROJECT:-}" ] || exit 0
    expected="$3" restore_ids="$5"
    PROJECT_ITEMS_CACHE="$(mktemp -d)" || exit 1
    trap 'rm -rf "$PROJECT_ITEMS_CACHE"' EXIT
    # A PR linked only on one of the boards protects the ticket everywhere.
    for p in $GITHUB_PROJECT; do
      items="$(project_items "$p")" || exit 1
      jq -e --arg u "https://github.com/$repo/issues/$num" 'any(.items[]; .content.url==$u and .protected)' <<<"$items" >/dev/null && exit 0
    done
    set_status "$2" "$4" ;;
  review) mark "$2" "${GITHUB_REVIEW_STATUS:-In Review}" "${GITHUB_REVIEW_LABEL:-}" ;;
  merged)  # Its PRs are merged: its card to the status named $3 on each board that has it, only when one of them has it in
           # the start or review status (anything else, a person moved it on or back). An issue on no board has no status
           # to move. Prints "moved from <status>" or "skipped: <why>".
    split_key "$2"
    [ -n "${3:-}" ] || die "usage: merged <key> <status>"
    [ -n "${GITHUB_PROJECT:-}" ] || { echo "skipped: no Projects board"; exit 0; }
    now="$(each_board --arg u "https://github.com/$repo/issues/$num" '.items[] | select(.content.url == $u) | {key: (.status // "")}' | jq -r .key)" || exit 1
    [ -n "$now" ] || { echo "skipped: no card on $GITHUB_PROJECT"; exit 0; }
    from="${GITHUB_START_STATUS:-In Progress}" to_review="${GITHUB_REVIEW_STATUS:-In Review}"
    was="$(grep -ixF -e "$from" -e "$to_review" <<<"$now" | head -1)"
    if [ -n "$was" ]; then MERGE_ONLY=1 set_status "$2" "$3" && echo "moved from $was"
    else echo "skipped: $(paste -sd, - <<<"$now")"; fi ;;
  comment) split_key "$2"; gh_comment "$repo" "$num" "$3" ;;  # prints its time
  replies) split_key "$2"; since_ok "${3:-}"; gh_replies "$repo" "$num" "$3" ;;
  key)  # a pasted issue link, in REPOS only: list offers only issues assigned to you or on your board, and anyone
        # can open an issue in a public repo. https://github.com/owner/repo/issues/N
    [ -n "${REPOS:-}" ] || die "set REPOS (config.env) or repos (settings.json) to start GitHub issues by link"
    re='^https://github\.com/([A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+)/issues/([0-9]+)([/?#]|$)'
    [[ "${2:-}" =~ $re ]] || die "not a GitHub issue link"
    [[ " $REPOS " == *" ${BASH_REMATCH[1]} "* ]] || die "${BASH_REMATCH[1]} isn't in REPOS (letter case counts)"
    echo "${BASH_REMATCH[1]}#${BASH_REMATCH[2]}" ;;
  board)  # GITHUB_PROJECT's boards, in the order named: issues in GITHUB_PROJECT_STATUS (default Todo), or with `all` in any
          # status, anyone's, in each board's order, in REPOS when set (the window's ▶ starts only those). With an iteration running on a board,
          # that board's issues in it only: an iteration is GitHub's sprint, as the Jira board keeps to the active sprint.
          # Drafts and pull requests aren't tickets. Then the open issues of each repo in REPOS that no board has, and with
          # `all` its last closed ones. `ready`: ▶ can start it. `done`: it's finished. `mine`: it's assigned to you.
    [ -n "${GITHUB_PROJECT:-}" ] || [ -n "$REPOS" ] || die "set REPOS (config.env) or repos (settings.json) for their open issues, or GITHUB_PROJECT or githubProject: <owner>/<number>, as in the board's link (.../projects/<number>)"
    lines=""
    me="$(gh api user --jq .login)" || me=""  # unread: the board still comes, `mine` unsaid
    # shortcut: an iteration's days are counted in UTC, so near midnight one can start or end hours early or late.
    [ -z "${GITHUB_PROJECT:-}" ] || lines="$(each_board --arg s "${GITHUB_PROJECT_STATUS:-Todo}" --arg repos "$REPOS" --arg all "${2:-}" --arg me "$me" '
      def iterations: [to_entries[] | .value | objects | select(has("startDate") and has("duration"))];
      def current: (.startDate + "T00:00:00Z" | fromdateiso8601) as $d | $d <= now and now < $d + .duration * 86400;
      def running: iterations | map(current) | any;
      '"$COVERS"'(.items | (map(running) | any) as $sprint | .[]
      | select(.content.type == "Issue" and ($all == "all" or .status == $s))
      | select($repos == "" or (.content.repository as $r | $repos | split(" ") | index([$r])))
      | select(($sprint | not) or running)
      | {key: (.content.repository + "#" + (.content.number | tostring)), title: .content.title, url: .content.url,
         type: ((.labels // []) | join(", ")), status: (.status // "No status"), assignee: ((.assignees // []) | join(", ")),
         mine: (if $me == "" then null else (.assignees // []) | index([$me]) != null end),
         prs: (reduce (."linked pull requests" | arrays | .[] | strings
           | select(test("^https://[a-zA-Z0-9.-]+(:[0-9]+)?/[a-zA-Z0-9_.-]+/[a-zA-Z0-9_.-]+/pull/[0-9]+$"))) as $url
           ([]; if index($url) then . else . + [$url] end)),
         ready: (.status == $s), done: ((.status // "" | ascii_downcase) == "done")})')" || exit 1
    # The closed ones are read while the open ones are.
    pid=""
    if [ "${2:-}" = all ]; then
      closed="$(mktemp)" || exit 1
      loose_issues "$lines" Done --state closed --limit 30 > "$closed" & pid=$!
    fi
    loose="$(loose_issues "$lines" Open | jq -c --arg all "${2:-}" 'select(.ready or $all == "all")')"; rc=$?
    if [ -n "$pid" ]; then
      wait "$pid" || rc=1
      [ ! -s "$closed" ] || loose+=$'\n'"$(cat "$closed")"
      rm -f "$closed"
    fi
    [ "$rc" = 0 ] || exit 1
    print_tickets "$lines" "$loose" ;;
  move)  # Takes the ticket to the status named $3 on each board that has it (the window's Board tab, by dragging).
    split_key "$2"
    [ -n "${3:-}" ] || die "usage: move <key> <status>"
    rc=3
    [ -z "${GITHUB_PROJECT:-}" ] || { set_status "$2" "$3"; rc=$?; }
    [ "$rc" != 3 ] || die "$repo isn't on a Projects board: its tickets have no columns to move between"
    exit "$rc" ;;
  *) die "usage: list | board [all] | move <key> <status> | show <key> | done <key> | key <link> | start <key> | review <key> | merged <key> <status> | comment <key> <text> | replies <key> <since>" ;;
esac
