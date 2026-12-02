#!/usr/bin/env bash
# One worktree per ticket.
#
#   scripts/worktree.sh new <name> <branch> [base]   make worktree name=<slug> branch=<type>/<slug> [base=origin/<branch>]
#   scripts/worktree.sh setup                         make worktree-setup (inside a worktree made any other way)
#
# `new` creates worktrees/<number>--<name> in the main checkout (gitignored) on <branch>: the
# local branch if it exists, else one tracking origin/<branch>, else a new one from [base]
# (default origin/main, or local main with no remote). <number> is the branch's PR if it has
# one, else the next free GitHub issue/PR number (one past the highest worktree folder if that
# is higher). A stacked base is recorded (branch.<branch>.updateBase) for `make update`.
#
# `setup` runs `pnpm install`: without its own node_modules a worktree resolves the main
# checkout's and tests run against main's deps.
set -euo pipefail

main_checkout() {
  (cd "$(git rev-parse --path-format=absolute --git-common-dir)/.." && pwd)
}

has_remote() {
  git -C "$1" remote get-url origin >/dev/null 2>&1
}

pr_number() {
  local main=$1 branch=$2 own highest reserved
  own=$(gh pr list --head "$branch" --state all --limit 1 --json number --jq '.[0].number // empty' 2>/dev/null || true)
  if [[ -n $own ]]; then
    echo "$own"
    return
  fi
  highest=$(gh api 'repos/{owner}/{repo}/issues?state=all&per_page=1&sort=created&direction=desc' \
    --jq '.[0].number // 0' 2>/dev/null || echo 0)
  reserved=$(find "$main/worktrees" -mindepth 1 -maxdepth 1 -type d -name '*--*' 2>/dev/null |
    sed -nE 's#.*/([0-9]+)--[^/]*$#\1#p' | sort -n | tail -1)
  echo $(($(printf '%s\n' "${highest:-0}" "${reserved:-0}" | sort -n | tail -1) + 1))
}

new() {
  local name=${1:?usage: worktree.sh new <name> <branch> [base]}
  local branch=${2:?usage: worktree.sh new <name> <branch> [base]}
  local main base target stacked
  main=$(main_checkout)
  if has_remote "$main"; then
    git -C "$main" fetch -q origin
    base=${3:-origin/main}
  else
    base=${3:-main}
  fi
  target="$main/worktrees/$(pr_number "$main" "$branch")--$name"
  stacked=${base#origin/}
  if git -C "$main" show-ref -q --verify "refs/heads/$branch"; then
    git -C "$main" worktree add -q "$target" "$branch"
  elif git -C "$main" show-ref -q --verify "refs/remotes/origin/$branch"; then
    git -C "$main" worktree add -q --track -b "$branch" "$target" "origin/$branch"
  else
    git -C "$main" worktree add -q -b "$branch" "$target" "$base"
    [[ $stacked == main ]] || git -C "$main" config "branch.$branch.updateBase" "$stacked"
  fi
  echo "Worktree $target on $branch"
  cd "$target"
  setup
}

setup() {
  pnpm install --silent
  echo "Ready: $(git rev-parse --show-toplevel)"
}

case ${1:-} in
  new) shift; new "$@" ;;
  setup) setup ;;
  *) echo "usage: $0 new <name> <branch> [base] | $0 setup" >&2; exit 2 ;;
esac
