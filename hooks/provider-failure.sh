# Why a run's provider stopped, and what can go on from there (#65). Read only from what the provider reports about
# itself: a tool's output or a ticket can say "usage limit" too.

# provider_fault <claude|codex> <file> [rc] [timed out]: {kind, provider, why?, retryAt?}. The file is Claude's
# stream-json log, or the end of Codex's stderr. kind: quota, signin, outage, cli, timeout or task (not the provider's).
provider_fault() {
  local fault at
  if [ -n "${4:-}" ] || [ "${3:-}" = 124 ]; then fault='{"kind":"timeout"}'
  elif [ "${3:-}" = 127 ]; then fault='{"kind":"cli"}'
  elif [ "$1" = claude ]; then
    fault="$(jq -cRs '
      [split("\n")[] | fromjson? | objects] as $e
      | ([$e[] | select(.type=="result")] | last) as $r
      | ([$e[] | select(.type=="assistant") | .error | strings] | last // "") as $error
      | ([$e[] | select(.type=="rate_limit_event" and .rate_limit_info.status=="rejected") | .rate_limit_info.resetsAt | numbers] | last) as $reset
      | (($r.api_error_status | numbers) // 0) as $status
      | (($r.result | strings) // "") as $text
      | if $r != null and $r.is_error != true then {kind:"task"}
        elif ($text | test("not your usage limit")) then {kind:"outage"}
        elif $status==429 or ($error | IN("rate_limit","billing_error")) or $reset != null then {kind:"quota"} + (if $reset then {reset:$reset} else {} end)
        elif ($status | IN(401,403)) or ($error | IN("authentication_failed","oauth_org_not_allowed")) then {kind:"signin"}
        elif $status>=500 or ($error | IN("overloaded","server_error")) or ($text | test("^API Error: (5[0-9][0-9]|Overloaded)")) then {kind:"outage"}
        else {kind:"task"} end' "$2" 2>/dev/null)"
    at="$(jq -r '.reset // empty' <<<"$fault")"
    [ -z "$at" ] || fault="$(jq -c --arg when "$(when "$at")" '{kind, retryAt:(.reset|todate), resets:("Resets "+$when+".")}' <<<"$fault")"
  else
    fault="$(tail -n 5 "$2" 2>/dev/null | grep -aE '^(ERROR|Error): ' | tail -n 1 | jq -cR '
      if test("usage limit|quota exceeded|spend limit|usage not included|429 Too Many Requests"; "i") then
        {kind:"quota"} + ((capture("(?<at>try again at [A-Za-z0-9:, ]{1,40})") | {resets:("Codex says to "+.at+".")}) // {})
      elif test("401 Unauthorized|not logged in|sign in again|codex login"; "i") then {kind:"signin"}
      elif test("at capacity|high demand|overloaded|stream disconnected|status:? 5[0-9][0-9]"; "i") then {kind:"outage"}
      else {kind:"task"} end' 2>/dev/null)"
  fi
  jq -cn --arg p "$1" --argjson f "${fault:-{\}}" '
    {claude:"Claude",codex:"Codex"}[$p] as $name | {claude:"claude",codex:"codex login"}[$p] as $login
    | {kind:"task"} + $f + {provider:$p}
    | .why=({quota:($name+" usage limit reached. "+(.resets // "Reset time unknown.")),
             signin:($name+" is signed out. Run "+$login+" in a terminal and sign in."),
             outage:($name+" is unavailable right now. Try again later.")}[.kind] // "")
    | del(.resets)'
}

# Whether Claude's log shows a tool that may have changed something. Then only its own session may go on: a fresh
# run, by either provider, could open a second PR.
claude_acted() {
  jq -eRs '[split("\n")[] | fromjson? | objects | select(.type=="assistant") | .message.content[]? | objects
    | select(.type=="tool_use" and (.name | IN("Read","Glob","Grep","Skill","ToolSearch","TodoWrite") | not))] | length>0' "$1" >/dev/null 2>&1
}

# Remembered on the item, as each run has a new log: a Retry can't take back what an earlier run pushed.
keep_acted() {
  if [[ ! "$(get "$1" .kind)" =~ ^(findings|chat|plan|process-edit)$ ]] && claude_acted "$(get "$1" .log)"; then put "$1" '.acted=true'; fi
}

# The provider that can run this step instead, or nothing. Never one already tried for it, one that can't do this
# kind of work, or a stand-in for a reviewer the project asked for.
switch_target() {
  local id="$1" from="$2" to=codex kind op repo plan
  [ "$from" = claude ] || to=claude
  kind="$(get "$id" .kind)"; repo="$(project_of "$id")"
  op="$(operation_of "$kind")" || return 0
  [ "$kind" != ticket ] || [[ "$repo" == */* ]] || return 0  # Codex works a ticket in its GitHub clone
  jq -e --arg to "$to" '.providerRequired==true or .provider=="both" or .verified!=null or .publication!=null or
    ((.tried // []) | index($to))' "$(item "$id")" >/dev/null && return 0
  [ "$to" = claude ] || [ "$op" = review ] || [ "${#EXTRA_DENIED_TOOLS[@]}" = 0 ] || return 0
  plan="$(provider_plan "$repo" "$(jq -nc --arg o "$op" --arg p "$to" 'if $o=="review" then {review:{provider:$p}} else {providers:{($o):$p}} end')")" &&
    jq -e --arg o "$op" --arg p "$to" '.[$o] | .provider==$p and .missing==[]' <<<"$plan" >/dev/null && echo "$to"
  return 0
}

# Kept on the item for the Queue. $1 the item, $2 its fault.
save_fault() {
  local id="$1" fault="$2" to="" resume=false from acted=""
  from="$(jq -r .provider <<<"$fault")"
  keep_acted "$id"
  if [ "$from" = claude ] && [ "$(get "$id" .acted)" = true ]; then acted=1; fi
  if [ "$(jq -r .kind <<<"$fault")" != task ]; then
    if [ -z "$acted" ]; then to="$(switch_target "$id" "$from")"
    elif [ -n "$(get "$id" .session)" ]; then resume=true; fi
  fi
  put "$id" --argjson f "$fault" --arg to "$to" --argjson resume "$resume" \
    '.failure=($f | del(.why)) + {switch:($to | if .=="" then [] else [.] end), resume:$resume}'
}

# Runs only this step with the other provider: `retry --with` clears it, and so does the run once it is done.
SWITCH_JQ='.useProvider=$with | .tried=((.tried // []) + [.failure.provider] | unique)'

# By itself only when this Mac's settings and the project's default branch both allow it.
# $1 the item, $2 the project's trusted configuration.
fall_back() {
  local id="$1" to
  [ "$PROVIDER_FALLBACK" = 1 ] && jq -e '.providerFallback==true' <<<"$2" >/dev/null 2>&1 || return 1
  to="$(get "$id" '.failure | select(.kind | IN("quota","signin","outage","cli")) | .switch[0]')"
  [ -n "$to" ] || return 1
  put "$id" --arg with "$to" --arg t "$(now)" "$SWITCH_JQ"' | .status="queued" | .queued=$t | del(.failure,.note,.session,.resumeMsg,.pid,.finished)'
  [ "$(get "$id" .useProvider)" = "$to" ] || return 1
  log "$id: goes on with $to, as this Mac and the project allow"
}
