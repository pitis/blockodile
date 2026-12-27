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

# A sync that only brought the base in keeps the review its PR had. Real Git, so its own merge decides.
unset -f git
export GIT_CONFIG_GLOBAL=/dev/null GIT_AUTHOR_NAME=t GIT_AUTHOR_EMAIL=t@t GIT_COMMITTER_NAME=t GIT_COMMITTER_EMAIL=t@t
web="$scratch/web"; log=.blockodile/wiki/log.md; f="$(findings_file acme/web 9)"
repo_base() { echo "$web"; }
valid_checkout() { :; }
screen_qa_ran="$scratch/screen"
screen_hook() { echo "$*" >> "$screen_qa_ran"; }
save() { git -C "$web" add -A && git -C "$web" commit -qm "$1"; }
mkdir -p "$web/.blockodile/wiki" && git init -q -b main "$web"
printf '1\n2\n3\n' > "$web/code"; echo start > "$web/$log"; save start
git -C "$web" checkout -q -b pr; echo pr >> "$web/$log"; echo pr > "$web/pr"; save pr
old="$(git -C "$web" rev-parse HEAD)"
git -C "$web" checkout -q main; echo main >> "$web/$log"; echo main > "$web/main"; save main
git -C "$web" update-ref refs/remotes/origin/main main
# Merges main into the PR's old head, with the log keeping both entries. $1: more to do before the commit.
synced() {
  git -C "$web" checkout -q --detach "$old"
  git -C "$web" merge -q --no-commit origin/main >/dev/null 2>&1 || :
  printf 'start\nmain\npr\n' > "$web/$log"
  ${1:-:}
  save sync
  FAKE_GH_HEAD="$(git -C "$web" rev-parse HEAD)"
  put fix-acme-web-9 --arg old "$old" '.status="done" | .sha=$old | .base="main"'
  put "$review" --arg old "$old" '.status="done" | .sha=$old'
  jq -nc --arg h "${reviewed:-$old}" '{url:"https://github.com/acme/web/pull/9",head:$h,findings:[]}' > "$f"
  : > "$screen_qa_ran"
  review_synced acme/web 9
}
# GitHub's base, not the clone's origin/main, says the merged commit is the base's.
synced
[[ "$(get "$review" .status)" == queued ]]
export FAKE_GH_AHEAD=0
synced
[[ "$(get "$review" .status)" == done && "$(jq -r .head "$f")" == "$FAKE_GH_HEAD" ]]
grep -q '^screen_qa acme/web 9 ' "$screen_qa_ran"
clean="$FAKE_GH_HEAD"
# Never reviewed at its old head: the sync doesn't claim it was, and starts no review either.
reviewed=other synced
[[ "$(get "$review" .status)" == done && "$(jq -r .head "$f")" == other && ! -s "$screen_qa_ran" ]]
# Anything else in the commit is new code: reviewed.
extra() { echo extra >> "$web/pr"; }
synced extra
[[ "$(get "$review" .status)" == queued && "$(jq -r .head "$f")" == "$old" ]]
# Also when the clone's objects were rewritten to show a clean merge under that commit's name.
object() { echo "$web/.git/objects/${1:0:2}/${1:2}"; }
real="$(object "$FAKE_GH_HEAD")"
cp "$real" "$scratch/real"; cp -f "$(object "$clean")" "$real"
if only_merged acme/web 9 "$FAKE_GH_HEAD"; then echo "a forged commit passed"; exit 1; fi
cp -f "$scratch/real" "$real"
# So is a conflict in the code, however it was resolved, and a commit after the merge.
git -C "$web" checkout -q main; printf '1\nmain\n3\n' > "$web/code"; save code; git -C "$web" update-ref refs/remotes/origin/main main
git -C "$web" checkout -q --detach "$old"; printf '1\npr\n3\n' > "$web/code"; save code; old="$(git -C "$web" rev-parse HEAD)"
ours() { printf '1\npr\n3\n' > "$web/code"; }
synced ours
[[ "$(get "$review" .status)" == queued ]]
put fix-acme-web-9 --arg old "$(git -C "$web" rev-parse HEAD)" '.sha=$old'
echo later >> "$web/pr"; save later
if only_merged acme/web 9 "$(git -C "$web" rev-parse HEAD)"; then exit 1; fi
