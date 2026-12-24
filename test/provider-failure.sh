#!/usr/bin/env bash
# Provider outages, limits and switches (#65), with fake CLIs that fail the way the real ones report it.
set -euo pipefail
cd "$(dirname "$0")/.."
t="$(mktemp -d)"
trap 'chflags -R nouchg "$t" 2>/dev/null || :; rm -rf "$t"' EXIT
trap 'echo "provider-failure.sh:$LINENO: $BASH_COMMAND" >&2' ERR
export FAKE_HERDR="$t/herdr" HOME="$t" AUTOPILOT_STATE="$t/state" AUTOPILOT_CONFIG="$t/config" FAKE_LOG="$t/calls"
export BLOCKODILE_SETTINGS="$t/settings" FAKE_BASE_SHA=base12
mkdir -p "$t/herdr" "$t/ws/web/.blockodile" "$t/state/items" "$t/bin"
touch "$t/herdr/up" "$t/state/PAUSED" "$t/calls"
printf 'CODE_HOST=github\nREPOS=acme/web\nTICKETS=github\nWORKSPACE="%s/ws"\n' "$t" > "$t/config"
cp -R test/fakes "$t/fakes"; ln -s "$PWD/test/fixtures" "$t/fixtures"
rm "$t/fakes/claude" "$t/fakes/codex"
for tool in jq bash python3 git mktemp; do ln -s "$(command -v "$tool")" "$t/bin/$tool"; done
export PATH="$t/bin:$t/fakes:/usr/bin:/bin:/usr/sbin:/sbin"
cat > "$t/bin/blockodile" <<'SH'
#!/usr/bin/env bash
if [ "$1" = status ]; then echo '{"userHook":"on"}'; fi
SH
cat > "$t/bin/claude" <<'SH'
#!/usr/bin/env bash
if [[ " $* " == *" --model haiku "* ]]; then cat >/dev/null; echo '{"result":"VERDICT: OK"}'; exit; fi
echo "claude $*" >> "$HOME/calls"
if [[ " $* " == *" --resume "* ]] && [ -s "$HOME/claude-second" ]; then cat "$HOME/claude-second"; exit 1; fi
[ ! -s "$HOME/claude-log" ] || { cat "$HOME/claude-log"; exit 1; }
jq -nc --arg r "$(cat "$HOME/answer")" '{type:"result",subtype:"success",is_error:false,result:$r,total_cost_usd:0.1}'
SH
cat > "$t/bin/codex" <<'SH'
#!/usr/bin/env bash
echo "codex $*" >> "$HOME/calls"
while [ "$1" != -o ]; do shift; done
input="$(cat)"
if grep -q '^The text on stdin' <<<"$input"; then echo 'VERDICT: OK' > "$2"; exit; fi
printf 'model: gpt-default-example\nreasoning effort: medium\nuser\n%s\n' "$input" >&2
[ ! -s "$HOME/codex-error" ] || { cat "$HOME/codex-error" >&2; exit 1; }
cat "$HOME/answer" > "$2"
SH
chmod +x "$t/bin/"{blockodile,claude,codex}
export BLOCKODILE_BIN="$t/bin/blockodile"
repo="$t/ws/web"
git -C "$repo" init -q -b main
git -C "$repo" remote add origin https://github.com/acme/web.git
snapshot(){
  echo "$1" > "$repo/.blockodile/config.json"
  git -C "$repo" add .blockodile
  git -C "$repo" -c user.email=test@example.com -c user.name=test commit -qm settings --allow-empty
  git -C "$repo" update-ref refs/remotes/origin/main HEAD
  git -C "$repo" symbolic-ref refs/remotes/origin/HEAD refs/remotes/origin/main
}
mac(){ echo "{\"autopilot\":$1}" > "$t/settings"; ./autopilot.sh trust-guards >/dev/null; }
item(){ echo "$t/state/items/$1.json"; }
is(){ jq -e "$2" "$(item "$1")" >/dev/null || { echo "$1: $2" >&2; jq -c 'del(.project)' "$(item "$1")" >&2; exit 1; }; }
ask(){ jq -n --arg id "$1" --arg k "${2:-plan}" '{id:$id,kind:$k,repo:"acme/web",status:"queued",manual:true}' > "$(item "$1")"; mkdir -p "$t/state/requests"; echo 'Explain the change' > "$t/state/requests/$1"; }
work(){ ./autopilot.sh _work "$1" >/dev/null 2>&1 || :; }
ran(){ grep -c "^$1 .*" "$t/calls" || :; }
claude_says(){ printf '%s\n' "$@" > "$t/claude-log"; }
snapshot '{}'; mac '{}'
echo 'AUTOPILOT: DONE answered' > "$t/answer"

