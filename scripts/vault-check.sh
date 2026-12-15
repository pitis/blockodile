#!/usr/bin/env bash
# Claude Code's Stop hook (.claude/settings.json): once per branch, blocks stopping when the
# branch changed code but not .blockodile/wiki/. Exit 0 lets Claude stop; exit 2 + stderr blocks it.
set -euo pipefail
cd "$(git rev-parse --show-toplevel)"

branch=$(git symbolic-ref --short -q HEAD || true)
[[ -n $branch && $branch != main ]] || exit 0

marker="$(git rev-parse --git-dir)/vault-reminded-${branch//\//-}"
[[ ! -e $marker ]] || exit 0

if git rev-parse -q --verify origin/main >/dev/null; then base=origin/main; else base=main; fi
changed=$({
  git diff --name-only "$base...HEAD" 2>/dev/null || true
  git status --porcelain --untracked-files=all | cut -c4-
} | sort -u)

code=$(grep -E '^(apps|packages)/' <<<"$changed" |
  grep -vE '\.(spec|int-spec|test)\.ts$|/generated/' || true)
[[ -n $code ]] || exit 0
grep -q '^[.]blockodile/wiki/' <<<"$changed" && exit 0

touch "$marker"
echo "This branch changes code but not .blockodile/wiki/. Update the vault on this branch (feature page or dated note, index.md link, log.md line) or state in one line why no update is needed." >&2
exit 2
