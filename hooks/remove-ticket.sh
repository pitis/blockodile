# Sourced by autopilot.sh. No path supplied by a caller is ever passed to git.
# Include contents as well as names: another edit to an already dirty file invalidates consent.
removal_fingerprint() (
  cd "$1" || exit 1
  {
    disk_git rev-parse HEAD &&
    disk_git diff --binary --no-ext-diff --no-textconv HEAD &&
    disk_git diff --cached --binary --no-ext-diff --no-textconv HEAD &&
    disk_git ls-files --others --exclude-standard -z |
      while IFS= read -r -d '' file; do
        [ -f "$file" ] && [ ! -L "$file" ] || exit 1
        printf '%s\0' "$file"
        disk_git hash-object --no-filters -- "$file" || exit 1
      done
  } | sha256 | cut -d' ' -f1
)

removal_tree() {
  local id="$1" path="$2" clone repo branch why mode=keep changes=null unpushed=null fingerprint=""
  clone="$(disk_git -C "$path" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || return 1
  clone="${clone%/.git}"
  if repo="$(disk_repo "$clone")" && [ -n "$repo" ] && branch="$(disk_branch "$path")"; then
    why="$(disk_why worktree "$path" "$id" removing)" || why="Cannot verify worktree ownership"
  else
    repo="${clone##*/}"; branch=""; why="Cannot verify repository or branch"
  fi
  if [ -z "$why" ]; then
    if changes="$(disk_git -C "$path" status --porcelain --untracked-files=all | awk 'END{print NR}')" &&
       unpushed="$(disk_git -C "$path" rev-list --count HEAD --not --remotes)" &&
       fingerprint="$(removal_fingerprint "$path")" && [ -n "$fingerprint" ]; then
      mode=clean
      [ "$changes" = 0 ] && [ "$unpushed" = 0 ] || mode=risk
    else
      why="Cannot verify local files or commits"
    fi
  fi
  jq -cn --arg repo "$repo" --arg path "$path" --arg clone "$clone" --arg branch "$branch" \
    --arg mode "$mode" --arg why "$why" --arg fingerprint "$fingerprint" \
    --argjson changes "${changes:-null}" --argjson unpushed "${unpushed:-null}" \
    '{ $repo,$path,$clone,$branch,$mode,$why,$changes,$unpushed,$fingerprint }'
}

removal_plan() {
  local id="$1" root path clone name row trees='[]' tabs takeover=false
  local expected target=""
  card_target "$(item "$id")" || target=""
  tabs="$(run_tabs "$id")" || tabs=""
  if [ "$(get "$id" .status)" != running ] && { alive "$id" || [ -n "$tabs" ]; }; then takeover=true; fi
  while IFS= read -r root; do
    for path in "$root/$id-"*/; do
      path="${path%/}"
      [ -d "$path" ] && [ ! -L "$path" ] && [ -f "$path/.git" ] && [ ! -L "$path/.git" ] || continue
      clone="$(disk_git -C "$path" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || continue
      clone="${clone%/.git}"
      local repo
      repo="$(disk_repo "$clone")" || repo="$clone"
      name="$id-${repo##*/}"
      [[ "${path##*/}" = "$name" || "${path##*/}" = "$name".* ]] || continue
      row="$(removal_tree "$id" "$path")" || return 1
      trees="$(jq -c --argjson row "$row" '.+[$row]' <<<"$trees")" || return 1
    done
  done < <(worktree_roots | sort -u)
  jq -ce --arg id "$id" --arg tabs "$tabs" --argjson takeover "$takeover" --argjson trees "$trees" \
    --arg target "$target" --arg expected "${expected:-}" '
    select(.kind=="ticket" and .id==$id) |
    {id,key,status,queued,started,pid,prs,$tabs,$takeover,$trees,$target,$expected}' "$(item "$id")"
}