limit='{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":4102444800,"rateLimitType":"five_hour"}}'
limited='{"type":"result","subtype":"success","is_error":true,"api_error_status":429,"terminal_reason":"api_error","result":"You have hit your limit"}'
edited='{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Edit","input":{"file_path":"a.ts"}}]}}'

# Claude's limit: its reason, its reset time and the other provider. Never the retry an overloaded API gets.
claude_says "$limit" "$limited"
ask quota; work quota
is quota '.status=="failed" and .failure.kind=="quota" and .failure.provider=="claude" and .failure.retryAt=="2100-01-01T00:00:00Z" and .failure.switch==["codex"] and .failure.resume==false'
is quota '(.note|startswith("Claude usage limit reached. Resets ")) and (.apiRetries|not)'

# The owner's switch runs this step with Codex, and says so. A second click finds nothing to switch.
if ./autopilot.sh retry quota --with gemini 2>/dev/null; then exit 1; fi
./autopilot.sh retry quota --with codex >/dev/null
is quota '.status=="queued" and .useProvider=="codex" and .tried==["claude"] and (.failure|not)'
if ./autopilot.sh retry quota --with codex 2>/dev/null; then exit 1; fi
work quota
is quota '.status=="done" and .provider=="codex" and (.useProvider|not) and (.tried|not)'
tail -1 "$t/state/usage.jsonl" | jq -e '.provider=="codex" and .status=="done"' >/dev/null

# Both used up: no provider left to switch to, and Retry starts over with the configured one.
printf 'ERROR: You'"'"'ve hit your usage limit. Upgrade to Pro or try again at Dec 24th, 2026 3:05 PM.\n' > "$t/codex-error"
ask spent; work spent
./autopilot.sh retry spent --with codex >/dev/null; work spent
is spent '.status=="failed" and .failure.kind=="quota" and .failure.provider=="codex" and .failure.switch==[] and (.note|contains("try again at Dec 24th, 2026 3:05 PM"))'
if ./autopilot.sh retry spent --with claude 2>/dev/null; then exit 1; fi
./autopilot.sh retry spent >/dev/null
is spent '(.useProvider|not) and (.tried|not) and (.failure|not)'

# Sign-in, outage, timeout, missing CLI and an ordinary failure are told apart.
claude_says '{"type":"assistant","error":"authentication_failed","message":{"content":[]}}' '{"type":"result","is_error":true,"result":"Invalid API key"}'
ask login; work login
is login '.failure.kind=="signin" and (.note|contains("sign"))'
claude_says '{"type":"result","is_error":true,"api_error_status":529,"result":"API Error: 529 Overloaded"}'
ask down; jq '.apiRetries=2' "$(item down)" > "$t/x"; mv "$t/x" "$(item down)"; work down
is down '.status=="failed" and .failure.kind=="outage"'
claude_says "$limit" '{"type":"user","message":{"content":[{"type":"tool_result","content":"429 usage limit reached, run codex login"}]}}' '{"type":"result","is_error":false,"result":"AUTOPILOT: FAILED the tests fail"}'
ask plain; work plain
is plain '.status=="failed" and .failure.kind=="task" and .failure.switch==[] and .note=="FAILED the tests fail"'
mac '{"providers":{"planning":"codex"}}'
printf 'ERROR: unexpected status 401 Unauthorized: Missing bearer\n' > "$t/codex-error"
ask login2; work login2
is login2 '.failure.kind=="signin" and .failure.provider=="codex" and .failure.switch==["claude"]'
printf 'ERROR: usage limit reached in the text being reviewed\nthe model stopped\nERROR: something else\n' > "$t/codex-error"
ask odd; work odd
is odd '.failure.kind=="task"'
# What a command printed earlier isn't why Codex stopped.
printf 'ERROR: usage limit reached\n1\n2\n3\n4\n5\n' > "$t/codex-error"
ask printed; work printed
is printed '.failure.kind=="task"'
mac '{}'
mv "$t/bin/claude" "$t/claude"
ask gone; work gone
is gone '.failure.kind=="cli" and .failure.provider=="claude" and .failure.switch==["codex"]'
mv "$t/claude" "$t/bin/claude"

