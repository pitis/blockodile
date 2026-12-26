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
printf 'CODE_HOST=github\nTICKETS=github\nREPOS=acme/web\nWORKSPACE="%s/ws"\n' "$tmp" > "$tmp/config"
A="$PWD/autopilot.sh"
"$A" trust-guards
git init -q "$tree"
git -C "$tree" remote add origin https://github.com/acme/web.git
echo original > "$tree/edited"
git -C "$tree" add edited
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qm base --allow-empty
echo keep > "$tree/edited"
echo 'w1:t5 live' > "$FAKE_HERDR/tabs"
echo '{"kind":"ticket","id":"waiting","status":"queued","manual":true}' > "$items/waiting.json"
echo '{"kind":"ticket","id":"approval","status":"flagged","note":"Needs approval","stage":"Screen"}' > "$items/approval.json"
jq -n --argjson pid "$live" '{kind:"ticket",id:"live",status:"running",pid:$pid}' > "$items/live.json"
jq '.id="reused" | .pidStart={pid:.pid,at:"old process"}' "$items/live.json" > "$items/reused.json"
jq '.id="new" | .pidStart={pid:99999999,at:"earlier attempt"}' "$items/live.json" > "$items/new.json"
jq -n --arg w "$tree" '{id:"build",kind:"ticket",key:"acme/web#64",status:"running",pid:99999999,provider:"codex",worktree:$w,stage:"Implementation",log:"saved.jsonl"}' > "$items/build.json"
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
# The ticket sandbox (hooks/ticket-check.py) hides when a process started.
if [ -n "${CODEX_SANDBOX_NETWORK_DISABLED:-}" ]; then echo "SKIPPED IN SANDBOX: a run whose process ID was reused is stopped"
else jq -e '.status=="failed" and .pid==null' "$items/reused.json"; fi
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
# The takeover's shell disappeared without calling its exit handler.
"$A" reconcile
jq -e '.pid==null and .abandoned and .status=="failed" and .recovery.action=="resume"' "$items/fix.json"
# A replacement with the same label must never become the original worker.
echo 'w1:t7 live' > "$FAKE_HERDR/tabs"
head="$(git -C "$tree" rev-parse HEAD)"
jq --arg h "$head" '.publication={tree:.worktree,head:$h}' "$items/build.json" > "$tmp/build"
mv "$tmp/build" "$items/build.json"
"$A" reconcile
jq -r '.recovery.action' "$items/build.json"
jq -r '.attachedTab' "$items/live.json"
jq -e '.recovery.action=="inspect"' "$items/build.json"
jq -e '.attachedTab=="w1:t5" and .tabUnavailable' "$items/live.json"
if "$A" focus live; then exit 1; fi
! grep -q 'tab focus w1:t7' "$FAKE_LOG" || exit 1
# A verified patch can include expected local changes. Compare the precise patch.
digest="$(git -C "$tree" diff --no-ext-diff --no-textconv "$head" -- | shasum -a 256 | cut -d' ' -f1)"
jq --arg h "$head" --arg digest "$digest" 'del(.publication) | .verified={tree:.worktree,base:$h,digest:$digest}' "$items/build.json" > "$tmp/build"
mv "$tmp/build" "$items/build.json"
"$A" reconcile
jq -e '.recovery.action=="retry"' "$items/build.json"
token="$(jq -r .recovery.token "$items/build.json")"
echo changed > "$tree/edited"
if "$A" recover build "$token"; then exit 1; fi
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
[ "$(cat "$tree/edited")" = changed ]
# The verified patch was committed, but the worker died before the queue recorded it.
echo keep > "$tree/edited"
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qam verified
"$A" reconcile
jq -e '.recovery.action=="retry"' "$items/build.json"
echo changed > "$tree/edited"
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
# Git can be told to hide an edit. Publishing refuses that, so recovery must not offer it.
git -C "$tree" update-index --assume-unchanged edited
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
git -C "$tree" update-index --no-assume-unchanged edited
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qam unverified
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
# One commit on the right parent, but not the checked patch.
git -C "$tree" reset -q --soft "$head"
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qm other
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
# The same patch in two commits isn't the one that was checked.
echo keep > "$tree/edited"
git -C "$tree" -c user.email=test@example.com -c user.name=test commit -qam again
"$A" reconcile
jq -e '.recovery.action=="inspect"' "$items/build.json"
"$A" pause live
# The project moved from Codex to Claude: the old Codex worktree must not hide the saved session.
jq '.provider="claude" | .session="1a2b3c4d-5e6f-4a7b-8c9d-0e1f2a3b4c5d"' "$items/build.json" > "$tmp/build"
mv "$tmp/build" "$items/build.json"
"$A" reconcile
jq -e '.recovery.action=="resume"' "$items/build.json"
! grep -q "tab close w1:t7" "$FAKE_LOG" || { echo "Closed replacement tab"; exit 1; }
echo 'Session recovery passed'
