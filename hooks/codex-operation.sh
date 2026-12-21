# Codex has no per-invocation trusted hook file. Keep built-in execution and
# writes off. Expose one sandboxed command tool behind both run checks.
codex_operation() {
  local dir bin arguments decision root="" memory="" rc=0 timeout="" mode=write
  local model_args=() requested=""
  if [ "$kind" = automation ]; then
    requested="$(auto_get "$(auto_of "$id")" .model)"
    if [ -n "$requested" ]; then
      [[ "$requested" =~ ^$MODEL_NAME$ ]] || { provider_failure "Invalid automation model"; return; }
      model_args=(--model "$requested")
      put "$id" --arg m "$requested" '.model=$m'
    fi
  fi
  local clone="$WORKSPACE/${target##*/}"
  project_checkout "$clone" && [ "$(disk_repo "$clone" | tr '[:upper:]' '[:lower:]')" = "${target,,}" ] ||
    { provider_failure "Missing or mismatched project checkout"; return; }
  case "$kind" in
    plan|process-edit|chat|mention) mode=read ;;
    *) root="$(worktree_root "$target")" && prepare_worktree_root "$root" ||
         { provider_failure "Cannot prepare worktree directory"; return; } ;;
  esac
  if [ "$kind" = automation ]; then
    memory="$AUTOS/$(auto_of "$id")/memory"
    [ ! -L "$memory" ] && [ ! -L "$reports" ] && [ ! -L "${memory%/*}" ] ||
      { provider_failure "Unsafe automation folder"; return; }
  fi
  bin="$(codex_binary)" || { provider_failure "Codex unavailable"; return; }
  dir="$(mktemp -d)" || { provider_failure "Cannot create a private run directory"; return; }
  mkdir "$dir/empty" &&
    jq -n --arg id "$id" --arg workspace "$WORKSPACE" --arg repo "$target" --arg mode "$mode" \
      --arg policy "$BLOCKODILE_BIN" --arg bin "$bin" --arg config "$AUTOPILOT_CONFIG" --arg state "$STATE" \
      --arg settings "$SETTINGS" --arg root "$root" --arg memory "$memory" --args \
      '{id:$id,workspace:$workspace,repo:$repo,mode:$mode,policy:$policy,bin:$bin,config:$config,
        state:$state,settings:$settings,root:$root,memory:$memory,denied:$ARGS.positional}' "${denied[@]}" > "$dir/run.json" &&
    arguments="$(jq -cn --arg tool "$HERE/hooks/operation-tool.py" --arg config "$dir/run.json" '["-I",$tool,$config]')" || rc=1
  prompt+=$'\nUse the blockodile command tool for all project access. Its working directory is the workspace. Use one literal command at a time, without shell expansion, redirects or pipelines. The clone is read-only. Use an approved worktree for edits.'
  [ "$kind" != automation ] || prompt+=$'\nReturn the Markdown report in your final answer before the AUTOPILOT line. The host writes the report file.'
  printf '%s\n' "$prompt" > "$dir/input" || rc=1
  if [ "$rc" = 0 ] && decision="$(jq -n --rawfile prompt "$dir/input" --arg cwd "$WORKSPACE" '{prompt:$prompt,cwd:$cwd}' |
    BLOCKODILE_RUN="$id" "$BLOCKODILE_BIN" hook codex UserPromptSubmit)" && [ -z "$decision" ]; then
    env -i HOME="$HOME" PATH="$PATH" LANG="${LANG:-en_US.UTF-8}" BLOCKODILE_RUN="$id" \
      python3 -I "$HERE/hooks/ticket-process.py" "$((limit * SECONDS_PER_MINUTE))" "$bin" exec \
      "${model_args[@]}" --ignore-user-config --strict-config --ephemeral --skip-git-repo-check -C "$dir/empty" \
      --sandbox read-only --disable shell_tool --disable unified_exec --disable multi_agent --disable shell_snapshot \
      -c 'approval_policy="never"' -c 'web_search="disabled"' -c 'mcp_servers.blockodile.command="python3"' \
      -c "mcp_servers.blockodile.args=$arguments" -c 'mcp_servers.blockodile.required=true' \
      -c 'mcp_servers.blockodile.tools.command.approval_mode="approve"' -c 'mcp_servers.blockodile.tool_timeout_sec=600' \
      -o "$dir/output" - < "$dir/input" > "$dir/model" || rc=$?
  else rc=2; fi
  if [ "$(get "$id" .status)" != running ]; then rm -rf "$dir"; return; fi
  if ! guards_hold "$id" after; then
    rm -rf "$dir"; auto_changed "$id"; provider_failure "Guard files changed"; return
  fi
  if [ "$rc" = 0 ] && [ -s "$dir/output" ]; then
    local actual
    actual="$(head -1 "$dir/model")"
    [ -z "$actual" ] || put "$id" --arg m "$actual" '.model=$m'
    jq -Rsc "$JQ_REDACT"'{type:"result",result:redact}' "$dir/output" >> "$logf" || rc=1
    if [ "$kind" = automation ]; then
      ( set -C; jq -r '.result | sub("AUTOPILOT: .*";"")' "$logf" > "$report.md" ) || rc=1
    fi
  else
    [ "$rc" != 124 ] || timeout=1
    [ "$rc" != 0 ] || rc=1
  fi
  rm -rf "$dir"
  if [ "$rc" != 0 ]; then
    jq -nc --arg rc "$rc" '{type:"result",result:("AUTOPILOT: FAILED Codex unavailable, blocked or interrupted (exit "+$rc+")")}' >> "$logf"
  fi
  finalize "$id" "$logf" "$rc" "$timeout"
}
