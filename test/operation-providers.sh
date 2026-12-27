#!/usr/bin/env bash
# No network, real provider resolution and guarded engine entry points.
set -euo pipefail
cd "$(dirname "$0")/.."
t="$(mktemp -d)"
trap 'chflags -R nouchg "$t" 2>/dev/null || :; rm -rf "$t"' EXIT
export FAKE_HERDR="$t/herdr" HOME="$t" PATH="$PWD/test/fakes:$PATH" FAKE_LOG="$t/calls" AUTOPILOT_STATE="$t/state"
export AUTOPILOT_CONFIG="$t/config" BLOCKODILE_SETTINGS="$t/settings" BLOCKODILE_BIN="$PWD/test/fakes/blockodile"
mkdir -p "$t/herdr" "$t/ws/web/.blockodile" "$t/state/items"
touch "$t/herdr/up" "$t/state/PAUSED"
printf 'CODE_HOST=github\nREPOS=acme/web\nTICKETS=github\nWORKSPACE="%s/ws"\n' "$t" > "$t/config"
repo="$t/ws/web"
git -C "$repo" init -q -b main
git -C "$repo" remote add origin https://github.com/acme/web.git
snapshot(){
  echo "$1" > "$repo/.blockodile/config.json"
  git -C "$repo" add .blockodile
  git -C "$repo" -c user.email=test@example.com -c user.name=test commit -qm settings
  git -C "$repo" update-ref refs/remotes/origin/main HEAD
  git -C "$repo" symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/main
}
echo 'Remember the checkout rules' > "$repo/.blockodile/instructions.md"
snapshot '{}'
./autopilot.sh trust-guards
./autopilot.sh providers acme/web | jq -e 'length==8 and all(.[]; .provider=="claude" and .available)' >/dev/null
echo '{"autopilot":{"providers":{"planning":"codex","review":"both","fixing":"codex","chat":"codex"},"runModel":"sonnet"}}' > "$BLOCKODILE_SETTINGS"
./autopilot.sh trust-guards
snapshot '{"providers":{"implementation":"codex","fixing":"claude","processes":"codex","wiki":"codex","automations":"codex"}}'
./autopilot.sh providers acme/web | jq -e '.planning.provider=="codex" and .implementation.provider=="codex" and .review.provider=="both" and .fixing.provider=="claude" and .fixing.model=="sonnet" and .wiki.provider=="claude" and (.wiki.reason|test("GitHub login")) and .fixing.reason==null and .chat.model!="sonnet"' >/dev/null
echo 'CODE_HOST=gitlab' >> "$t/config"
./autopilot.sh trust-guards
./autopilot.sh providers acme/web | jq -e '.review.provider=="claude" and .review.reason!=null' >/dev/null
echo 'CODE_HOST=github' >> "$t/config"
./autopilot.sh trust-guards
git -C "$repo" remote set-url origin https://github.com/other/web.git
if ./autopilot.sh providers acme/web 2>"$t/error"; then exit 1; fi
grep -qi 'origin mismatch' "$t/error"
git -C "$repo" remote set-url origin https://github.com/acme/web.git
git -C "$repo" update-ref -d refs/remotes/origin/main
./autopilot.sh providers acme/web | jq -e '.chat.provider=="codex" and .fixing.provider=="claude" and .fixing.reason!=null' >/dev/null
snapshot '{"providers":{"chat":"both"}}'
if ./autopilot.sh providers acme/web; then exit 1; fi
snapshot '{"providers":{"planning":"codex","processes":"codex","fixing":"claude","automations":"codex","wiki":"codex","chat":"codex"}}'
mkdir "$t/bin"
# Use a private tool path so that a developer's real CLIs cannot hide a missing one.
cp -R test/fakes "$t/fakes"
ln -s "$PWD/test/fixtures" "$t/fixtures"
mv "$t/fakes/claude" "$t/claude"
mv "$t/fakes/codex" "$t/codex"
for tool in jq bash python3 git mktemp; do ln -s "$(command -v "$tool")" "$t/bin/$tool"; done
export PATH="$t/bin:$t/fakes:/usr/bin:/bin:/usr/sbin:/sbin"
if command -v claude; then exit 1; fi
cat > "$t/bin/blockodile" <<'SH'
#!/usr/bin/env bash
if [ "$1" = status ]; then echo '{"userHook":"on"}'; exit; fi
echo "$*" >> "$HOME/hooks.log"
if grep -q rejected; then exit 2; fi
exit 0
SH
cat > "$t/bin/codex" <<'SH'
#!/usr/bin/env bash
set -eu
[ -z "${GH_TOKEN:-}" ]
if [ "$1" = sandbox ]; then
  [[ "$*" == *"permissions.operation.filesystem="* && "$*" == *"pwd"* ]] || exit 9
  if [[ "$*" == *"/linked project"* ]]; then
    [[ "$*" == *'/ws/web/.git"="read"'* && "$*" != *'/ws/web"="read"'* ]] || exit 9
  fi
  echo checked; exit
