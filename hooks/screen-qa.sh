# A ticket can own several PRs. Keep each result with its exact link and commit.
linked_ticket() {
  local files=("$ITEMS"/*.json)
  [ -f "${files[0]:-}" ] || return 0
  jq -rs --arg url "$1" '[.[] | select(.kind=="ticket" and any(.prs[]?; .==$url))]
    | sort_by(.finished) | last | .id // empty' "${files[@]}"
}

managed_branch() {
  [ -n "$BRANCH_PREFIX" ] || return 1
  [[ "$1" == "$BRANCH_PREFIX"* ]] && return 0
  [[ "$1" =~ ^codex/ticket-[1-9][0-9]*$ ]] || return 1
  local t; t="$(linked_ticket "$2")" || return 1
  [[ "$t" =~ ^[A-Za-z0-9._-]+$ && "$(get "$t" .checkedHead)" =~ ^[0-9a-f]{40}$ &&
     "$2" == "https://github.com/$(get "$t" .repo)/pull/"* &&
     "$(get "$t" .key)" == "$(get "$t" .repo)#${1##*-}" ]]
}

patch_reviewed() {
  local t="$1" repo="$2" n="$3" f head url
  head="$(get "$t" .checkedHead)"; url="https://github.com/$repo/pull/$n"
  [[ "$head" =~ ^[0-9a-f]{40}$ && "$n" =~ ^[1-9][0-9]*$ ]] || return
  f="$(findings_file "$repo" "$n")"
  findings_ready "$f" || return
  # A draft with outstanding findings needs review when marked ready.
  put_file "$f" -c --arg u "$url" --arg h "$head" --arg at "$(now)" --arg draft "$(get "$t" .reviewDraft)" '
    select(.url==null or .url==$u) | .auto=true | .url=$u |
    if $draft=="true" or .head then . else .head=$h | .at=$at end' || return
  [ "$(get "$t" .reviewDraft)" != true ] || return 0
  screen_qa "$repo" "$n" "$f"
}

screen_qa() (
  local repo="$1" n="$2" f="$3" url="https://github.com/$1/pull/$2" clone
  clone="$(repo_base "$1")"
  local t head pr base result fix branch
  [ "$CODE_HOST" = github ] || return 0
  t="$(linked_ticket "$url")" || return
  [[ "$t" =~ ^[A-Za-z0-9._-]+$ ]] || return 0
  # Serialize publication per PR. A second review waits, then reads the latest
  # report under the lock, even if the previous head changed during capture.
  while ! lock "$f.screen"; do
    [ -f "$f" ] || return 1
    sleep 1
  done
  trap 'rm -rf "$f.screen"' EXIT
  head="$(jq -er --arg u "$url" 'select(.url==$u and all(.findings[]; .state!="open")) | .head' "$f")" || return
  [[ "$head" =~ ^[0-9a-f]{40}$ ]] && valid_checkout "$clone" "$repo" || return
  pr="$(provider code pr-head "$repo" "$n")" &&
    jq -e --arg h "$head" --arg u "$url" '.url==$u and .sha==$h and .state=="OPEN" and .draft==false and .fork==false' <<<"$pr" >/dev/null || return
  own_pr "$pr" && guards_hold "$t" before || return
  base="$(jq -r .baseSha <<<"$pr")"; branch="$(jq -r .branch <<<"$pr")"
  [[ "$base" =~ ^[0-9a-f]{40}$ ]] || return
  put "$t" --arg u "$url" --arg h "$head" '.screenQA[$u]={head:$h,state:"running"}' || return
  result="$(QA_REDACT="$JQ_REDACT" BLOCKODILE_RUN="$t" python3 -I "$HERE/hooks/screen-qa.py" "$clone" "$repo" "$n" "$base" "$head" "$STATE/text/$t.txt" 2>>"$STATE/autopilot.log")" ||
    result='{"state":"unavailable"}'
  jq -e --arg h "$head" '.head==$h and all(.findings[]; .state!="open")' "$f" >/dev/null || return
  put "$t" --arg u "$url" --arg h "$head" --argjson q "$result" '
    select(.screenQA[$u].head==$h) | .screenQA[$u]=($q + {head:$h})' || return
  jq -e '.state=="failed"' <<<"$result" >/dev/null || return 0
  own_pr "$pr" && guards_hold "$t" before || return
  fix="fix-$(id_for "$repo")-$n"
  fix_taken "$fix" && return 0
  provider code pr-head "$repo" "$n" | jq -e --arg h "$head" --arg b "$branch" '
    .sha==$h and .branch==$b and .mine and .fork==false and .draft==false and .state=="OPEN"' >/dev/null || return
  # Count before dispatch. A failed repair or another push cannot start a loop.
  put_file "$f" -c --arg h "$head" 'select(.head==$h and .qaRound!=true) | .qaRound=true' || return
  fix_write "$fix" "$(jq -c --arg id "$fix" --arg r "$repo" --argjson n "$n" --arg t "$(now)" \
    --arg u "$(get "$fix" .upTo)" --argjson q "$result" --arg m "$(get "$t" .manual)" '
    {id:$id,kind:"fix",repo:$r,number:$n,url,title,branch,sha,followup:"qa",askedBy:"",outsiders:"",
     upTo:$u,status:"queued",queued:$t,manual:($m=="true"),
     qaFailures:([$q.points | to_entries[] | select(.value.state=="failed") |
       "#\(.key+1) P1 QA: \(.value.point) — \(.value.observed)"] | join("\n"))}' <<<"$pr")"
)
