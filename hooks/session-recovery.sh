# Loaded only by the guarded reconcile and recover commands. Planning is read-only.
# A saved session is opened interactively. Only engine-owned, idempotent steps may run again.
recovery_plan() {
  local record="$1" id repo kind tree dirty head pr number action=inspect reason
  id="$(jq -r .id <<<"$record")"
  repo="$(project_of "$id")"
  kind="$(jq -r .kind <<<"$record")"
  # Claude's runs don't record a worktree: one here is left from an earlier Codex run.
  tree="$(jq -r 'if .provider=="codex" then .worktree // .publication.tree // .verified.tree // "" else "" end' <<<"$record")"
  number="$(jq -r '.number // ""' <<<"$record")"
  reason="Inspect the log and repository before continuing manually."
  if [ -n "$tree" ]; then
    if ! { ticket_tree_path "$tree" "$id" "$repo" && [ "$(disk_repo "$tree")" = "$repo" ] &&
      head="$(disk_git -C "$tree" rev-parse --verify HEAD)" &&
      dirty="$(GIT_OPTIONAL_LOCKS=0 disk_git -C "$tree" status --porcelain)"; } 2>/dev/null; then
      reason="Cannot verify the worktree. Check its location and the log."
    elif publication_matches "$record" "$tree" "$head" "$dirty"; then
      action=retry; reason="Resume publication after rechecking the saved patch and remote branch."
    elif [ -n "$dirty" ]; then
      reason="Inspect local edits in the worktree. Save them before starting another run."
    else
      reason="Inspect the saved worktree and log before continuing manually."
    fi
  elif [[ "$kind" =~ ^(findings|review|fix)$ ]]; then
    if [ "$CODE_HOST" != github ] || ! in_list "$repo" "$REPOS" || ! [[ "$number" =~ ^[1-9][0-9]*$ ]] ||
       ! pr="$(provider code pr-head "$repo" "$number" 2>/dev/null)" ||
       ! jq -e --argjson item "$record" '.state=="OPEN" and .draft==false and .sha!=null and
          (.sha==$item.sha or ($item.kind=="fix" and $item.sha==null)) and
          ($item.baseSha==null or .baseSha==$item.baseSha)' <<<"$pr" >/dev/null; then
      reason="PR changed or unavailable. Check its latest revision in Reviews."
    elif jq -e '.reviewSubmission!=null' <<<"$record" >/dev/null; then
      reason="Check GitHub for the submitted verdict before continuing manually."
    elif [ "$kind" = findings ] || { [ "$kind" = review ] && jq -e '.reviewResume!=null' <<<"$record" >/dev/null; }; then
      action=retry; reason="Retry the review with current rules and verified results."
    elif [ "$kind" = fix ] && session_of "$id" >/dev/null; then
      action=resume; reason="Check the PR and local edits in the saved session before finishing the fix."
    fi
  elif [ "$kind" = ticket ] && session_of "$id" >/dev/null; then
    action=resume; reason="Open the saved session to check edits and any existing PR."
  fi
  local token  # not of .openSeen: when its ticket was last asked about says nothing of the run
  token="$(sum_of "$(jq -cS 'del(.recovery,.openSeen)' <<<"$record")|$action|${head:-}|${pr:-}")" || return 1
  jq -cn --arg a "$action" --arg r "$reason" --arg t "$token" '{action:$a,reason:$r,token:$t}'
}

