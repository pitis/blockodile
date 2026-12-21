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
  repo="$(disk_repo "$clone")" || return 1
  branch="$(disk_branch "$path")" || return 1
  why="$(disk_why worktree "$path" "$id" removing)" || return 1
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
  tabs="$(run_tabs "$id")" || tabs=""
  if [ "$(get "$id" .status)" != running ] && { alive "$id" || [ -n "$tabs" ]; }; then takeover=true; fi
  while IFS= read -r root; do
    for path in "$root/$id-"*/; do
      path="${path%/}"
      [ -d "$path" ] && [ ! -L "$path" ] && [ -f "$path/.git" ] && [ ! -L "$path/.git" ] || continue
      clone="$(disk_git -C "$path" rev-parse --path-format=absolute --git-common-dir 2>/dev/null)" || continue
      clone="${clone%/.git}"; name="$id-${clone##*/}"
      [[ "${path##*/}" = "$name" || "${path##*/}" = "$name".* ]] || continue
      row="$(removal_tree "$id" "$path")" || return 1
      trees="$(jq -c --argjson row "$row" '.+[$row]' <<<"$trees")" || return 1
    done
  done < <(worktree_roots | sort -u)
  jq -ce --arg id "$id" --arg tabs "$tabs" --argjson takeover "$takeover" --argjson trees "$trees" '
    select(.kind=="ticket" and .id==$id) |
    {id,key,status,queued,started,pid,prs,$tabs,$takeover,$trees}' "$(item "$id")"
}

remove_ticket() (
  local id="${1:-}" plan token f pid cmd row path mode choice="${3:-safe}" kept=0 n
  valid_id "$id"
  [ -z "${BLOCKODILE_RUN:-}" ] && ! from_a_run || { echo "a run can't remove a ticket" >&2; return 1; }
  [ -z "$(guard_changes)" ] || { echo "Review changed guards first" >&2; return 1; }
  f="$(item "$id")"
  [ -f "$f" ] && [ ! -L "$f" ] && [ "$(get "$id" .kind)" = ticket ] || { echo "Unknown local ticket" >&2; return 1; }
  lock "$STATE/tick.lock" || { echo "Tracker check in progress. Try again." >&2; return 1; }
  trap 'rm -rf "$STATE/tick.lock"' EXIT
  lock "$STATE/disk.lock" || { echo "Worktree in use. Try again." >&2; return 1; }
  trap 'rm -rf "$STATE/disk.lock" "$STATE/tick.lock"' EXIT
  plan="$(removal_plan "$id")" && token="$(sha256 <<<"$plan" | cut -d' ' -f1)" && [ -n "$token" ] || return 1
  if [ "$#" = 1 ]; then
    jq --arg token "$token" '.+{$token,warning:"Stop this run and close its tab. Open PRs stay open. Tracker tickets and branches stay."}' <<<"$plan"
    return
  fi
  [ "$2" = "$token" ] && [[ "$choice" =~ ^(safe|keep|delete-anyway)$ ]] && [ "$#" -le 3 ] ||
    { echo "Run or worktrees changed. Preview again." >&2; return 1; }
  mkdir -p "$STATE/removed" && [ ! -L "$STATE/removed" ] || return 1
  pid="$(jq -r '.pid // empty' <<<"$plan")"
  if [ -n "$pid" ]; then
    [[ "$pid" =~ ^[1-9][0-9]+$ ]] && [ "$pid" -gt 1 ] || return 1
    if kill -0 "$pid" 2>/dev/null; then
      cmd="$(ps -ww -o command= -p "$pid")" || return 1
      [[ " $cmd " = *" $SELF _work $id "* || " $cmd " = *" $SELF _resume $id "* ]] ||
        { echo "Cannot verify the running process. Close its tab and retry." >&2; return 1; }
      stop_run "$id"
      for ((n=0; n<50; n++)); do kill -0 "$pid" 2>/dev/null || break; sleep 0.1; done
      kill -0 "$pid" 2>/dev/null && { echo "Still running. Nothing removed." >&2; return 1; }
    fi
  fi
  close_tabs "$id"
  # Preserve the record outside items so late worker writes fail and tracker scans skip it.
  mkdir "$f.lock" || return 1
  if ! mv "$f" "$STATE/removed/$id.json"; then rmdir "$f.lock"; return 1; fi
  rmdir "$f.lock"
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
  log "removed local ticket $id, kept $kept worktrees"
  echo "Removed $id from Queue. Kept $kept worktrees. Open PRs stay open."
)
