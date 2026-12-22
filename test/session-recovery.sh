#!/usr/bin/env bash
# Restart the engine between each command. A fake Herdr records every attempted launch.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
sleep 90 & live=$!
trap 'kill "$live" 2>/dev/null || :; chflags -R nouchg "$tmp" 2>/dev/null || :; rm -rf "$tmp"' EXIT
export PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$tmp/calls" AUTOPILOT_STATE="$tmp/state"
export AUTOPILOT_CONFIG="$tmp/config" BLOCKODILE_SETTINGS="$tmp/settings" BLOCKODILE_BIN="$PWD/test/fakes/blockodile"
export FAKE_HERDR="$tmp/herdr" AUTOPILOT_IN_HERDR=1 FAKE_BASE_SHA=base12
unset BLOCKODILE_RUN
items="$tmp/state/items"
tree="$tmp/ws/.worktrees/build-web.abc"
mkdir -p "$items" "$FAKE_HERDR" "$tree"
touch "$FAKE_HERDR/up" "$tmp/state/PAUSED"
printf 'CODE_HOST=github\nREPOS=acme/web\nWORKSPACE="%s/ws"\n' "$tmp" > "$tmp/config"
A="$PWD/autopilot.sh"
"$A" trust-guards
git init -q "$tree"
git -C "$tree" remote add origin https://github.com/acme/web.git
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qm base --allow-empty
echo keep > "$tree/edited"
echo 'w1:t5 live' > "$FAKE_HERDR/tabs"
echo '{"kind":"ticket","id":"waiting","status":"queued","manual":true}' > "$items/waiting.json"
echo '{"kind":"ticket","id":"approval","status":"flagged","note":"Needs approval","stage":"Screen"}' > "$items/approval.json"
jq -n --argjson pid "$live" '{kind:"ticket",id:"live",status:"running",pid:$pid}' > "$items/live.json"
jq '.id="reused" | .pidStart={pid:.pid,at:"old process"}' "$items/live.json" > "$items/reused.json"
jq '.id="new" | .pidStart={pid:99999999,at:"earlier attempt"}' "$items/live.json" > "$items/new.json"
jq -n --arg w "$tree" '{id:"build",kind:"ticket",repo:"acme/web",status:"running",pid:99999999,provider:"codex",worktree:$w,stage:"Implementation",log:"saved.jsonl"}' > "$items/build.json"
review='{"id":"read","kind":"findings","status":"running","pid":99999999,"repo":"acme/web","number":21,"sha":"sha12","baseSha":"base12","reviewResume":{"key":"old"},"reviewProgress":{"stages":[{"name":"Codex"}]}}'
echo "$review" > "$items/read.json"
jq '.id="fix" | .kind="fix" | .provider="claude" | .session="1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d" | del(.reviewProgress,.reviewResume)' <<<"$review" > "$items/fix.json"
jq '.id="post" | .kind="review" | .reviewSubmission=["sha12","base12"]' <<<"$review" > "$items/post.json"
: > "$FAKE_LOG"
"$A" reconcile
cp -R "$items" "$tmp/first"
"$A" reconcile
diff -r "$tmp/first" "$items"
jq -e '.status=="flagged" and .note=="Needs approval"' "$items/approval.json"
jq -e '.status=="running" and .attachedTab=="w1:t5"' "$items/live.json"
jq -e '.status=="failed" and .pid==null' "$items/reused.json"
kill -0 "$live"
jq -e '.status=="running"' "$items/new.json"
jq -e '.status=="failed" and .stage=="Implementation" and .log=="saved.jsonl" and .recovery.action=="inspect" and (.recovery.reason|contains("local edits"))' "$items/build.json"
jq -e '.recovery.action=="resume"' "$items/fix.json"
jq -e '.recovery.action=="inspect"' "$items/post.json"
jq -e '.recovery.action=="retry" and .reviewResume.key=="old"' "$items/read.json"
! grep -Eq 'pane run|tab close|tab create|--method POST| -f body=' "$FAKE_LOG" || exit 1
"$A" focus live --attach-info | jq -e '.session!=null'
token="$(jq -r .recovery.token "$items/read.json")"
if FAKE_GH_HEAD=sha99 "$A" recover read "$token"; then exit 1; fi
FAKE_GH_HEAD=sha99 "$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/read.json"
"$A" reconcile
! grep -q 'pane run' "$FAKE_LOG" || exit 1
echo 'w1:t8 read' >> "$FAKE_HERDR/tabs"
if "$A" recover read "$token"; then exit 1; fi
! grep -Eq 'pane run|tab close' "$FAKE_LOG" || exit 1
echo 'w1:t5 live' > "$FAKE_HERDR/tabs"
"$A" recover read "$token"
if "$A" recover read "$token"; then exit 1; fi
[ "$(grep -c 'pane run' "$FAKE_LOG")" = 1 ]
grep -q '_work read --linger' "$FAKE_LOG"
jq -e '.status=="queued"' "$items/waiting.json"
[ "$(cat "$tree/edited")" = keep ]
resume="$(jq -r .recovery.token "$items/fix.json")"
"$A" recover fix "$resume"
grep -q '_resume fix' "$FAKE_LOG"
! grep -Eq '_work (fix|waiting|approval)' "$FAKE_LOG" || exit 1
echo 'Session recovery passed'
