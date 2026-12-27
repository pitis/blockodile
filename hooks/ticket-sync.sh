# Remember exactly which cards changed. Empty means the start did not move a card.
start_card() (
  local id="$1" key tracker moves expected target pending="" previous='[]'
  [ "$(get "$id" .status)" = running ] || return 0
  key="$(get "$id" .key)"
  read -r tracker _ <<<"$(tracker_of "$key")"
  case "$tracker" in
    github) expected="${GITHUB_START_STATUS:-In Progress}"; target="${GITHUB_PROJECT_STATUS:-Todo}" ;;
    jira) expected="${JIRA_START_STATUS:-In Progress}"; target="To Do" ;;
    linear) expected="${LINEAR_START_STATUS:-In Progress}"; target=Todo ;;
    *) provider tickets start "$key" >/dev/null; return ;;
  esac
  if [ "$(get "$id" .addCard)" = true ] && ! ensure_queued_card "$id"; then
    put "$id" '.startPending=true'
    return 1
  fi
  if [ "$tracker" = github ] && [ "$(get "$id" .startPending)" = true ]; then
    previous="$(jq -c 'if .cardSettled then [] else .cardStart.ids // [] end' "$(item "$id")")"
  fi
  moves="$(provider tickets start "$key" yes "$previous")" || {
    log "$id: couldn't move the ticket to started"
    pending="Move to $expected pending. Retrying at the next check."
  }
  moves="$(jq -cs '.' <<<"$moves")" || return 1
  put "$id" --arg tracker "$tracker" --arg expected "$expected" --arg target "$target" --argjson moves "$moves" \
    --argjson previous "$previous" --arg pending "$pending" '
    if $pending!="" and .status=="running" then .startPending=true | .cardPending=$pending
    else del(.startPending,.cardPending) end |
    if ($moves|length)>0 then
      .cardStart={$tracker,$expected, target:(if $tracker=="github" then $target else $moves[0] end), ids:($previous+$moves|unique)}
      | del(.cardSettled)
    elif .cardStart==null and $pending=="" then .cardSettled=true else . end'
)

# Queue and Remove use the same destination, including for runs predating cardStart.
card_target() {
  local tracker
  read -r tracker _ <<<"$(tracker_of "$(jq -r .key "$1")")"
  case "$tracker" in
    github) [ -n "${GITHUB_PROJECT:-}" ] || return; target="${GITHUB_PROJECT_STATUS:-Todo}"; expected="${GITHUB_START_STATUS:-In Progress}" ;;
    jira) target="To Do"; expected="${JIRA_START_STATUS:-In Progress}" ;;
    linear) target=Todo; expected="${LINEAR_START_STATUS:-In Progress}" ;;
    *) return 1 ;;
  esac
  target="$(jq -er --arg t "$target" --arg tracker "$tracker" '
    select(.kind=="ticket" and (.cardSettled|not) and (.cardStart or .started) and .prEnded!="merged"
      and (.cardStart.tracker // $tracker)==$tracker) | .cardStart.target // $t' "$1")" || return 1
  expected="$(jq -r --arg e "$expected" '.cardStart.expected // $e' "$1")"
}

# An unreadable PR is never evidence that a card is safe to return.
restore_card() {
  local file="$1" before="$2" key="$3" tracker="$4" links th state url titles
  if [ "$tracker" = github ]; then
    [ "$CODE_HOST" = github ] || return 1
    links="$(provider code ticket-closers "${key%#*}" "${key##*#}")" || return 1
    jq -e '(.prs-.closed)|length==0' <<<"$links" >/dev/null || return 0
  elif [ "$CODE_HOST" = github ]; then
    titles="$(provider code ticket-titles "$key" | jq -r "$TITLE_KEY_JQ"'ticket_keys')" || return 1
    grep -qxF -- "$key" <<<"$titles" && return 0
  fi
  while IFS= read -r url; do
    th="$(pr_thread "$url")" || return 1
    state="$(provider code pr-state "$(jq -r .repo <<<"$th")" "$(jq -r .number <<<"$th")")" || return 1
    case "$state" in OPEN|MERGED) return 0 ;; CLOSED) ;; *) return 1 ;; esac
  done < <(jq -r '.prs[]?' <<<"$before")
  # A retry or a new run may have arrived during the PR reads.
  jq -e --argjson b "$before" '.==$b' "$file" >/dev/null || return 1
  [ "$file" = "$(item "$id")" ] || [ ! -f "$(item "$id")" ] || return 0
  PROJECT_ITEMS_CACHE="" provider tickets restore "$key" "$expected" "$target" "$(jq -c .cardStart.ids <<<"$before")" >/dev/null
}

return_card() (
  local file="$1" before key tracker id expected target pending=""
  if jq -e '.startPending' "$file" >/dev/null; then
    put_file "$file" 'del(.startPending) | if .addCard then . else del(.cardPending) end'
  fi
  [ -f "$file" ] && card_target "$file" || return 0
  before="$(jq -ce . "$file")" || return 1
  id="$(jq -r .id <<<"$before")"; key="$(jq -r .key <<<"$before")"
  if [ "$file" = "$(item "$id")" ]; then
    jq -e '.status|IN("failed","cancelled")' <<<"$before" >/dev/null || return 0
  fi
  read -r tracker _ <<<"$(tracker_of "$key")"
  [ "${2:-}" != passive ] || [ "$tracker" != jira ] || [ -n "${JIRA_TOKEN:-}" ] || return 0
  restore_card "$file" "$before" "$key" "$tracker" </dev/null || pending="Card update to $target pending. Retrying at the next check."
  put_file "$file" --argjson b "$before" --arg p "$pending" '
    if .!=$b then . elif $p!="" then .cardPending=$p else .cardSettled=true | del(.cardPending) end'
)

