#!/usr/bin/env bash
# Runs the window against demo data that never touches a real Autopilot, Herdr session or tracker: a scratch
# copy of the demo state, a config.env that only names the session, and a private Herdr session "blockodile-demo" where the running item
# BLK-142 has its tab in the Autopilot workspace and one project's panes report a working and a blocked agent.
# The project "blockodile" is a shallow clone of this repository on a branch pushed to a local bare origin
# (the title bar's Branch and Remote, Files and Specs read it as any project); for the window only, a gh
# stand-in gives that branch an open PR whose checks passed, Claude's chat reads a demo transcript, and
# the Rules panel demo rules of this Mac's. Everything is stopped and deleted when the window quits.
# Usage: apps/desktop/demo/run.sh [--no-app]   (--no-app: set up, print the env to use, and leave it running)
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd -P)"
dir="$(mktemp -d)"
unset "${!HERDR_@}"  # set inside Herdr, they would point every call at the owner's own server
unset "${!GIT_@}"    # set inside a git hook, they would point the demo's commit and push at this repository
export AUTOPILOT_STATE="$dir/state" AUTOPILOT_CONFIG="$dir/config.env" HERDR_SESSION=blockodile-demo
export AUTOPILOT_HOME="$here/../../.."  # this repo's engine, the one trusted below, never an installed one
export BLOCKODILE_MODULES="$here/modules"  # ⌘K's Add Clock
export BLOCKODILE_DEMO=1  # Start at login refuses: every path here goes when the demo quits
# Armed before anything can fail, so a broken setup leaves no clone or session behind.
# trust-guards locks its manifest (chflags uchg), which rm can't delete.
trap 'herdr session stop "$HERDR_SESSION" >/dev/null 2>&1; herdr session delete "$HERDR_SESSION" >/dev/null 2>&1; chflags -R nouchg "$dir" 2>/dev/null; rm -rf "$dir"' EXIT
# Blockodile itself as the project: its committed files, a branch in sync with its origin, a SPEC.md, one change.
root="$(git -C "$here" rev-parse --show-toplevel)"
git clone -q --bare --depth 1 "file://$root" "$dir/origin.git"
git clone -q "$dir/origin.git" "$dir/blockodile"
demo_git() { git -C "$dir/blockodile" -c user.name=Demo -c user.email=demo@blockodile.dev "$@"; }
demo_git switch -q -c feat/decision-log-rotation
printf '# Decision log rotation\n\nPast 5 MB the hook moves the log to decisions.1.jsonl and starts a new one, keeping one\nold file. The Rules panel reads both.\n' > "$dir/blockodile/apps/cli/SPEC.md"
demo_git add apps/cli/SPEC.md
demo_git commit -q -m "The decision log rotates at 5 MB"
demo_git push -q -u origin feat/decision-log-rotation
echo "// Rotates at 5 MB, keeping one old file." >> "$dir/blockodile/apps/cli/src/decision-log.ts"
# What only the window reads: Claude's transcripts, gh, the CLI's folder (the Rules panel).
mkdir -p "$dir/claude/projects/-demo" "$dir/bin"
session=5c1f2b7e-3d4a-4f6b-9e21-7a8c0d9e1f23
cp "$here/claude-transcript.jsonl" "$dir/claude/projects/-demo/$session.jsonl"
cp "$here/gh" "$dir/bin/gh"
cp -R "$here/blockodile-home" "$dir/blockodile-home"
window_env=(CLAUDE_CONFIG_DIR="$dir/claude" PATH="$dir/bin:$PATH" BLOCKODILE_HOME="$dir/blockodile-home")
cp -R "$here/state" "$AUTOPILOT_STATE"
for f in "$AUTOPILOT_STATE"/items/*.json; do
  jq --arg d "$AUTOPILOT_STATE/" 'if .log then .log = $d + .log else . end' "$f" > "$f.new" && mv "$f.new" "$f"
done
# The window and autopilot.sh both read the session from here; a config.env is only sourced once trusted.
echo "HERDR_SESSION=$HERDR_SESSION" > "$AUTOPILOT_CONFIG"
"$here/../../../autopilot.sh" trust-guards >/dev/null

herdr session stop "$HERDR_SESSION" >/dev/null 2>&1 || true
(herdr server >/dev/null 2>&1 &)
for _ in $(seq 50); do herdr workspace list 2>/dev/null | grep -q '"result"' && break; sleep 0.1; done
pane() { jq -r "$1"; }
# BLK-142's run, as autopilot.sh opens one: a tab named after it in the Autopilot workspace. A live pid keeps it
# running: `autopilot.sh json` marks a running item whose pid is gone as failed.
run="$(herdr workspace create --cwd "$dir" --label Autopilot --no-focus)"
herdr tab rename "$(pane .result.tab.tab_id <<<"$run")" BLK-142 >/dev/null
run="$(pane .result.root_pane.pane_id <<<"$run")"
pid="$(herdr pane process-info --pane "$run" | pane .result.process_info.shell_pid)"
herdr pane run "$run" "exec $here/fake-run.sh" >/dev/null
f="$AUTOPILOT_STATE/items/BLK-142.json"
jq --argjson p "$pid" '.pid=$p' "$f" > "$f.new" && mv "$f.new" "$f"
p1="$(herdr workspace create --cwd "$dir/blockodile" --label blockodile --no-focus | pane .result.root_pane.pane_id)"
p2="$(herdr tab create --workspace "${p1%%:*}" --cwd "$dir/blockodile" --no-focus | pane .result.root_pane.pane_id)"
p3="$(herdr tab create --workspace "${p1%%:*}" --cwd "$dir/blockodile" --no-focus | pane .result.root_pane.pane_id)"
sleep 1
herdr pane run "$p1" "clear; printf '\\033[38;5;173m✻ Claude Code\\033[0m · demo\\n\\n› rotate the decision log at 5 MB\\n● Read(apps/cli/src/decision-log.ts)\\n● Bash(pnpm --filter @blockodile/cli test -- decision-log)\\n  ⎿ 12 passed\\n'" >/dev/null
herdr pane run "$p2" "clear; printf '◎ Codex · demo\\n\\n› add sorting to the orders table\\n\\033[33m• Wants to run: pnpm add @tanstack/vue-table   allow? [y/n]\\033[0m\\n'" >/dev/null
# herdr keeps a session id only from its own Claude integration's source (the chat finds the transcript by it),
# and that source alone is dropped as soon as herdr sees no claude in the pane: the demo's own source holds the
# agent, reported first. Tried on the demo session; a pane running anything (a read loop) takes neither.
herdr pane report-agent "$p1" --source blockodile-demo --agent claude --state working --message "Running the tests" >/dev/null
herdr pane report-agent "$p1" --source herdr:claude --agent claude --state working --message "Running the tests" \
  --agent-session-id "$session" >/dev/null
herdr pane report-agent "$p2" --source blockodile-demo --agent codex --state blocked --message "Wants to run: pnpm add @tanstack/vue-table" >/dev/null
: "$p3"  # a plain shell

if [ "${1:-}" = --no-app ]; then
  printf 'export AUTOPILOT_STATE=%q AUTOPILOT_CONFIG=%q HERDR_SESSION=%q BLOCKODILE_MODULES=%q BLOCKODILE_DEMO=1' \
    "$AUTOPILOT_STATE" "$AUTOPILOT_CONFIG" "$HERDR_SESSION" "$BLOCKODILE_MODULES"
  printf '\n'
  # The window's own, never the shell's (a fake gh, an empty Claude config): given to the window alone.
  printf '# then, in apps/desktop: env'
  printf ' %q' "${window_env[@]}"
  printf ' cargo run --release\n'
  trap - EXIT
  exit 0
fi
# The Makefile's shared target dir, so the demo reuses the build `make desktop` made.
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/blockodile/desktop-target}"
cd "$here/.." && env "${window_env[@]}" cargo run --release --quiet
