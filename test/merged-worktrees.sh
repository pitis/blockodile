#!/usr/bin/env bash
# Real clones, fake PRs. Exercise the engine’s ended command.
set -euo pipefail
cd "$(dirname "$0")/.."
tmp="$(mktemp -d)"
trap 'chflags -R nouchg "$tmp" 2>/dev/null || :; rm -rf "$tmp"' EXIT
export PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$tmp/calls" AUTOPILOT_STATE="$tmp/state"
export AUTOPILOT_CONFIG="$tmp/config" BLOCKODILE_SETTINGS="$tmp/settings"
unset BLOCKODILE_RUN
mkdir -p "$tmp/acme" "$tmp/ws" "$tmp/state/items"
printf 'CODE_HOST=github\nWORKSPACE="%s/ws"\n' "$tmp" > "$tmp/config"
./autopilot.sh trust-guards
git init -q --bare -b main "$tmp/acme/web.git"
clone="$tmp/ws/web"
git clone -q "$tmp/acme/web.git" "$clone" 2>/dev/null
git -C "$clone" config user.name test
git -C "$clone" config user.email test@example.invalid
git -C "$clone" config status.showUntrackedFiles no
echo .env > "$clone/.gitignore"
git -C "$clone" add .gitignore
git -C "$clone" commit -qm base
git -C "$clone" push -q origin main
FAKE_GH_HEAD="$(git -C "$clone" rev-parse HEAD)"
export FAKE_GH_HEAD FAKE_GH_BRANCH=autopilot/test
tree="$clone/.blockodile/worktrees/T-1-web"
git -C "$clone" worktree add -q -b "$FAKE_GH_BRANCH" "$tree" HEAD
item="$tmp/state/items/T-1.json"
echo '{"kind":"ticket","id":"T-1","repo":"acme/web","status":"done","prs":["https://github.com/acme/web/pull/9"]}' > "$item"
kept() { ./autopilot.sh ended; test -d "$tree"; }
FAKE_GH_STATE=OPEN kept
FAKE_GH_STATE=CLOSED kept
jq 'del(.prEnded)' "$item" > "$tmp/new" && mv "$tmp/new" "$item"
export FAKE_GH_STATE=MERGED
# Existing installations without a per-project choice now preview only.
kept
preview() { ./autopilot.sh cleanup acme/web; }
git -C "$tree" switch -q --orphan autopilot/unborn
preview | jq -e 'any(.trees[]; .id=="T-1" and .token==null and (.why|contains("HEAD")))'
git -C "$tree" switch -q "$FAKE_GH_BRANCH"
token="$(preview | jq -er '.trees[] | select(.id=="T-1" and .why==null) | .token')"
test -d "$tree"
FAKE_GH_FAIL=headRefName preview | jq -e '.trees[0].why | contains("verify")'
if BLOCKODILE_RUN=other ./autopilot.sh cleanup acme/web "$token"; then exit 1; fi
echo local > "$tree/untracked"
preview | jq -e '.trees[0].why|contains("uncommitted")'
if ./autopilot.sh cleanup acme/web "$token"; then exit 1; fi
echo '{"autopilot":{"localWorkflows":{"acme/web":{"cleanupMerged":true}}}}' > "$tmp/settings"
./autopilot.sh trust-guards
kept
jq -e '.prEnded=="merged"' "$item" >/dev/null
git -C "$tree" add untracked
kept
git -C "$tree" restore --staged untracked
mv "$tree/untracked" "$tree/.env"
kept
rm "$tree/.env"
echo edit >> "$tree/.gitignore"
kept
git -C "$tree" restore .gitignore
gitdir="$(git -C "$tree" rev-parse --absolute-git-dir)"
mkdir "$gitdir/rebase-merge"
kept
rmdir "$gitdir/rebase-merge"
git -C "$tree" commit -q --allow-empty -m 'pushed after merge'
git -C "$tree" push -q origin "$FAKE_GH_BRANCH"
kept
: > "$FAKE_LOG"
kept
if grep -q headRefName "$FAKE_LOG"; then echo "Repeated host lookup after ancestry failed"; exit 1; fi
grep -q 'T-1: kept .*after merge' "$tmp/state/autopilot.log"

