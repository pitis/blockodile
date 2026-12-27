#!/usr/bin/env bash
# PreToolUse hook for autopilot runs (exit 2 = the tool call is refused and the message goes to the model).
# Runs may not change autopilot (its scripts and this hook are the guards they run under) and may not read
# config.env (the provider tokens). A first layer only: autopilot also hashes its guard files before and
# after every run and pauses itself on any change.
input="$(cat)"
tool="$(jq -r '.tool_name // ""' <<<"$input")"
cwd="$(jq -r '.cwd // ""' <<<"$input")"; [ -n "$cwd" ] || cwd="$PWD"
guard_dir="$(cd "$(dirname "$0")/.." && pwd -P)"
# Installed (beside the CLI's bundle), the whole install folder: the CLI and its node are what runs' hook runs.
[ -f "$guard_dir/../blockodile.mjs" ] && guard_dir="$(cd "$guard_dir/../.." && pwd -P)"
config="${AUTOPILOT_CONFIG:-$guard_dir/config.env}"
state="${AUTOPILOT_STATE:-$guard_dir/.state}"  # installed, it's in your home (autopilot.sh exports it)

block() { echo "Blocked: autopilot runs can't $1." >&2; exit 2; }
# Physical path: relative paths, `..` and symlinks resolve, so no spelling of a path gets past the checks. In small
# letters, as every path compared below is: this Mac's volume reads CONFIG.ENV as config.env (#53). Where a volume
# tells them apart, that only refuses more.
low() { tr '[:upper:]' '[:lower:]'; }
real_path() {
  local p; p="$(python3 -c 'import os, sys; print(os.path.realpath(os.path.join(sys.argv[1], sys.argv[2])))' "$cwd" "$1" 2>/dev/null || realpath "$1")" || return 1
  low <<<"$p"
}
guard_dir="$(low <<<"$guard_dir")"
config_real="$(real_path "$config")"
state_real="$(real_path "$state")"
# The window's settings.json holds Autopilot's settings too (guarded by their hash): readable, not writable.
settings="${BLOCKODILE_SETTINGS:-$HOME/.config/blockodile/settings.json}"
settings_real="$(real_path "$settings")"
# Automations live with the config, a folder each: its record and instructions are the owner's, like a ticket nobody
# else can edit, so a run writes only what a run is for, its reports/ and memory/.
autos_real="$(real_path "$(dirname "$config")/automations")"
# No python3 and no folder yet: still a path. An empty one would make the rules below match everything, or nothing.
[ -n "$autos_real" ] || autos_real="$(dirname "${config_real:-$config}" | low)/automations"
# Only a run of an automation has a folder there, and only its own.
own=""; [[ "${BLOCKODILE_RUN:-}" =~ ^automation-([a-z0-9][a-z0-9-]{0,39})$ ]] && own="$autos_real/${BASH_REMATCH[1]}"