ensure_queued_card() {
  local key plan remaining rc message="Board addition pending. Retrying at the next check."
  key="$(get "$1" .key)"
  [ "$(tracker_of "$key")" = github ] || return 1
  plan="$(jq -c .addPlan "$(item "$1")")" || return 1
  if remaining="$(PROJECT_ITEMS_CACHE="" provider tickets ensure "$key" "$plan")"; then
    put "$1" 'del(.addCard,.addPlan,.cardPending)'
    return
  else
    rc=$?
  fi
  [ "$rc" != 3 ] || message="Cannot choose a board. Add the issue to its GitHub project, then check again."
  put "$1" --argjson plan "${remaining:-$plan}" --arg message "$message" '
    .addCard=true | .addPlan=$plan | .cardPending=$message'
  return 1
}

retry_cards() (
  shopt -s nullglob
  local files=("$ITEMS"/*.json "$STATE/removed"/*.json) f id
  [ "${#files[@]}" -gt 0 ] || return 0
  for id in $(ids_where '.addCard or .startPending' </dev/null); do
    if [ "$(get "$id" .startPending)" = true ] && [ "$(get "$id" .status)" = running ]; then
      start_card "$id"
    else
      put "$id" 'if .startPending and .status!="running" then del(.startPending,.cardPending) else . end'
      [ "$(get "$id" .addCard)" != true ] || ensure_queued_card "$id"
    fi
  done
  while IFS= read -r f; do return_card "$f" "${1:-}"; done < <(
    jq -r --arg removed "$STATE/removed/" 'select(.kind=="ticket" and (.cardSettled|not) and
      (.started or .cardStart) and ((input_filename|startswith($removed)) or (.status|IN("failed","cancelled"))))
      | input_filename' "${files[@]}")
)

# GitHub Projects can keep a closed issue in review long after it left the recent PR search.
# Read closing links from the issue itself. No dispatch, PR publication or merge in this path.
sync_cards() (
  [ "$CODE_HOST" = github ] && [ -n "${GITHUB_PROJECT:-}" ] && [ -n "$REPOS" ] || return 0
  lock "$STATE/cards.lock" || return 0
  local tmp file="$STATE/merge-sync.json" cards card key repo id result urls recorded msg prior
  tmp="$(mktemp -d)" || return 1
  trap 'rm -rf "$tmp" "$STATE/cards.lock"' EXIT
  export PROJECT_ITEMS_CACHE="${PROJECT_ITEMS_CACHE:-$tmp}"
  [ -e "$file" ] || echo '{}' > "$file"
  if ! cards="$(SOURCE=github provider tickets merge-cards)"; then
    put_file "$file" '.board={pending:"Cannot read project cards"}'
    return 1
  fi
  put_file "$file" --argjson active "$(jq -sc 'map(.key)' <<<"$cards")" '
    del(.board) | with_entries(if (.key as $k | $active | index($k)) then . elif .value.merged then del(.value.pending) else empty end)'
  while IFS= read -r card; do
    [ -n "$card" ] || continue
    key="$(jq -r .key <<<"$card")"; repo="${key%#*}"
    [[ "$key" =~ ^[a-zA-Z0-9._-]+/[a-zA-Z0-9._-]+#[1-9][0-9]*$ ]] &&
      in_list "$repo" "$REPOS" && [ "$(tracker_of "$key")" = github ] || continue
    id="$(id_for "$key")"
    if ! result="$(provider code ticket-closers "$repo" "${key##*#}" </dev/null)"; then
      put_file "$file" --arg k "$key" '.[$k].pending="Cannot verify linked pull requests"'
      continue
    fi
    recorded='[]'
    if [ -f "$(item "$id")" ]; then
      recorded="$(jq -ce --arg k "$key" 'select(.kind=="ticket" and .key==$k) | .prs // []' "$(item "$id")")" || continue
    fi
    # Extra links from a card or a local run are requirements too, never inferred from its first PR.
    # A card lists replaced PRs as well: one closed unmerged only counts when the run recorded it.
    if jq -e '(.prs|length)>0' <<<"$card" >/dev/null || [ "$recorded" != '[]' ]; then
      result="$(jq -c '.required=true' <<<"$result")"
    fi
    urls="$(jq -c .prs <<<"$result")"
    if ! jq -e --argjson card "$card" --argjson local "$recorded" '
        .merged and ((($card.prs-.closed+$local)-.prs)|length)==0' <<<"$result" >/dev/null; then
      put_file "$file" --arg k "$key" --argjson r "$result" --argjson card "$card" --argjson local "$recorded" '
        .[$k]=$r + {merged:false, prs:($r.prs+$card.prs|unique)}
        | if $r.merged and any($local[]; IN($r.closed[]))
          then .[$k].pending="A linked PR closed without merging. Check the required PRs" else . end'
      continue
    fi
    prior="$(jq -c --arg k "$key" '.[$k] | select(.merged and (.pending|not)) | .prs' "$file")"
    [ "$prior" != "$urls" ] || continue
    msg=""
    provider tickets merged "$key" "$(merged_status github)" </dev/null >/dev/null || msg="PR merged. Project update pending"
    put_file "$file" --arg k "$key" --argjson r "$result" --arg msg "$msg" '
      .[$k]=$r + (if $msg=="" then {} else {pending:$msg} end)' || return 1
    log "merged: $key ${msg:-project synchronized}"
  done <<<"$cards"
)