fi
if [ -n "${BLOCKODILE_LOCAL_TICKET:-}" ]; then
  if [[ "$*" == *"--model gpt-6-luna"* ]]; then echo "model: gpt-6-luna" >&2; echo "reasoning effort: low" >&2
  else echo "model: gpt-default-example" >&2; echo "reasoning effort: medium" >&2; fi
  if [[ "$*" == *"mcp_servers.blockodile.args="* ]]; then exec python3 "$HOME/codex-session.py" "$@"; fi
  while [ "$1" != -o ]; do shift; done
  input="$(cat)"
  case "$input" in
    "The text on stdin"*) echo "VERDICT: OK" ;;
    "Classify the following"*) echo '{"status":"clean"}' ;;
    *) echo "No issues" ;;
  esac > "$2"
  exit
fi
if [[ "$*" == *"operation-tool.py"* ]]; then
  python3 -c '
import json,subprocess,sys
args=json.loads(next(a.split("=",1)[1] for a in sys.argv if a.startswith("mcp_servers.blockodile.args=")))
def call(cmd):
    msg=dict(id=1,method="tools/call",params=dict(name="command",arguments=dict(command=cmd)))
    result=subprocess.check_output(["python3",*args],input=json.dumps(msg).encode())
    return json.loads(result)["result"]["content"][0]["text"].strip()
assert call("rejected") == call("git push --force") == "Denied by run policy"
assert call("pwd && git push --force") == "Denied by run policy"
assert call("pwd") == "Exit 0\nchecked"
' "$@"
fi
echo "$*" >> "$HOME/worker.log"
while [ "$1" != -o ]; do shift; done
cat > "$HOME/request"
if grep -q '^The text on stdin' "$HOME/request"; then echo 'VERDICT: OK' > "$2"; exit; fi
[ ! -f "$HOME/broken" ] || exit 1
printf 'Sample report\nAUTOPILOT: DONE test response\n' > "$2"
SH
chmod +x "$t/bin/blockodile" "$t/bin/codex"
export BLOCKODILE_BIN="$t/bin/blockodile"
./autopilot.sh trust-guards
./autopilot.sh providers acme/web | jq -e '.review.available==false and .review.missing==["claude"]' >/dev/null
(
  snapshot '{"review":{"provider":"codex"},"providers":{"implementation":"codex","fixing":"codex","wiki":"codex","automations":"codex","processes":"codex"}}'
  ./autopilot.sh providers acme/web | jq -e 'del(.fixing,.wiki) | all(.[]; .provider=="codex")'
  touch "$t/state/MENTIONS_ON"
  ./autopilot.sh doctor > "$t/doctor" || :
  grep 'MISS claude (public mentions)' "$t/doctor"
  rm "$t/state/MENTIONS_ON"
)
snapshot '{"providers":{"planning":"codex","processes":"codex","fixing":"claude","automations":"codex","wiki":"codex","chat":"codex"}}'
git -C "$repo" worktree add -q --detach "$t/linked project" HEAD
jq -n --arg folder "$t/linked project" '{kept:[{$folder}]}' > "$t/state/projects.json"
for kind in plan chat process-edit; do
  key="$(echo 'Explain the change' | ./autopilot.sh "$kind" acme/web)"
  [[ "$key" == "$kind-"* ]]
  ./autopilot.sh _work "$key" >/dev/null
  jq -e '.provider=="codex" and .status=="done" and (.session|not)' "$t/state/items/$key.json" >/dev/null
  grep -q 'Remember the checkout rules' "$t/request"
  grep -q 'Explain the change' "$t/request"
  grep -Fq "$t/linked project" "$t/request"
