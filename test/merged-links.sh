#!/usr/bin/env bash
# A PR can close several issues without naming any of them in its title.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'chflags -R nouchg "$tmp" 2>/dev/null || :; rm -rf "$tmp"' EXIT
export PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$tmp/calls" AUTOPILOT_STATE="$tmp/state"
export AUTOPILOT_CONFIG="$tmp/config" BLOCKODILE_SETTINGS="$tmp/settings" BLOCKODILE_BIN="$PWD/test/fakes/blockodile"
export FAKE_PROJECT_ITEMS="$tmp/cards" FAKE_GH_MERGED="$tmp/merged" FAKE_GH_MINE="$tmp/open"
mkdir -p "$tmp/state" "$tmp/ws"
touch "$tmp/state/PAUSED"
printf 'CODE_HOST=github\nREPOS=acme/web\nTICKETS=github\nGITHUB_PROJECT=acme/3\nWORKSPACE="%s/ws"\n' "$tmp" > "$tmp/config"
./autopilot.sh trust-guards
jq '(.items[].status)="In Review"' test/fixtures/gh-project-items.json > "$tmp/cards"
jq '[.[0] | .title="Restore the window" | .closingIssuesReferences.nodes=[
  {number:4,state:"CLOSED",repository:.repository}, {number:5,state:"CLOSED",repository:.repository},
  {number:6,state:"OPEN",repository:.repository}, {number:7,state:"CLOSED",repository:{nameWithOwner:"other/app"}}]]' test/fixtures/gh-merged.json > "$tmp/merged"
jq '.data.search.nodes |= [.[0] | .repository.nameWithOwner="acme/web" | .title="Follow-up" |
  .closingIssuesReferences.nodes=[{number:5,repository:.repository}]]' test/fixtures/gh-mine.json > "$tmp/open"
refresh() { : > "$FAKE_LOG"; ./autopilot.sh refresh >/dev/null; }
refresh
grep -q 'item-edit --id PVTI_1 ' "$FAKE_LOG"
! grep -q 'item-edit --id PVTI_2 ' "$FAKE_LOG" || exit 1
! grep -q 'item-edit --id PVTI_3 ' "$FAKE_LOG" || exit 1
echo '{"data":{"viewer":{"login":"me"},"search":{"nodes":[]}}}' > "$tmp/open"
refresh
grep -q 'item-edit --id PVTI_2 ' "$FAKE_LOG"
! grep -q 'item-edit --id PVTI_1 ' "$FAKE_LOG" || exit 1
! grep -q 'other/app' "$tmp/state/merged-done" || exit 1