git -C "$tree" switch -q -c autopilot/replacement "$FAKE_GH_HEAD"
export FAKE_GH_BRANCH=autopilot/replacement
AUTOPILOT_NOW=10000 FAKE_GH_BRANCH=another kept
AUTOPILOT_NOW=20000 FAKE_GH_HEAD=0000000000000000000000000000000000000000 kept
AUTOPILOT_NOW=30000 FAKE_GH_FORK=true kept
AUTOPILOT_NOW=40000 FAKE_GH_FAIL=headRefName kept
grep -q "fake gh: failing" "$tmp/state/autopilot.log"
BLOCKODILE_RUN=T-2 kept
jq --argjson pid "$$" '.pid=$pid' "$item" > "$tmp/new" && mv "$tmp/new" "$item"
preview | jq -e '.trees[0].why|contains("took over")'
kept
jq 'del(.pid)' "$item" > "$tmp/new" && mv "$tmp/new" "$item"
echo '{"kind":"ticket","id":"old","repo":"acme/web","status":"failed","note":"worker died"}' > "$tmp/state/items/old.json"
preview | jq -e '.sessions[0].id=="old"'
echo '{"kind":"ticket","id":"lost","key":"T-3","status":"failed","note":"worker died","pid":99999999,"prs":["https://github.com/acme/api/pull/12","https://github.com/acme/web/pull/11"]}' > "$tmp/state/items/lost.json"
./autopilot.sh json >/dev/null
jq -e '.abandoned and .pid==null' "$tmp/state/items/lost.json"
preview | jq -e 'any(.sessions[]; .id=="lost" and .why=="Takeover disconnected")'
./autopilot.sh cleanup acme/api | jq -e '.sessions[0].id=="lost"'
./autopilot.sh cleanup acme/other | jq -e '.sessions==[]'
echo '{"kind":"fix","id":"fix","repo":"acme/web","branch":"autopilot/replacement","status":"running"}' > "$tmp/state/items/fix.json"
kept
rm "$tmp/state/items/fix.json"
mkdir "$tmp/state/disk.lock"
echo $$ > "$tmp/state/disk.lock/pid"
kept
rm -r "$tmp/state/disk.lock"

# A Git lock refuses removal. Do not query the host every minute while it stays locked.
git -C "$clone" worktree lock "$tree"
preview | jq -e '.trees[0] | .token==null and (.why|contains("locked"))'
AUTOPILOT_NOW=50000 kept
grep -q 'git kept' "$tmp/state/autopilot.log"
: > "$FAKE_LOG"
AUTOPILOT_NOW=50060 kept
if grep -q headRefName "$FAKE_LOG"; then echo "Repeated host lookup after git kept the tree"; exit 1; fi
git -C "$clone" worktree unlock "$tree"

# Simulate a user editing while the host is returning the PR head.
mkdir "$tmp/bin"
cat > "$tmp/bin/gh" <<'SH'
#!/usr/bin/env bash
if [[ "$*" == *headRefName* ]]; then echo late > "$EDIT_TREE/late"; fi
exec "$FAKE_HOST" "$@"
SH
chmod +x "$tmp/bin/gh"
PATH="$tmp/bin:$PATH" EDIT_TREE="$tree" FAKE_HOST="$PWD/test/fakes/gh" kept
grep -qx late "$tree/late"
rm "$tree/late"
# Keep the failure in Queue while retiring its independently verified clean worktree.
jq '.status="failed" | .note="Build failed"' "$item" > "$tmp/new" && mv "$tmp/new" "$item"
./autopilot.sh ended
test ! -e "$tree"
jq -e '.status=="failed" and .note=="Build failed"' "$item" >/dev/null
git -C "$clone" show-ref --verify --quiet "refs/heads/$FAKE_GH_BRANCH"

# A detached Codex ticket must match the recorded tree and published commit.
tree="$tmp/ws/.worktrees/T-1-web.abc"
git -C "$clone" worktree add -q --detach "$tree" HEAD
kept
jq --arg tree "$tree" --arg sha "$FAKE_GH_HEAD" '.worktree=$tree | .checkedHead=$sha' "$item" > "$tmp/new" && mv "$tmp/new" "$item"
git -C "$tree" commit -q --allow-empty -m extra
kept
git -C "$tree" switch -q --detach "$FAKE_GH_HEAD"
./autopilot.sh ended
test ! -e "$tree"


