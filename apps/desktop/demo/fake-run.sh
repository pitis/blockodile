#!/usr/bin/env bash
# Stands in for a Claude run in the demo's Autopilot tab: prints a run's progress, then echoes what you type.
g=$'\e[32m' y=$'\e[33m' d=$'\e[2m' b=$'\e[1m' m=$'\e[38;2;143;221;170m' o=$'\e[0m'
lines=(
  "${d}autopilot BLK-142 · session 0b9c6f3e · headless Claude Code run${o}"
  "${g}\$ git worktree add worktrees/BLK-142 -b autopilot/BLK-142${o}"
  "${d}· Read src/orders/orders.service.ts${o}"
  "${b}› The orders list already pages with a cursor; the CSV export can stream the same query.${o}"
  "${y}✎ src/orders/orders.csv.ts${o}"
  "${y}✎ src/orders/orders.controller.ts${o}"
  "${g}\$ pnpm test orders${o}"
  "  ${g}✓${o} orders.csv.spec.ts (6 tests) 41ms"
  "  ${g}✓${o} orders.service.spec.ts (14 tests) 118ms"
  "  Tests  ${g}20 passed${o} (20)"
  "${b}› Tests pass. Next: make check, then push and open the PR.${o}"
)
for l in "${lines[@]}"; do printf '%s\n' "$l"; sleep 0.3; done
while IFS= read -r -e -p "${m}› ${o}" line; do printf '%s\n' "${d}(demo) you typed:${o} $line"; done
