#!/usr/bin/env bash
# Drive the actual worker with a private state folder. Git uses a local origin.
set -eu
root="$(cd "$(dirname "$0")/.." && pwd -P)"
t="$(mktemp -d)"
trap 'rm -rf "$t"' EXIT
export HOME="$t" PATH="$t/bin:$PATH" AUTOPILOT_STATE="$t/state" AUTOPILOT_CONFIG="$t/config.env"
export BLOCKODILE_SETTINGS="$t/settings.json" BLOCKODILE_BIN="$t/bin/blockodile" GH_TOKEN=not-for-workers
mkdir -p "$t/bin" "$t/work/web/.git"
cp -R "$root/hooks" "$root/prompts" "$root/providers" "$t/"
sed '$d' "$root/autopilot.sh" > "$t/autopilot.sh"
cat >> "$t/autopilot.sh" <<'SH'
disk_repo() { echo acme/web; }
notify() { :; }
queue_findings() { echo "$1#$2" > "$HOME/review-queued"; }
git() {
  if [[ "$*" == *"remote get-url"* ]]; then echo git@github.com:acme/web.git
  else command git "$@"; fi
}
continue_after() { :; }
provider() {
  case "$1 $2" in
    "tickets done") echo false ;;
    "tickets show") echo '{"text":"Add search tests"}' ;;
    "tickets start"|"tickets review") : ;;
    *) echo unexpected >> "$HOME/bad"; return 1 ;;
  esac
}
case "$1" in
  trust) guard_sums > "$GUARD_MANIFEST" ;;
  work) main _work search ;;
  review) id=search; mkdir -p "$HOME/review"; echo test > "$HOME/review/input"; codex_call "$HOME/review" 10 /review ;;
  snapshot) json ;;
  expired) limit=1; start=$((SECONDS - SECONDS_PER_MINUTE)); ticket_timed touch "$HOME/late" ;;
esac
SH
git init -q -b main "$t/work/web"
echo 'const search = false;' > "$t/work/web/search.ts"
mkdir "$t/work/web/.blockodile"
echo '{"review":{"provider":"codex","maxFixRounds":2},"wiki":{"enabled":false}}' > "$t/work/web/.blockodile/config.json"
git -C "$t/work/web" add search.ts .blockodile/config.json
git -C "$t/work/web" -c user.email=test@example.com -c user.name=Test commit -qm initial
git -C "$t/work/web" remote add origin "$t/work/web"
cat > "$t/bin/blockodile" <<'SH'
#!/usr/bin/env bash
if [ "$1" = status ]; then echo '{"userHook":"on"}'; else cat >/dev/null; fi
SH
cat > "$t/bin/codex" <<'SH'
#!/usr/bin/env bash
set -eu
echo "$*" >> "$HOME/calls"
if [[ "$*" == *" review -o "* && -z "${BLOCKODILE_LOCAL_TICKET:-}" ]]; then echo ok > "$HOME/review/output"; exit; fi
[[ -z "${GH_TOKEN:-}" && "$BLOCKODILE_RUN" = search && "$BLOCKODILE_LOCAL_TICKET" = 1 ]]
while [ "$1" != -C ]; do shift; done
dir="$2"
[ "$PWD" -ef "$dir" ]
if [[ "$*" != *"--model"* ]]; then echo "model: gpt-default-example" >&2; else echo "model: gpt-6.3-astra" >&2; fi
echo "reasoning effort: medium" >&2
while [ "$1" != -o ]; do shift; done
input="$(cat)"
if [[ "$input" == "The text on stdin"* ]]; then echo "VERDICT: OK" > "$2"; exit; fi
[[ "$dir" != "$HOME/work/"* ]]
case "$(cat "$HOME/mode")" in
  deliver)
    if [[ "$input" == "Review this entire"* ]]; then
      if [ -e "$HOME/block-review" ]; then echo "[P1] unresolved problem" > "$2"
      elif [[ "$input" == *"+const search = true;"* ]]; then echo "[P2] use a string" > "$2"
      else echo "No issues" > "$2"; fi
    elif [[ "$input" == "Classify the following"* ]]; then echo '{"status":"clean"}' > "$2"
    elif [[ "$input" == *"Fix the review findings"* ]]; then echo '{"edits":[{"path":"search.ts","old":"true","new":"1"}]}' > "$2"
    elif [[ "$input" == *'const search = false;'* ]]; then
      echo '{"edits":[{"path":"search.ts","old":"false","new":"true"}]}' > "$2"
    else echo '{"read":["search.ts"]}' > "$2"; fi ;;
  timeout) sleep 12 ;;
  blocked) echo '{"blocked":"Missing project requirement"}' > "$2" ;;
  error) exit 7 ;;
  empty) echo '{}' > "$2" ;;
  outside) echo '{"read":["../bad"]}' > "$2" ;;
  *)
    if [[ "$input" == "Review this proposed patch"* ]]; then echo "Review complete" > "$2"
    elif [[ "$input" == *'const search = false;'* ]]; then
      echo '{"edits":[{"path":"search.ts","old":"false","new":"true"}]}' > "$2"
    else echo '{"read":["search.ts"]}' > "$2"; fi ;;
