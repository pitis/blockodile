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
