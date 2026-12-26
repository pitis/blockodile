# `blockodile update` (sourced by autopilot.sh): main as GitHub has it now, in a new folder, built and installed by the
# version you already trust. You merged it, so nothing asks. A branch, a hand edit or a change by a run still waits.
update_blockodile() {
  [ -n "$INSTALLED" ] || { echo "this updates your installed Blockodile: blockodile update" >&2; return 1; }
  local cli copy path changed sums target=terminal k=0
  update_ready || return 1
  cli="$(dirname "$(dirname "$BLOCKODILE_BIN")")"; path="$cli:$PATH"  # the installed Node builds, so it stays the one you trust
  copy="$(mktemp -d)" || return 1
  # shellcheck disable=SC2064
  trap "rm -rf '$copy'" EXIT
  # Without your git config: a run can write that file, and it can send an address elsewhere.
  env -i HOME="$HOME" PATH="$PATH" GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
    git clone -q --depth 1 --branch main -- "$UPDATE_FROM" "$copy/main" \
    || { echo "main couldn't be read from GitHub: nothing was installed" >&2; return 1; }
  echo "building main at $(git -C "$copy/main" rev-parse --short HEAD)"
  update_make build-terminal || { echo "main didn't build: nothing was installed ($STATE/update.log)" >&2; return 1; }

  # No check of the trackers starts a run, and none is going, while the files are replaced: it would find them changed.
  until lock "$STATE/tick.lock"; do sleep 0.5; k=$((k + 1))
    [ "$k" -lt 240 ] || { echo "Autopilot is still checking the trackers: try again in a moment" >&2; return 1; }; done
  # shellcheck disable=SC2064
  trap "rm -rf '$copy' '$STATE/tick.lock'" EXIT
  update_ready || return 1
  [ -d "$HOME/.config/herdr-app/mods/blockodile" ] && target=herdr-app
  update_make "$target" || { echo "the install failed ($STATE/update.log): blockodile herdr guards shows what changed" >&2; return 1; }
  # An install writes its own folder only: your config, settings and rules changing meanwhile are yours to approve.
  sums="$(guard_sums)" || return 1
  changed="$(guard_changes "$sums" | grep '^/' | grep -vF "$cli/")"
  [ -z "$changed" ] || { echo "installed, but this changed meanwhile: $changed. Approve it: blockodile herdr guards" >&2; return 1; }
  trust_guards "$(sum_of "$sums")" || return 1
  echo "installed main at $(git -C "$copy/main" rev-parse --short HEAD)"
}
# Nothing waits for your approval and nothing runs.
update_ready() {
  local changed runs
  changed="$(guard_changes | tr '\n' ' ')"; runs="$(ids_where '.status=="running"' | tr '\n' ' ')"
  [ -z "$changed" ] || { echo "changed since you last approved: ${changed% }. First: blockodile herdr guards" >&2; return 1; }
  [ -z "$runs" ] || { echo "still running: ${runs% }. Update when it ends" >&2; return 1; }
}
# $1 of the copy's Makefile, with none of your environment and no terminal (in one, an install asks).
update_make() {
  env -i HOME="$HOME" PATH="$path" LANG="${LANG:-en_US.UTF-8}" TMPDIR="${TMPDIR:-/tmp}" \
    make -C "$copy/main" "$1" </dev/null >"$STATE/update.log" 2>&1
}
