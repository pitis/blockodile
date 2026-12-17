# Sourced by the installed engine. Never type into a pre-existing pane.
console_tabs() (
  local ws="" page out tab pane command snapshot first="" saved="$STATE/console-workspace"
  local config="$AUTOPILOT_CONFIG" state="$STATE" settings="$SETTINGS" scope
  [[ "$config" = /* ]] || config="$PWD/$config"
  [[ "$state" = /* ]] || state="$PWD/$state"
  [[ "$settings" = /* ]] || settings="$PWD/$settings"
  scope="$(printf '%s\0' "$HERDR_SESSION" "$config" "$state" "$settings" | sha256 | cut -d' ' -f1)" || exit 1
  saved="$STATE/console-workspace-$scope"
  lock "$STATE/console.lock" || { echo "Workspace setup is already running" >&2; exit 1; }
  trap 'rm -rf "$STATE/console.lock"' EXIT
  snapshot="$(herdr_ api snapshot | jq -ce '.result.snapshot')" || exit 1
  if [ -f "$saved" ]; then
    ws="$(jq -r --arg id "$(cat "$saved")" '.workspaces[] | select(.workspace_id==$id and .label=="Blockodile") | .workspace_id' <<<"$snapshot")" || exit 1
  fi
  for page in Board Queue Reviews; do
    tab=""
    if [ -n "$ws" ]; then
      tab="$(jq -r --arg w "$ws" --arg l "$page" '[.tabs[] | select(.workspace_id==$w and .label==$l)][0].tab_id // empty' <<<"$snapshot")" || exit 1
    fi
    if [ -z "$tab" ]; then
      if [ -z "$ws" ]; then
        out="$(herdr_ workspace create --label Blockodile --cwd "$HOME" --no-focus)" || exit 1
        ws="$(jq -er '.result.workspace.workspace_id | select(length>0)' <<<"$out")" || exit 1
        printf '%s\n' "$ws" > "$saved.new" && mv "$saved.new" "$saved" || exit 1
      else
        out="$(herdr_ tab create --workspace "$ws" --label "$page" --cwd "$HOME" --no-focus)" || exit 1
      fi
      tab="$(jq -er '.result.tab.tab_id | select(length>0)' <<<"$out")" || exit 1
      pane="$(jq -er '.result.root_pane.pane_id | select(length>0)' <<<"$out")" || exit 1
      printf -v command 'exec /usr/bin/env AUTOPILOT_CONFIG=%q AUTOPILOT_STATE=%q BLOCKODILE_SETTINGS=%q %q herdr view %q' \
        "$config" "$state" "$settings" "$BLOCKODILE_BIN" "$page"
      if ! herdr_ tab rename "$tab" "$page" >/dev/null || ! herdr_ pane run "$pane" "$command" >/dev/null; then
        herdr_ tab close "$tab" >/dev/null 2>&1
        exit 1
      fi
    fi
    [ -n "$first" ] || first="$tab"
  done
  herdr_ tab focus "$first" >/dev/null
)

console() {
  [ -x "$BLOCKODILE_BIN" ] || { echo 'Install the CLI with blockodile apply first' >&2; return 1; }
  herdr_ready && console_tabs || { echo 'Cannot open Blockodile in Herdr' >&2; return 1; }
  if [ -t 0 ] && [ -t 1 ] && [ -z "${HERDR_ENV:-}" ]; then
    herdr_env herdr --session "$HERDR_SESSION"
  else
    printf 'Blockodile workspace ready. Attach with herdr --session %q\n' "$HERDR_SESSION"
  fi
}