esac
SH
printf '#!/bin/sh\ntouch "$HOME/bad"\nexit 1\n' > "$t/bin/claude"
chmod +x "$t/bin/"*
engine() { "$BASH" "$t/autopilot.sh" "$@"; }
f="$t/state/items/search.json"
run_fake() {
  echo "$1" > "$t/mode"; : > "$t/calls"
  echo '{"autopilot":{"workspace":"'"$t"'/work","repos":"acme/web","runMinutes":1,"ticketModelByRepo":"acme/web='"$2"'","screenWithClaude":true}}' > "$BLOCKODILE_SETTINGS"
  engine trust
  echo '{"id":"search","kind":"ticket","key":"acme/web#1","repo":"acme/web","status":"queued","title":"Search"}' > "$f"
  AUTOPILOT_SECONDS_PER_MINUTE=8 engine work
  [ ! -e "$t/bad" ]
}
if engine expired; then exit 1; else [ "$?" = 124 ]; fi
[ ! -e "$t/late" ]
run_fake ok gpt-6.3-astra
jq -e '.status=="handoff" and .provider=="codex" and .model=="gpt-6.3-astra" and .session==null and .prs==null' "$f"
jq -e '.reviewDigest|length==64' "$f"
grep -q "search = true" "$(jq -r .worktree "$f")/search.ts"
[ "$(grep -c -- '--model gpt-6.3-astra' "$t/calls")" = 4 ]
grep -q 'exec --ignore-user-config --sandbox read-only' "$t/calls"
grep -q -- '--disable shell_tool review' "$t/calls"
if grep -Eq 'bypass|--add-dir|--trust' "$t/calls"; then exit 1; fi
[ "$(grep -c -- 'model_reasoning_effort=medium' "$t/calls")" = 4 ]
engine review
tail -1 "$t/calls" | grep -q -- '--model gpt-6.3-astra -c model_reasoning_effort=medium -c review_model=gpt-6.3-astra review'
cat > "$t/bin/gh" <<'SH'
#!/usr/bin/env bash
[[ "$*" != "pr list "* ]] || exit 0
[[ "$*" == "pr create --repo acme/web --base main --head codex/ticket-"*" --draft "* ]] || exit 1
[ ! -e "$HOME/no-pr" ] || exit 1
cp "${!#}" "$HOME/pr-body"
echo https://github.com/acme/web/pull/42
SH
printf '#!/bin/sh\nexit 0\n' > "$t/bin/pnpm"
printf '#!/bin/sh\ntouch "$HOME/check-ran"\n' > "$t/bin/make"
chmod +x "$t/bin/"*
git -C "$t/work/web" config user.email test@example.com
git -C "$t/work/web" config user.name Test
echo deliver > "$t/mode"
echo '{"autopilot":{"workspace":"'"$t"'/work","codeHost":"github","repos":"acme/web","ticketPrRepos":"acme/web","ticketModelByRepo":"acme/web=gpt-6.3-astra","screenWithClaude":false}}' > "$BLOCKODILE_SETTINGS"
engine trust
digest="$(git -C "$(jq -r .worktree "$f")" diff HEAD | shasum -a 256 | cut -d' ' -f1)"
jq --arg d "$digest" '.deliverySource={tree:.worktree,base:.baseSha,log:.log,digest:$d} | .status="queued"' "$f" > "$t/seed"
# Fresh delivery reviews once even with a higher configured ceiling.
: > "$t/calls"
jq 'del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .fixRounds==1 and .prs==["https://github.com/acme/web/pull/42"]' "$f" || { cat "$f"; cat "$t/state/logs/"*.checks; exit 1; }
[ "$(grep -c -- '--disable shell_tool review' "$t/calls")" = 1 ]
[ ! -e "$t/review-queued" ] && [ -f "$t/check-ran" ] || exit 1
git -C "$t/work/web" show codex/ticket-1:search.ts | grep -q "search = 1"
# A handed-off review is already the ticket's one review.
: > "$t/calls"
prior_log="$(jq -r .deliverySource.log "$t/seed")"
echo '{"type":"result","result":"[P2] use a string"}' > "$prior_log"
jq '.key="acme/web#2"' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .fixRounds==1' "$f"
git -C "$t/work/web" show codex/ticket-2:search.ts | grep -q "search = 1"
echo '{"type":"result","result":"[P1] unresolved problem"}' > "$prior_log"
jq '.key="acme/web#3" | .deliverySource.rounds=1 | .fixRounds=1' "$t/seed" > "$f"
engine work
jq -e '.status=="handoff" and .fixRounds==1 and .prs==null' "$f" || { cat "$f"; exit 1; }
if git -C "$t/work/web" show-ref --verify --quiet refs/heads/codex/ticket-3; then exit 1; fi
if grep -q -- '--disable shell_tool review' "$t/calls" || [ -e "$t/review-queued" ]; then exit 1; fi
touch "$t/no-pr"
jq '.key="acme/web#4" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and .publication.head!=null' "$f"
saved="$(jq -r .publication.head "$f")"
rm "$t/no-pr"
: > "$t/calls"
engine work
jq -e --arg h "$saved" '.status=="done" and .checkedHead==$h and .publication==null' "$f"
if grep -q 'shell_tool review' "$t/calls"; then exit 1; fi
run_fake blocked codex
jq -e '.status=="blocked" and (.note|contains("Missing project requirement"))' "$f"
run_fake empty codex
jq -e '.status=="failed" and (.note|contains("Invalid edits"))' "$f"
if grep -q -- '--model' "$t/calls"; then exit 1; fi
jq -e '.model=="gpt-default-example"' "$f"
run_fake outside codex
jq -e '.status=="failed"' "$f"
run_fake error codex
jq -e '.status=="failed" and (.note|contains("exited 7"))' "$f"
run_fake timeout codex
jq -e '.status=="failed" and (.note|contains("timed out"))' "$f"
echo 'ok Codex ticket worker'