remove_ticket() (
  local id="${1:-}" plan token identity digest stopped="" f pid cmd row path mode choice="${3:-safe}" kept=0 n
  valid_id "$id"
  [ -z "${BLOCKODILE_RUN:-}" ] && ! from_a_run || { echo "a run can't remove a ticket" >&2; return 1; }
  [ -z "$(guard_changes)" ] || { echo "Review changed guards first" >&2; return 1; }
  . "$HERE/hooks/ticket-sync.sh" || return 1
  f="$(item "$id")"
  [ -f "$f" ] && [ ! -L "$f" ] && [ "$(get "$id" .kind)" = ticket ] || { echo "Unknown local ticket" >&2; return 1; }
  lock "$STATE/tick.lock" || { echo "Tracker check in progress. Try again." >&2; return 1; }
  trap 'rm -rf "$STATE/tick.lock"' EXIT
  lock "$STATE/disk.lock" || { echo "Worktree in use. Try again." >&2; return 1; }
  trap 'rm -rf "$STATE/disk.lock" "$STATE/tick.lock"' EXIT
  plan="$(removal_plan "$id")" || { echo "Cannot read this ticket. Refresh and retry." >&2; return 1; }
  identity="$(jq -c 'del(.trees)' <<<"$plan" | sha256 | cut -d' ' -f1)" &&
    digest="$(sha256 <<<"$plan" | cut -d' ' -f1)" && [ -n "$identity" ] && [ -n "$digest" ] || return 1
  token="$identity.$digest"
  if [ "$#" = 1 ]; then
    jq --arg token "$token" '.+{$token,warning:(
      (if .target=="" then "The card stays where it is."
       else "The card returns to \(.target) only if it is still in \(.expected) and has no open or merged pull request." end)
      + " Open pull requests stay open. Branches are kept.")}' <<<"$plan"
    return
  fi
  # A busy worker can edit between clicks. Never discard changes on stale consent.
  if [[ "$2" = "$identity".* && "$2" != "$token" && "$choice" = safe ]] &&
     [ "$(jq -r .status <<<"$plan")" = running ]; then choice=keep; fi
  { [ "$2" = "$token" ] || [[ "$2" = "$identity".* && "$choice" = keep ]]; } &&
    [[ "$choice" =~ ^(safe|keep|delete-anyway)$ ]] && [ "$#" -le 3 ] ||
    { echo "Run or worktrees changed. Preview again." >&2; return 1; }
  mkdir -p "$STATE/removed" && [ ! -L "$STATE/removed" ] || return 1
  # Wait for a writer before stopping the worker. As in put_file, clear a stale lock once.
  n=0
  until mkdir "$f.lock" 2>/dev/null; do
    n=$((n+1))
    [ "$n" != 101 ] || rmdir "$f.lock" 2>/dev/null
    [ "$n" -lt 200 ] || { echo "Ticket is busy. Nothing stopped. Try again." >&2; return 1; }
    sleep 0.1
  done
  trap 'rmdir "$f.lock" 2>/dev/null; rm -rf "$STATE/disk.lock" "$STATE/tick.lock"' EXIT
  [ "$(jq -c '{id,key,status,queued,started,pid,prs}' "$f")" = "$(jq -c '{id,key,status,queued,started,pid,prs}' <<<"$plan")" ] ||
    { echo "Ticket changed. Preview again." >&2; return 1; }
  pid="$(jq -r '.pid // empty' <<<"$plan")"
  if [ -n "$pid" ]; then
    [[ "$pid" =~ ^[1-9][0-9]+$ ]] && [ "$pid" -gt 1 ] || return 1
    if kill -0 "$pid" 2>/dev/null; then
      cmd="$(ps -ww -o command= -p "$pid")" || return 1
      [[ " $cmd " = *" $SELF _work $id "* || " $cmd " = *" $SELF _resume $id "* ]] ||
        { echo "Cannot verify the running process. Close its tab and retry." >&2; return 1; }
      stop_run "$id"; stopped=1
      for ((n=0; n<50; n++)); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
      kill -0 "$pid" 2>/dev/null && { echo "Still running. Nothing removed." >&2; return 1; }
    fi
  fi
  [ -n "$stopped" ] || close_tabs "$id"
  # Preserve the record outside items so late worker writes fail and tracker scans skip it.
  mv "$f" "$STATE/removed/$id.json" || return 1
  rmdir "$f.lock"
  trap 'rm -rf "$STATE/disk.lock" "$STATE/tick.lock"' EXIT
  while IFS= read -r row; do
    path="$(jq -r .path <<<"$row")"; mode="$(jq -r .mode <<<"$row")"
    local flags=()
    if [ "$mode" = risk ] && [ "$choice" = delete-anyway ]; then flags=(--force)
    elif [ "$choice" = keep ] || [ "$mode" != clean ]; then kept=$((kept+1)); continue; fi
    if [ "$(removal_tree "$id" "$path")" != "$row" ] ||
       ! disk_git -C "$(jq -r .clone <<<"$row")" worktree remove "${flags[@]}" "$path" 2>>"$STATE/autopilot.log"; then
      kept=$((kept+1))
    fi
  done < <(jq -c '.trees[]' <<<"$plan")
  rm -rf "$STATE/disk.lock" "$STATE/tick.lock"
  trap - EXIT
  if jq -e '.addCard' "$STATE/removed/$id.json" >/dev/null; then
    put_file "$STATE/removed/$id.json" 'del(.addCard,.addPlan,.cardPending)'
  fi
  return_card "$STATE/removed/$id.json"
  [ -z "$stopped" ] || continue_after
  log "removed local ticket $id, kept $kept worktrees"
  echo "Removed $id from Queue. Kept $kept worktrees. Open PRs stay open."
)
