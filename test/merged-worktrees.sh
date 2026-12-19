#!/usr/bin/env bash
# Real clones, fake PRs. Exercise the same ended command the desktop runs.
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
echo local > "$tree/untracked"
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
git -C "$tree" switch -q -c autopilot/replacement "$FAKE_GH_HEAD"
export FAKE_GH_BRANCH=autopilot/replacement
FAKE_GH_BRANCH=another kept
FAKE_GH_HEAD=0000000000000000000000000000000000000000 kept
FAKE_GH_FORK=true kept
FAKE_GH_FAIL=headRefName kept
BLOCKODILE_RUN=T-2 kept
echo '{"kind":"fix","id":"fix","repo":"acme/web","branch":"autopilot/replacement","status":"running"}' > "$tmp/state/items/fix.json"
kept
rm "$tmp/state/items/fix.json"
mkdir "$tmp/state/disk.lock"
echo $$ > "$tmp/state/disk.lock/pid"
kept
rm -r "$tmp/state/disk.lock"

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
./autopilot.sh ended
test ! -e "$tree"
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


# A fix round has its own folder and may only have its input URL.
tree="$tmp/ws/.worktrees/fix-acme-web-9"
git -C "$clone" worktree add -q "$tree" "$FAKE_GH_BRANCH"
echo '{"kind":"fix","id":"fix-acme-web-9","repo":"acme/web","status":"done","url":"https://github.com/acme/web/pull/9"}' > "$tmp/state/items/fix-acme-web-9.json"
./autopilot.sh ended
test ! -e "$tree"
# A personal folder on the exact same branch stays.
tree="$tmp/ws/.worktrees/personal"
git -C "$clone" worktree add -q "$tree" "$FAKE_GH_BRANCH"
kept