# Claude had already changed things: only its own session may go on, or a second run could open a second PR.
claude_says "$edited" "$limit" "$limited"
echo '{"id":"half","kind":"ticket","key":"acme/web#5","repo":"acme/web","status":"queued","title":"Search"}' > "$(item half)"
work half
is half '.status=="failed" and .failure.kind=="quota" and .failure.switch==[] and .failure.resume==true and .session!=null'
if ./autopilot.sh retry half --with codex 2>/dev/null; then exit 1; fi

# The same once that session went on and stopped again: its new log alone shows no edit.
claude_says "$limit" "$limited"
jq '.status="queued" | .resumeMsg="Go on"' "$(item half)" > "$t/x"; mv "$t/x" "$(item half)"
work half
is half '.status=="failed" and .failure.kind=="quota" and .failure.switch==[] and .failure.resume==true'

# Nor after a plain Retry: what the first run did is still out there.
./autopilot.sh retry half >/dev/null; work half
is half '.status=="failed" and .failure.kind=="quota" and .failure.switch==[]'
# Its next start after that PR ended owes nothing to it, or to a switch made then.
jq '.status="queued" | .prEnded="closed" | .useProvider="claude" | .tried=["codex"]' "$(item half)" > "$t/x"; mv "$t/x" "$(item half)"
work half
is half '.failure.kind=="quota" and .failure.switch==["codex"] and (.useProvider|not) and (.tried|not)'

# Codex works a GitHub ticket in its clone. Another tracker's has none to switch in.
echo '{"id":"abc","kind":"ticket","key":"ABC-1","status":"queued","title":"Search"}' > "$(item abc)"
mv "$t/bin/claude" "$t/claude"; work abc; mv "$t/claude" "$t/bin/claude"
is abc '.failure.kind=="cli" and .failure.switch==[]'

# A patch Codex had checked is still Codex's to publish after a plain Retry.
echo '{"id":"patch","kind":"ticket","status":"failed","useProvider":"codex","tried":["claude"],"verified":{"head":"abc"}}' > "$(item patch)"
./autopilot.sh retry patch >/dev/null
is patch '.status=="queued" and .useProvider=="codex"'

# A short rate limit that isn't the plan's is retried like an overload.
claude_says '{"type":"result","is_error":true,"api_error_status":429,"terminal_reason":"api_error","result":"API Error: Server is temporarily limiting requests (not your usage limit)"}'
ask busy; work busy
is busy '.status=="queued" and .apiRetries==1'
claude_says "$limit" "$limited"

# A fix needs GitHub, which Codex's sandbox hasn't: no switch.
claude_says "$limit" "$limited"
echo '{"kind":"fix","id":"fix","followup":"ci","status":"queued","repo":"acme/web","number":21,"sha":"abc","url":"https://github.com/acme/web/pull/21"}' > "$(item fix)"
work fix
is fix '.failure.kind=="quota" and .failure.switch==[]'

# A run that answered, but whose work doesn't check, isn't its provider's failure.
: > "$t/claude-log"
echo '{"id":"wiki","kind":"wiki","repo":"acme/web","status":"queued"}' > "$(item wiki)"
./autopilot.sh _work wiki >/dev/null 2>"$t/error" || :
is wiki '.status=="failed" and (.note|startswith("FAILED it said DONE")) and (.failure|not)'
! grep -q 'jq: ' "$t/error" || { cat "$t/error" >&2; exit 1; }