done
rm "$t/state/projects.json"
! grep -q 'claude cwd' "$FAKE_LOG" || exit 1
grep -q 'hook codex UserPromptSubmit' "$t/hooks.log"
grep -q 'hook codex PreToolUse' "$t/hooks.log"
mkdir -p "$t/automations/report"
echo '{"name":"Report","model":"sonnet","project":"acme/web","schedule":"0 9 * * *","state":"active"}' > "$t/automations/report/automation.json"
echo 'Report progress' > "$t/automations/report/instructions.md"
echo '{"id":"automation-report","kind":"automation","repo":"acme/web","status":"queued","automation":"report","by":"you"}' > "$t/state/items/automation-report.json"
./autopilot.sh _work automation-report
if grep -q -- '--model sonnet' "$t/worker.log"; then exit 1; fi
grep -q 'Sample report' "$(jq -er '.report' "$t/state/items/automation-report.json")"
echo '{"id":"wiki","kind":"wiki","repo":"acme/web","status":"queued"}' > "$t/state/items/wiki.json"
./autopilot.sh _work wiki
jq -e '.provider=="claude" and .status=="failed" and (.note|startswith("Missing claude") and contains("no GitHub login"))' "$t/state/items/wiki.json"
touch "$t/broken"
./autopilot.sh _work "$key" >/dev/null
jq -e '.status=="failed"' "$t/state/items/$key.json" >/dev/null
! grep -q 'claude cwd' "$FAKE_LOG" || exit 1
# One mixed ticket. The owner takes the verified local edit to PR 21.
cp test/codex-session.py "$t/"
echo ok > "$t/mode"
echo 'const search = false;' > "$repo/search.ts"
git -C "$repo" add search.ts
snapshot '{"providers":{"implementation":"codex","fixing":"claude"},"wiki":{"enabled":false}}'
git -C "$repo" remote set-url origin "$t/acme/web"
mkdir "$t/acme"; ln -s "$repo" "$t/acme/web"
echo '{"kind":"ticket","id":"search","key":"acme/web#5","repo":"acme/web","status":"queued","title":"Search"}' > "$t/state/items/search.json"
./autopilot.sh _work search
jq -e '.provider=="codex" and .status=="handoff"' "$t/state/items/search.json" || { jq '{status,note}' "$t/state/items/search.json"; exit 1; }
grep -q 'const search = true' "$(jq -r .worktree "$t/state/items/search.json")/search.ts"
# Codex out of quota with local edits: they stay in the worktree, and a switch to Claude is offered (#65).
mv "$t/bin/codex" "$t/bin/ticket-codex"
cat > "$t/bin/codex" <<'SH'
#!/usr/bin/env bash
if [[ "$*" == *"mcp_servers.blockodile.args="* ]]; then
  echo 'const half = true;' > search.ts
  printf 'model: gpt-default-example\nreasoning effort: medium\nuser\nERROR: You hit your usage limit. Try again later.\n' >&2
  exit 1
