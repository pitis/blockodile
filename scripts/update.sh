#!/usr/bin/env bash
# Brings the current branch up to date: merges origin/main (local main with no remote, or the
# stacked base recorded by `make worktree`) and syncs deps. Never a rebase: a pushed branch is
# shared state. On a conflict it changes nothing and prints the merge to run by hand.
set -euo pipefail

branch=$(git symbolic-ref --short HEAD)
stacked=$(git config "branch.$branch.updateBase" || echo main)
if git remote get-url origin >/dev/null 2>&1; then
  git fetch -q origin
  base=origin/$stacked
else
  base=$stacked
fi

[[ -z $(git status --porcelain --untracked-files=no) ]] || {
  echo "Uncommitted changes: commit them first." >&2
  exit 1
}

before=$(git rev-parse HEAD)
if ! git merge --no-edit -q "$base"; then
  git merge --abort
  echo "Merging $base conflicts; nothing was changed. Resolve it by hand: git merge $base" >&2
  exit 1
fi

if ! git diff --quiet "$before" HEAD -- pnpm-lock.yaml '*package.json'; then
  pnpm install --silent
fi
echo "$branch is up to date with $base"
