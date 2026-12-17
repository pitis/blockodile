#!/usr/bin/env bash
set -eu
root="$(cd "$(dirname "$0")/.." && pwd -P)"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
export HOME="$t" AUTOPILOT_STATE="$t/state" AUTOPILOT_CONFIG="$t/config.env" BLOCKODILE_SETTINGS="$t/settings"
export FAKE_HERDR="$t/herdr" FAKE_LOG="$t/log" PATH="$root/test/fakes:$PATH" BLOCKODILE_BIN="$t/a cli"
mkdir "$FAKE_HERDR"
touch "$FAKE_HERDR/up" "$BLOCKODILE_BIN"; chmod +x "$BLOCKODILE_BIN"
engine() { "$BASH" "$root/autopilot.sh" console </dev/null; }
if BLOCKODILE_RUN=worker engine; then exit 1; fi
engine
grep -q 'workspace create --label Blockodile' "$FAKE_LOG"
[ "$(grep -c 'pane run' "$FAKE_LOG")" = 3 ]
for page in Board Queue Reviews; do grep -Fq "herdr view $page" "$FAKE_LOG"; done
grep -q 'tab focus w2:t1' "$FAKE_LOG"
printf '%s\n' '{"result":{"snapshot":{"workspaces":[{"workspace_id":"w2","label":"Blockodile"}],"tabs":[{"workspace_id":"w2","tab_id":"w2:t1","label":"Board"},{"workspace_id":"w2","tab_id":"w2:t2","label":"Queue"},{"workspace_id":"w2","tab_id":"w2:t3","label":"Reviews"}]}}}' > "$FAKE_HERDR/console"
: > "$FAKE_LOG"; engine
! grep -Eq 'pane run|workspace create|tab create' "$FAKE_LOG" || exit 1
jq 'del(.result.snapshot.tabs[1])' "$FAKE_HERDR/console" > "$t/new"; mv "$t/new" "$FAKE_HERDR/console"
engine
[ "$(grep -c 'pane run' "$FAKE_LOG")" = 1 ]
grep -q 'herdr view Queue' "$FAKE_LOG"