# A squash commit has a different SHA. Check each repository against its own PR.
(
  export FAKE_GH_BRANCH=autopilot/squash
  web="$tmp/ws/.worktrees/T-2-web"
  api="$tmp/ws/.worktrees/T-2-api"
  git -C "$clone" worktree add -q -b "$FAKE_GH_BRANCH" "$web" main
  echo change > "$web/src"
  git -C "$web" add src
  git -C "$web" commit -qm change
  git -C "$web" push -q origin "$FAKE_GH_BRANCH"
  FAKE_GH_HEAD="$(git -C "$web" rev-parse HEAD)"
  git -C "$clone" switch -q -c squash-target
  git -C "$clone" merge -q --squash "$FAKE_GH_BRANCH"
  git -C "$clone" commit -qm squash
  git -C "$clone" switch -q main
  test "$(git -C "$clone" rev-parse squash-target)" != "$FAKE_GH_HEAD"
  git clone -q --bare "$clone" "$tmp/acme/api.git"
  git clone -q "$tmp/acme/api.git" "$tmp/ws/api"
  git -C "$tmp/ws/api" worktree add -q -b "$FAKE_GH_BRANCH" "$api" "origin/$FAKE_GH_BRANCH"
  echo '{"kind":"ticket","id":"T-2","status":"done","prs":["https://github.com/acme/web/pull/9","https://github.com/acme/api/pull/10"]}' > "$tmp/state/items/T-2.json"
  ./autopilot.sh ended
  test ! -e "$web"
  test -d "$api"
  export FAKE_GH_URL=https://github.com/acme/api/pull/10
  token="$(./autopilot.sh cleanup acme/api | jq -er '.trees[]|select(.id=="T-2")|.token')"
  ./autopilot.sh cleanup acme/api "$token"
  test ! -e "$api"
  if ./autopilot.sh cleanup acme/api "$token"; then exit 1; fi
  ./autopilot.sh ended
  jq -e '.prEnded=="merged"' "$tmp/state/items/T-2.json"
  for name in web api; do
    git -C "$tmp/acme/$name.git" show-ref --verify --quiet "refs/heads/$FAKE_GH_BRANCH"
  done
)

# A fix round has its own folder and may only have its input URL.
tree="$tmp/ws/.worktrees/fix-acme-web-9"
git -C "$clone" worktree add -q "$tree" "$FAKE_GH_BRANCH"
echo '{"kind":"fix","id":"fix-acme-web-9","branch":"autopilot/replacement","repo":"acme/web","status":"done","url":"https://github.com/acme/web/pull/9"}' > "$tmp/state/items/fix-acme-web-9.json"
./autopilot.sh ended
test ! -e "$tree"
# A personal folder on the exact same branch stays.
tree="$tmp/ws/.worktrees/personal"
git -C "$clone" worktree add -q "$tree" "$FAKE_GH_BRANCH"
kept

# A subgroup must match the full origin. The same leaf under another group is unrelated.
tree="$tmp/ws/.worktrees/T-1-app"
git -C "$clone" worktree add -q -b faster-build "$tree" HEAD
echo '{"autopilot":{"localWorkflows":{"group/sub/app":{"cleanupMerged":true},"ws/svc":{"cleanupMerged":true}}}}' > "$tmp/settings"
printf 'CODE_HOST=gitlab\nGITLAB_TOKEN=t\nGITLAB_URL=https://gitlab.example.com\n' >> "$tmp/config"
./autopilot.sh trust-guards
echo '{"kind":"ticket","id":"T-1","repo":"group/sub/app","status":"done","prs":["https://gitlab.example.com/group/sub/app/-/merge_requests/7"]}' > "$item"
export FAKE_MERGED_HEAD="$FAKE_GH_HEAD"
git -C "$clone" remote set-url origin git@gitlab.example.com:other/sub/app.git
kept
git -C "$clone" remote set-url origin https://gitlab.example.com/group/sub/app.git
./autopilot.sh ended
test ! -e "$tree"

# Only Bitbucket can return an abbreviated hash, and a ref with that name is not proof.
tree="$tmp/ws/.worktrees/T-1-svc"
git -C "$clone" worktree add -q -b cache-layer "$tree" HEAD
git -C "$clone" remote set-url origin git@bitbucket.org:ws/svc.git
printf 'CODE_HOST=bitbucket\nBITBUCKET_USER=u\nBITBUCKET_TOKEN=t\n' >> "$tmp/config"
./autopilot.sh trust-guards
echo '{"kind":"ticket","id":"T-1","repo":"ws/svc","status":"done","prs":["https://bitbucket.org/ws/svc/pull-requests/9"]}' > "$item"
git -C "$clone" branch deadbeef1234 HEAD
AUTOPILOT_NOW=50000 FAKE_MERGED_HEAD=deadbeef1234 kept
FAKE_MERGED_HEAD="${FAKE_GH_HEAD:0:12}" ./autopilot.sh ended
test ! -e "$tree"