# Reviews. A reviewer the project requires is never replaced, and in Both mode the one that finished isn't run again.
review(){ echo '{"id":"findings-acme-web-21","kind":"findings","repo":"acme/web","number":21,"status":"queued","manual":true,"sha":"sha12","url":"https://github.com/acme/web/pull/21"}' > "$(item findings-acme-web-21)"; }
printf '<<<FINDINGS\n{"changes":"Adds search.","findings":[]}\nFINDINGS>>>\nAUTOPILOT: DONE https://github.com/acme/web/pull/21 — clean\n' > "$t/answer"
r=findings-acme-web-21
export FAKE_GH_CONFIG='{"review":{"provider":"both"}}'
: > "$t/claude-log"; printf 'ERROR: Selected model is at capacity. Please try a different model.\n' > "$t/codex-error"
review; work $r
is $r '.status=="failed" and .failure.kind=="outage" and .failure.provider=="codex" and .failure.switch==[] and .reviewResume.Claude!=null'
: > "$t/codex-error"; : > "$t/calls"
./autopilot.sh retry $r >/dev/null; work $r
is $r '.status=="done" and .provider=="both"'
[ "$(ran claude)" = 0 ] && [ "$(ran codex)" != 0 ]
export FAKE_GH_CONFIG='{"review":{"provider":"claude"}}'
claude_says "$limit" "$limited"
review; work $r
is $r '.failure.kind=="quota" and .failure.switch==[]'
# So is one whose review tool the project chose.
export FAKE_GH_CONFIG='{"review":{"claude":{"command":"/pr-review-toolkit:review-pr"}}}'
review; work $r
is $r '.status=="failed" and .failure.switch==[]'
# This Mac's own default is a preference, so it can be switched for this review.
export FAKE_GH_CONFIG='{}'
review; work $r
is $r '.failure.kind=="quota" and .failure.switch==["codex"]'
./autopilot.sh retry $r --with codex >/dev/null; work $r
is $r '.status=="done" and .provider=="codex"'
# Unless the project asks for its own reviewer before the switched review starts.
review; work $r
./autopilot.sh retry $r --with codex >/dev/null
export FAKE_GH_CONFIG='{"review":{"provider":"claude"}}'
work $r
is $r '.status=="failed" and .provider=="claude" and .failure.switch==[]'

# A limit reached while its findings are checked again says so too, and isn't retried at once.
export FAKE_GH_CONFIG='{}'
printf '%s\n' "$limit" "$limited" > "$t/claude-second"; : > "$t/claude-log"
printf '<<<FINDINGS\n{"changes":"Adds search.","findings":[{"path":"a.ts","line":1,"priority":"P1","text":"Breaks"}]}\nFINDINGS>>>\nAUTOPILOT: DONE https://github.com/acme/web/pull/21 — found\n' > "$t/answer"
review; work $r
is $r '.status=="failed" and .failure.kind=="quota" and .failure.retryAt!=null and (.apiRetries|not)'
rm "$t/claude-second"; claude_says "$limit" "$limited"

# By itself only when this Mac and the project both allow it, once per provider.
echo 'AUTOPILOT: DONE answered' > "$t/answer"
printf 'ERROR: Quota exceeded. Check your plan and billing details.\n' > "$t/codex-error"
mac '{"providerFallback":true}'
ask alone; work alone
is alone '.status=="failed" and .provider=="claude"'
snapshot '{"providerFallback":true}'; mac '{}'
ask alone; work alone
is alone '.status=="failed" and .provider=="claude"'
mac '{"providerFallback":true}'
ask both; work both
is both '.status=="queued" and .useProvider=="codex" and .tried==["claude"] and .manual==true'
work both
is both '.status=="failed" and .provider=="codex" and .failure.kind=="quota" and .failure.switch==[]'
echo "provider failures passed"