# A committed publication must be clean. Before commit the reviewed diff itself
# is expected to be dirty, so compare it with the original verification digest.
# A worker can die after its commit and before .publication is saved: like
# ticket_restore_verified, accept that one clean commit when its diff is the verified one.
publication_matches() {
  local record="$1" tree="$2" head="$3" dirty="$4" digest extra base hidden
  jq -e --arg tree "$tree" '.kind=="ticket" and .provider=="codex" and .worktree==$tree and
    ((.publication // .verified).tree==$tree)' <<<"$record" >/dev/null || return 1
  if jq -e '.publication!=null' <<<"$record" >/dev/null; then
    [ -z "$dirty" ] && [ "$(jq -r .publication.head <<<"$record")" = "$head" ]
    return
  fi
  base="$(jq -r .verified.base <<<"$record")"
  { [ "$base" = "$head" ] ||
    { [ -z "$dirty" ] && [ "$(disk_git -C "$tree" show -s --format=%P "$head")" = "$base" ]; }; } &&
    hidden="$(disk_git -C "$tree" ls-files -v | awk '/^[a-zS] / {print "hidden"}')" && [ -z "$hidden" ] &&
    extra="$(disk_git -C "$tree" ls-files --others --exclude-standard)" && [ -z "$extra" ] &&
    digest="$(disk_git -C "$tree" diff --no-ext-diff --no-textconv "$base" -- | sha256 | cut -d' ' -f1)" &&
    [ "$digest" = "$(jq -r .verified.digest <<<"$record")" ]
}

interrupted_item() {
  jq -ec 'select(.status=="failed" and .note=="worker died" and .pid==null and .prEnded==null and
    (.kind|IN("ticket","fix","review","findings")))' "$(item "$1")"
}

reconcile_sessions() {
  local id before plan tab tabs update
  reap
  # Restore links from a single snapshot. Never focus, close or launch tabs on refresh.
  if tabs="$(herdr_ api snapshot 2>/dev/null | jq -ce '.result.snapshot |
      [.workspaces[] | select(.label=="Autopilot") | .workspace_id] as $ws |
      [.tabs[] | select(.workspace_id | IN($ws[]))]')"; then
    for id in $(ids_where '.pid!=null'); do
      before="$(jq -ce 'select(.pid!=null)' "$(item "$id")")" || continue
      tab="$(jq -c --arg id "$id" 'map(select(.label==$id)) | if length==1 then .[0].tab_id else null end' <<<"$tabs")"
      # Bind once per worker. Reusing the label does not transfer the session.
      update="$(jq -c --argjson t "$tab" '
        .attachedTab //= $t | .tabUnavailable=($t==null or .attachedTab!=$t)
      ' <<<"$before")" || return 1
      [ "$update" != "$before" ] || continue
      put "$id" --argjson before "$before" --argjson updated "$update" 'if .==$before then $updated else . end' || return 1
    done
  fi
  for id in $(ids_where '.status=="failed" and .note=="worker died" and .prEnded==null'); do
    before="$(interrupted_item "$id")" || continue
    plan="$(recovery_plan "$before")" || continue
    jq -e --argjson p "$plan" '.recovery==$p' <<<"$before" >/dev/null && continue
    put "$id" --argjson before "$before" --argjson p "$plan" 'if .==$before then .recovery=$p else . end' || return 1
  done
}

recovery_tab_free() {
  local tabs
  tabs="$(run_tabs "$1")" && [ -z "$tabs" ] && interrupted_item "$1" >/dev/null ||
    { echo "Check the existing Herdr tab or refresh the run before recovery." >&2; return 1; }
}

recover_session() (
  local id="$1" token="$2" before plan
  valid_id "$id"
  lock "$STATE/disk.lock" || { echo "Another session is starting. Refresh the queue." >&2; exit 1; }
  trap 'rm -rf "$STATE/disk.lock"' EXIT
  before="$(interrupted_item "$id")" && plan="$(recovery_plan "$before")" &&
    jq -e --arg t "$token" --argjson p "$plan" '.recovery==$p and $p.token==$t and $p.action!="inspect"' <<<"$before" >/dev/null &&
    [ "$before" = "$(interrupted_item "$id")" ] || { echo "Recovery changed. Refresh and inspect the run." >&2; exit 1; }
  if [ "$(jq -r .action <<<"$plan")" = resume ]; then
    take_over_now "$id" --recover
  else
    start_now "$id" recover
  fi
)
