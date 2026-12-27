#!/usr/bin/env bash
# A second clean review can arrive while a different head still holds the lock.
set -eu
HERE="$(cd "$(dirname "$0")/.." && pwd -P)"
. "$HERE/hooks/screen-qa.sh"
STATE="$(mktemp -d)"
trap 'rm -rf "$STATE"' EXIT
ITEMS="$STATE/items"; WORKSPACE="$STATE/work"
mkdir "$ITEMS"
CODE_HOST=github BRANCH_PREFIX=autopilot/ JQ_REDACT=""
url=https://github.com/acme/demo/pull/5
old="$(printf '%040d' 1)"; new="$(printf '%040d' 2)"
jq -n --arg url "$url" '{id:"t",kind:"ticket",prs:[$url]}' > "$ITEMS/t.json"
report="$STATE/report"
review() { jq -n --arg h "$1" --arg u "$url" '{url:$u,head:$h,findings:[]}' > "$report"; }
review "$old"
lock() { mkdir "$1" 2>/dev/null; }
mkdir "$report.screen"
sleep() { review "$new"; rmdir "$report.screen"; }
repo_base() { echo "$STATE/project"; }
valid_checkout() { [ "$1 $2" = "$STATE/project acme/demo" ]; }
guards_hold() { :; }
provider() {
  jq -n --arg h "$new" --arg u "$url" '{url:$u,sha:$h,baseSha:$h,state:"OPEN",draft:false,fork:false,mine:true,branch:"autopilot/t"}'
}
own_pr() { managed_branch autopilot/t "$url"; }
put() {
  local record="$ITEMS/$1.json"; shift
  jq "$@" "$record" > "$record.tmp" && mv "$record.tmp" "$record"
}
python3() { [ "$3" = "$STATE/project" ] && [ "$7" = "$new" ] || return 1; echo '{"state":"passed"}'; }
screen_qa acme/demo 5 "$report"
jq -e --arg h "$new" --arg u "$url" '.screenQA[$u]=={head:$h,state:"passed"}' "$ITEMS/t.json" >/dev/null
[ ! -d "$report.screen" ]
