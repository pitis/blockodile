# `blockodile update` (sourced by autopilot.sh): main as GitHub has it now, in a new folder, built and installed by the
# version you already trust. You merged it, so nothing asks. A branch, a hand edit or a change by a run still waits.
update_blockodile() {
  [ -n "$INSTALLED" ] || { echo "this updates your installed Blockodile: blockodile update" >&2; return 1; }
  local cli path sums f from odd="" target=install-terminal k=0
  update_ready || return 1
  cli="$(dirname "$(dirname "$BLOCKODILE_BIN")")"; path="$cli:$PATH"  # the installed Node builds, so it stays the one you trust
  : > "$STATE/update.log"
  # Checked on its own: `cd ""` succeeds, and the copy to remove would be the folder you are in.
  UPDATE_COPY="$(mktemp -d "${TMPDIR:-/tmp}/blockodile.XXXXXX")" && [ -n "$UPDATE_COPY" ] || return 1
  trap 'rm -rf "$UPDATE_COPY"' EXIT  # global: a local is gone by then
  mkdir "$UPDATE_COPY/home" || return 1
  # Neither the download nor the build reads your home: a run can write the git, Cargo and pnpm settings and caches there.
  env -i HOME="$UPDATE_COPY/home" PATH="$PATH" GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
    git clone -q --depth 1 --branch main -- "$UPDATE_FROM" "$UPDATE_COPY/main" \
    || { echo "main couldn't be read from GitHub: nothing was installed" >&2; return 1; }
  # --branch takes a tag of that name too.
  [ "$(git -C "$UPDATE_COPY/main" symbolic-ref -q HEAD)" = refs/heads/main ] || { echo "GitHub has no main branch: nothing was installed" >&2; return 1; }
  update_alone || return 1
  echo "building main at $(git -C "$UPDATE_COPY/main" rev-parse --short HEAD)"
  update_make "$UPDATE_COPY/home" build-terminal || { echo "main didn't build: nothing was installed ($STATE/update.log)" >&2; return 1; }

  update_alone || return 1
  # No run is going and none starts, by a tick (tick.lock) or your click (disk.lock), while the files are replaced: it
  # would find them changed.
  until lock "$STATE/tick.lock"; do sleep 0.5; k=$((k + 1))
    [ "$k" -lt 240 ] || { echo "Autopilot is still checking the trackers: try again in a moment" >&2; return 1; }; done
  trap 'rm -rf "$UPDATE_COPY" "$STATE/tick.lock"' EXIT
  disk_lock || { trap 'rm -rf "$UPDATE_COPY" "$STATE/tick.lock"' EXIT; echo "a run or a cleanup is starting: try again in a moment" >&2; return 1; }
  trap 'rm -rf "$UPDATE_COPY" "$STATE/tick.lock" "$STATE/disk.lock"' EXIT
  update_ready || return 1
  [ -d "$HOME/.config/herdr-app/mods/blockodile" ] && target=install-herdr-app
  update_make "$HOME" "$target" || { echo "the install failed ($STATE/update.log): blockodile herdr guards shows what changed" >&2; return 1; }
  # Trusted only as the copy has it. Anything else that changed (your config or rules, Node, the wrapper) is yours to approve.
  sums="$(guard_sums)" || return 1
  while read -r f; do
    case "$f" in
      "") continue ;;
      "$cli"/lib/*) from="$UPDATE_COPY/main/apps/cli/dist/${f#"$cli"/lib/}" ;;
      /*) from="" ;;
      *) from="$UPDATE_COPY/main/$f"; f="$HERE/$f" ;;
    esac
    [ -n "$from" ] && cmp -s "$from" "$f" || odd+=" $f"
  done < <(guard_changes "$sums")
  [ -z "$odd" ] || { echo "installed, but not as main has it:$odd. Approve it: blockodile herdr guards" >&2; return 1; }
  trust_guards "$(sum_of "$sums")" || return 1
  echo "installed main at $(git -C "$UPDATE_COPY/main" rev-parse --short HEAD)"
}
# Cargo and Node also read the folders above, up to /, and a run can write some of those. main's own files win over
# the other settings that are looked up that way (rust-toolchain, pnpm-workspace, tsconfig). Checked before the build and after.
update_alone() {
  local f up; up="$(cd "$UPDATE_COPY" && pwd -P)" || return 1
  while [ "$up" != / ]; do up="$(dirname "$up")"
    for f in .cargo Cargo.toml node_modules package.json .npmrc; do
      { [ ! -e "${up%/}/$f" ] && [ ! -L "${up%/}/$f" ]; } || { echo "${up%/}/$f would change the build: remove it, then update again" >&2; return 1; }
    done; done
}
# Nothing waits for your approval and nothing runs.
update_ready() {
  local changed runs="" f id
  changed="$(guard_changes | tr '\n' ' ')"
  for f in "$ITEMS"/*.json; do
    [ -e "$f" ] || continue
    # One that can't be read may be running.
    id="$(jq -rs 'if length == 1 and (.[0].status | type) == "string" then .[0] | select(.status == "running") | .id else error end' "$f" 2>/dev/null)" || id="${f##*/} (can't be read)"
    runs+="${id:+$id }"
  done
  [ -z "$changed" ] || { echo "changed since you last approved: ${changed% }. First: blockodile herdr guards" >&2; return 1; }
  [ -z "$runs" ] || { echo "still running: ${runs% }. Update when it ends" >&2; return 1; }
}
# $2 of the copy's Makefile with $1 as home, none of your environment and no terminal (in one, an install asks).
update_make() {
  env -i HOME="$1" RUSTUP_HOME="${RUSTUP_HOME:-$HOME/.rustup}" PATH="$path" LANG="${LANG:-en_US.UTF-8}" TMPDIR="${TMPDIR:-/tmp}" \
    make -C "$UPDATE_COPY/main" "$2" </dev/null >>"$STATE/update.log" 2>&1
}
