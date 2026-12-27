#!/usr/bin/env bash
set -eu
root="$(cd "$(dirname "$0")/.." && pwd -P)"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
export HOME="$t" AUTOPILOT_STATE="$t/state" AUTOPILOT_CONFIG="$t/config.env" BLOCKODILE_SETTINGS="$t/settings"
export FAKE_HERDR="$t/herdr" FAKE_LOG="$t/log" PATH="$root/test/fakes:$PATH" BLOCKODILE_BIN="$t/a cli"
mkdir "$FAKE_HERDR"
touch "$FAKE_HERDR/up" "$BLOCKODILE_BIN"; chmod +x "$BLOCKODILE_BIN"
engine() { "$BASH" "$root/autopilot.sh" console </dev/null; }
if BLOCKODILE_RUN=worker engine; then exit 1; fi
engine
grep -q 'workspace create --label Blockodile' "$FAKE_LOG"
[ "$(grep -c 'pane run' "$FAKE_LOG")" = 3 ]
grep -Fq "AUTOPILOT_CONFIG=$AUTOPILOT_CONFIG AUTOPILOT_STATE=$AUTOPILOT_STATE BLOCKODILE_SETTINGS=$BLOCKODILE_SETTINGS" "$FAKE_LOG"
for page in Board Queue Reviews; do grep -Fq "herdr view $page" "$FAKE_LOG"; done
grep -q 'tab focus w2:t1' "$FAKE_LOG"
printf '%s\n' '{"result":{"snapshot":{"workspaces":[{"workspace_id":"w2","label":"Blockodile"}],"tabs":[{"workspace_id":"w2","tab_id":"w2:t1","label":"Board"},{"workspace_id":"w2","tab_id":"w2:t2","label":"Queue"},{"workspace_id":"w2","tab_id":"w2:t3","label":"Reviews"}]}}}' > "$FAKE_HERDR/console"
: > "$FAKE_LOG"; engine
! grep -Eq 'pane run|workspace create|tab create' "$FAKE_LOG" || exit 1
jq 'del(.result.snapshot.tabs[1])' "$FAKE_HERDR/console" > "$t/new"; mv "$t/new" "$FAKE_HERDR/console"
engine
[ "$(grep -c 'pane run' "$FAKE_LOG")" = 1 ]
grep -q 'herdr view Queue' "$FAKE_LOG"
: > "$FAKE_LOG"
BLOCKODILE_SETTINGS="$t/other settings" engine
grep -q 'workspace create --label Blockodile' "$FAKE_LOG"
grep -Fq "BLOCKODILE_SETTINGS=$t/other\\ settings" "$FAKE_LOG"
mkdir -p "$AUTOPILOT_STATE/findings"
report() { "$BASH" "$root/autopilot.sh" report "$1"; }
echo '{"url":"https://github.com/acme-web/api/pull/8"}' > "$AUTOPILOT_STATE/findings/acme-web-api-8.json"
report acme-web/api#8 >/dev/null
if report acme/web-api#8 2>/dev/null; then exit 1; fi
echo '{"url":"https://github.com/acme/web-api/pull/8"}' > "$AUTOPILOT_STATE/findings/acme+web-api-8.json"
report acme/web-api#8 >/dev/null
if report acme-web/api#9 2>/dev/null; then exit 1; fi
echo '{"url":"https://github.com/acme-web/api/pull/8"}' > "$AUTOPILOT_STATE/findings/acme+web-api-8.json"
if report acme/web-api#8 2>/dev/null; then exit 1; fi
# The helper re-enters the installed engine to check owner, allowlist and guards.
mkdir -p "$t/lib/agent" "$t/bin"
cp "$root/autopilot.sh" "$t/lib/agent/"
cp -R "$root/hooks" "$root/prompts" "$root/providers" "$t/lib/agent/"
touch "$t/lib/blockodile.mjs" "$t/lib/terminal-pr" "$t/bin/blockodile"
chmod +x "$t/lib/terminal-pr" "$t/bin/blockodile"
export BLOCKODILE_BIN="$t/bin/blockodile"
printf 'CODE_HOST=github\nREPOS=acme/web\nWORKSPACE="%s/work"\n' "$t" > "$AUTOPILOT_CONFIG"
installed() { "$BASH" "$t/lib/agent/autopilot.sh" "$@"; }
installed trust-guards
trap 'chflags nouchg "$AUTOPILOT_STATE/guards.sha256" 2>/dev/null || true; rm -rf "$t"' EXIT
installed terminal-context qa acme/web#7 | jq -e --arg d "$t/work/web" --arg s "$AUTOPILOT_STATE" '.state==$s and .dir==$d'
if BLOCKODILE_RUN=test installed terminal-context qa acme/web#7; then exit 1; fi
if installed terminal-context qa other/web#7; then exit 1; fi
# A local workflow must be approved and QA and merge must see the same checks.
echo '{"autopilot":{"localWorkflows":{"acme/web":{"provider":"codex","qa":{"checks":[{"name":"local","run":"true","required":true}]}}}}}' > "$BLOCKODILE_SETTINGS"
if installed terminal-context qa acme/web#7; then exit 1; fi
installed trust-guards
for action in qa merge; do
  installed terminal-context "$action" acme/web#7 | jq -e '.qa.checks[0].name=="local" and .qa.checks[0].required'
done
# What the project may require (#61): this PR's own reviews and the project's Wiki folder. Reading it asks nothing.
echo 'WIKI_DIR_BY_REPO="acme/web=docs/vault"' >> "$AUTOPILOT_CONFIG"; installed trust-guards
echo '{"url":"https://github.com/acme/web/pull/9"}' > "$AUTOPILOT_STATE/findings/acme-web-9.json"
installed terminal-context checks acme/web#9 | jq -e '.review.head==""'
installed terminal-context checks acme/web#7 | jq -e '.review=={head:"",open:0,file:"",runs:[]} and .wiki=="docs/vault"'
echo '{"url":"https://github.com/acme/web/pull/7","head":"abc","findings":[{"state":"open"},{"state":"fixed"}]}' > "$AUTOPILOT_STATE/findings/acme-web-7.json"
mkdir -p "$AUTOPILOT_STATE/items"
echo '{"id":"findings-acme-web-7","kind":"findings","repo":"acme/web","number":7,"sha":"def","baseSha":"b1","status":"failed","note":"Codex is signed out"}' > "$AUTOPILOT_STATE/items/findings-acme-web-7.json"
echo '{"id":"fix-acme-web-7","kind":"fix","repo":"acme/web","number":7,"sha":"def","status":"done"}' > "$AUTOPILOT_STATE/items/fix-acme-web-7.json"
echo '{"id":"findings-acme-web-8","kind":"findings","repo":"acme/web","number":8,"sha":"def","status":"done"}' > "$AUTOPILOT_STATE/items/findings-acme-web-8.json"
installed terminal-context merge acme/web#7 | jq -e '.review.head=="abc" and .review.open==1 and (.review.file|endswith("/findings/acme-web-7.json")) and .review.runs==[{sha:"def",base:"b1",status:"failed",note:"Codex is signed out"}]'
echo '{"id":"ticket","kind":"ticket","prs":["https://github.com/acme/web/pull/7"]}' > "$AUTOPILOT_STATE/items/ticket.json"
installed terminal-context merge acme/web#7 | jq -e '.review.screen=={head:"",state:""}'
installed terminal-context checks acme/web#8 | jq -e '.review.screen==null'
echo changed >> "$t/lib/terminal-pr"
if installed terminal-context qa acme/web#7; then exit 1; fi