case "$tool" in
  Read|Edit|Write|MultiEdit|NotebookEdit)
    path="$(jq -r '.tool_input.file_path // .tool_input.notebook_path // ""' <<<"$input")"
    [ -n "$path" ] || exit 0
    real="$(real_path "$path")" || block "use a path that can't be resolved"
    [ "$real" = "$config_real" ] && block "read autopilot's config (it holds tokens)"
    [ "$tool" = Read ] && exit 0
    [ "$real" = "$settings_real" ] && block "change the window's settings.json (it holds autopilot's settings)"
    if [ -n "$own" ]; then case "$real" in "$own"/reports/* | "$own"/memory/*) exit 0 ;; esac; fi
    case "$real/" in "$autos_real"/*) block "change an automation (a run writes only its own automation's reports/ and memory/)" ;; esac
    case "$real/" in "$guard_dir"/*) block "change autopilot's own files" ;; "$state_real"/*) block "change autopilot's state (its items, approvals and limits)" ;; esac ;;
  Grep|Glob|LS)
    # A search rooted in autopilot's folder, or in any folder that holds the config, would read the tokens.
    # Without a path the tools search the working directory.
    path="$(jq -r '.tool_input.path // ""' <<<"$input")"; path="${path:-$cwd}"
    real="$(real_path "$path")" || block "search a path that can't be resolved"
    case "$real/" in "$guard_dir"/*) block "search autopilot's own folder" ;; esac
    dir="${real%/}/"
    case "$config_real" in "$real" | "$dir"*) block "search a folder that holds autopilot's config (it holds tokens)" ;; esac ;;
  Bash)
    cmd="$(jq -r '.tool_input.command // ""' <<<"$input")"
    grep -qiE '\b(chflags|trust-guards)\b' <<<"$cmd" && block "change file flags or trust guard files"
    # Anywhere in the command, strict on purpose: text naming them is refused too (a run rewords it or uses a file).
    # Case-sensitive, as the commands are written, so prose about "a Blockodile run" is fine.
    # The rules on names below read the command as the shell will: its line continuations, $'…' escapes, quotes and
    # backslashes undone. Undoing more than the shell would only refuses more.
    nl=$'\n'; q="'"; norm="${cmd//\\$nl/}"; norm="${norm//\$$q/$q}"; norm="${norm//\\c/}"
    norm="$(printf '%b' "$norm" | tr -d "\"'\\\\")"
    grep -qE "(autopilot\.sh|blockodile)[[:space:]]+(approve|continue|retry|run|start|next|unpause|_work|_continue|reply|agent|providers|plan|chat|process-edit|wiki|herdr|console|terminal-pr|update)\b" <<<"$norm" \
      && block "approve, start or continue an item: that's the owner's"
    # Not after `blockodile`: `git -C …/blockodile add` is a run's own work.
    grep -qE "autopilot\.sh[[:space:]]+add\b" <<<"$norm" && block "add a ticket to the queue: that's the owner's"
    # Of `automation`, a run may only read: the word after each mention is one of these.
    while read -r w; do
      w="${w##*automation}"; w="${w#"${w%%[![:space:]]*}"}"
      case "$w" in list | log | starters | check) ;; *) block "change an automation: a run may only list, log, starters or check" ;; esac
    done < <(grep -oE "(autopilot\.sh|blockodile)[[:space:]]+automation([[:space:]]+[^[:space:];|&)]*)?" <<<"$norm")
    # A program named by a variable can be any of them.
    grep -qE '(^|[[:space:];&|(])(\$|`)[^[:space:]]*[[:space:]]+automation\b' <<<"$norm" \
      && block "run a command named by a variable on automations"
    # The engine knows a run by BLOCKODILE_RUN, and by its callers: a command that clears or sets it, or empties the
    # environment for the engine, is refused. So is a bare env, which would print it all.
    grep -q 'BLOCKODILE_RUN' <<<"$norm" && grep -qE '\bunset\b|\benv\b.*[[:space:]](-[a-zA-Z]*u|--unset)|BLOCKODILE_RUN[[:space:]]*\+?=' <<<"$norm" \
      && block "clear or set BLOCKODILE_RUN (the engine knows a run by it)"
    grep -qE '\b(env[[:space:]]+(-[a-zA-Z]*i\b|-([[:space:]]|$)|--ignore-environment)|exec[[:space:]]+-[a-zA-Z]*c\b)[^;&|]*(blockodile|autopilot)' <<<"$norm" \
      && block "run the engine with its environment emptied"
    grep -qE '(^|[;&|(]|\$\()[[:space:]]*env[[:space:]]*($|[;&|)])' <<<"$norm" && block "print the whole environment (env alone)"
    grep -qiF -e "$(basename "$config")" -e "$config_real" <<<"$cmd" && block "touch autopilot's config (it holds tokens)"
    # Any mention of autopilot's folder or its state (the trusted manifest, the limits, the item records)
    # together with anything that can write, move or delete.
    # The automations' folder too: a run writes its report and memory with the Write tool, which is checked by path.
    # A shell started inside that folder names it without a word (`> ../instructions.md`): its cwd counts as a mention.
    near="$cmd"; case "$(real_path "$cwd")/" in "$autos_real"/*) near="$cmd $autos_real" ;; esac
    if grep -qiE "${guard_dir//./\\.}|${state//./\\.}|${state_real//./\\.}|${autos_real//./\\.}|autopilot/(autopilot\.sh|hooks|prompts|providers)|\.state/|guards\.sha256|limits\.env|blockodile/(settings\.json|automations)" <<<"$near" \
       && grep -qE '(^|[^0-9&>])>[^&]|>>|\btee\b|\bsed[[:space:]]+(-[a-zA-Z]*i|--in-place)|\bperl[[:space:]]+-[a-z]*i|\b(mv|cp|rm|rmdir|ln|chmod|chown|install|truncate|dd|rsync|touch|mkdir|unlink|patch)\b|\bgit[[:space:]].*\b(checkout|restore|apply|mv|rm|stash|clean)\b|\b(python3?|ruby|perl|node)[[:space:]]+-[ce]\b|\b(bash|sh|zsh)[[:space:]]+-c\b|\beval\b' <<<"$cmd"; then
      block "change autopilot's own files"
    fi ;;
esac
exit 0
