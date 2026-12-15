#!/usr/bin/env bash
# Focused sync decisions with fake GitHub and no real worktree or dispatched runs.
set -u
cd "$(dirname "$0")/.." || exit 1
scratch="$(mktemp -d)" || exit 1
trap 'rm -rf "$scratch"' EXIT
export PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$scratch/calls" AUTOPILOT_STATE="$scratch/state"
export AUTOPILOT_CONFIG="$scratch/config" BLOCKODILE_SETTINGS="$scratch/settings"
. <(sed '$d' autopilot.sh)
HERE="$PWD" CODE_HOST=github MAX_REVIEWS=0
detach() { :; }
branch_worktree() { echo "$scratch/web"; }
git() { return "${status_rc:-0}"; }
export FAKE_GH_BEHIND=2 FAKE_GH_HEAD=new2
review=findings-acme-web-9
refuse() {
  local out
  out="$(sync_pr acme/web 9 2>&1)" && return 1
  [[ "$out" == *"$1"* && ! -e "$ITEMS/fix-acme-web-9.json" ]]
}
set -e
grep -Fq 'git merge --ff-only "$pr_head"' prompts/sync.md
grep -Fq 'require `git rev-parse HEAD` to succeed and equal `$pr_head` exactly' prompts/sync.md
FAKE_GH_DRAFT=true refuse draft
status_rc=128 refuse "couldn't read"
echo '{"id":"findings-acme-web-9","kind":"findings","repo":"acme/web","number":9,"status":"running","sha":"old1"}' > "$(item "$review")"
refuse review
# A review can still start between the sync's preflight and its push.
review_synced acme/web 9
[[ "$(get "$review" .status)" == running && "$(get "$review" .sha)" == old1 ]]
put "$review" '.status="done"'
dispatch review
[[ "$(get "$review" .status)" == queued && "$(get "$review" .sha)" == new2 ]]
review_synced acme/web 9
put "$review" '.status="done"'
dispatch review
[[ "$(get "$review" .status)" == done ]]
# A queued review reads the actual head at startup and can cover the sync itself.
put "$review" '.status="queued" | del(.sha)'
review_synced acme/web 9
put "$review" '.status="done" | .sha="new2"'
dispatch review
[[ "$(get "$review" .status)" == done && -z "$(get "$review" .syncReview)" ]]
FAKE_GH_BASE='feat/release+hotfix#2%é' sync_pr acme/web 9 || exit 1
grep -Fq 'compare/feat%2Frelease%2Bhotfix%232%25%C3%A9...new2' "$FAKE_LOG"
if provider code pr-behind acme/web 9 new2 bad..ref 2>/dev/null; then exit 1; fi