fi
exec "$HOME/bin/ticket-codex" "$@"
SH
chmod +x "$t/bin/codex"
mv "$t/claude" "$t/bin/claude"
echo '{"kind":"ticket","id":"spent","key":"acme/web#6","repo":"acme/web","status":"queued","title":"Search"}' > "$t/state/items/spent.json"
./autopilot.sh _work spent
jq -e '.status=="failed" and .failure.kind=="quota" and .failure.provider=="codex" and .failure.switch==["claude"] and (.note|test("^Codex usage limit reached.*Inspect "))' "$t/state/items/spent.json" >/dev/null || { jq '{status,note,failure}' "$t/state/items/spent.json"; exit 1; }
grep -q 'const half = true' "$(jq -r .worktree "$t/state/items/spent.json")/search.ts"
kept="$(jq -r .worktree "$t/state/items/spent.json")"
./autopilot.sh retry spent --with claude
FAKE_MARKER='AUTOPILOT: DONE finished' ./autopilot.sh _work spent >/dev/null
jq -e '.status=="done" and .provider=="claude"' "$t/state/items/spent.json" >/dev/null || { jq '{status,note,failure}' "$t/state/items/spent.json"; exit 1; }
grep -q 'const half = true' "$kept/search.ts"
# And a ticket the project gives to Claude, switched to Codex, is Codex's when it reads main again.
snapshot '{"providers":{"implementation":"claude"},"wiki":{"enabled":false}}'
echo '{"kind":"ticket","id":"other","key":"acme/web#7","repo":"acme/web","status":"queued","title":"Search","useProvider":"codex","tried":["claude"]}' > "$t/state/items/other.json"
./autopilot.sh _work other
jq -e '.failure.kind=="quota" and .failure.provider=="codex" and .failure.switch==[]' "$t/state/items/other.json" >/dev/null || { jq '{status,note,failure}' "$t/state/items/other.json"; exit 1; }
snapshot '{"providers":{"implementation":"codex","fixing":"claude"},"wiki":{"enabled":false}}'
mv "$t/bin/claude" "$t/claude"
rm "$t/bin/codex"
mv "$t/claude" "$t/fakes/claude"
mv "$t/codex" "$t/fakes/codex"
jq '.autopilot.extraDeniedTools=["WebSearch"]' "$BLOCKODILE_SETTINGS" > "$t/extra"
mv "$t/extra" "$BLOCKODILE_SETTINGS"
./autopilot.sh trust-guards
mkdir -p "$t/state/findings"
echo '{"findings":[],"auto":true}' > "$t/state/findings/acme-web-21.json"
echo '{"id":"findings-acme-web-21","kind":"findings","repo":"acme/web","number":21,"status":"queued","manual":true,"sha":"sha12","branch":"autopilot/acme-web-5-export","url":"https://github.com/acme/web/pull/21"}' > "$t/state/items/findings-acme-web-21.json"
clean=$'<<<FINDINGS\n{"changes":"Adds search.","findings":[]}\nFINDINGS>>>\nAUTOPILOT: DONE https://github.com/acme/web/pull/21 — clean'
FAKE_MARKER="$clean" FAKE_MARKER_RESUME="$clean" FAKE_CODEX="$clean" FAKE_CODEX_FINAL="$clean" ./autopilot.sh _work findings-acme-web-21
jq -e '.provider=="both" and .status=="done"' "$t/state/items/findings-acme-web-21.json" || { jq '{status,note}' "$t/state/items/findings-acme-web-21.json"; exit 1; }
grep -q 'codex exec' "$FAKE_LOG"
grep -q 'claude cwd' "$FAKE_LOG"
: > "$FAKE_LOG"
mv "$t/fakes/codex" "$t/codex"
if command -v codex; then exit 1; fi
echo '{"kind":"fix","id":"fix","followup":"ci","status":"queued","repo":"acme/web","number":21,"sha":"abc","url":"https://github.com/acme/web/pull/21"}' > "$t/state/items/fix.json"
FAKE_MARKER='AUTOPILOT: DONE fixed' ./autopilot.sh _work fix >/dev/null
jq -e '.provider=="claude" and .model=="sonnet" and .status=="done"' "$t/state/items/fix.json" >/dev/null
grep -q 'claude cwd' "$FAKE_LOG"
grep -q 'Remember the checkout rules' "$FAKE_LOG"
echo '{"kind":"mention","id":"mention","repo":"acme/web","number":7,"status":"queued","mentions":"@me which one?","url":"https://github.com/acme/web/pull/7"}' > "$t/state/items/mention.json"
FAKE_MARKER='AUTOPILOT: DONE no reply needed' ./autopilot.sh _work mention
jq -e '.provider=="claude" and .status=="done"' "$t/state/items/mention.json"
printf 'CODE_HOST=gitlab\nGITLAB_TOKEN=t\nGITLAB_URL=https://gitlab.example.com\n' >> "$t/config"
./autopilot.sh trust-guards
repo="$t/ws/app"
git init -q -b main "$repo"
git -C "$repo" remote add origin https://gitlab.example.com/group/sub/app.git
mkdir "$repo/.blockodile"
snapshot '{"review":{"provider":"codex","minimumPriority":"P1","skills":["deep-check"]}}'
echo '{"kind":"review","id":"gl","repo":"group/sub/app","number":7,"status":"queued","url":"https://gitlab.example.com/group/sub/app/-/merge_requests/7"}' > "$t/state/items/gl.json"
./autopilot.sh _work gl >/dev/null
jq -e '.provider=="claude" and .project.review.provider=="claude" and .project.review.minimumPriority=="P1" and .project.review.skills==["deep-check"]' "$t/state/items/gl.json"
echo "operation providers passed"
