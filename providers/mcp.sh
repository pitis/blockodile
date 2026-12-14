# Sourced by a provider with no token of its own: one tool call at a time to an MCP server Claude Code is already
# connected to (the owner's own connector: `claude mcp list`), as `claude -p` with none of Claude Code's own tools,
# only that one tool allowed, the default permission mode (so nothing else is approved by itself), one turn (the call,
# and nothing its answer could talk it into after), and the call checked against the one asked for. About 10 s and
# under a cent a call.
# shortcut: the owner's own allow rules still apply in that turn, so the arguments (a note's words) could ask for one
# of those tools too, refused only once seen; ask Claude Code for a one-tool session if it ever offers one.
MCP_HOME="${MCP_CACHE:-${AUTOPILOT_STATE:-${TMPDIR:-/tmp}/blockodile}/mcp}"

# mcp_prefix <host>: the prefix of the tools of the server at that host (mcp__<name>__, as Claude Code names it),
# found once, as `claude mcp list` asks every server and takes seconds, then kept. Asked from a folder of its own, as
# the calls are: a repo's own .mcp.json names none of them. A call not made forgets it (mcp_tool): the connection may
# have been added again under another name.
mcp_prefix() {
  local f="$MCP_HOME/$1" list line
  [ -s "$f" ] && { cat "$f"; return 0; }
  mkdir -p "$MCP_HOME/quiet"
  list="$(cd "$MCP_HOME/quiet" && claude mcp list </dev/null 2>&1)" || die "claude mcp list failed: $(tail -1 <<<"$list")"
  line="$(grep -m1 ": https://$1[/ ]" <<<"$list")"
  [ -n "$line" ] || die "Claude Code has no connection to $1: add ${MCP_SERVICE:-it} in Claude's connectors${MCP_ELSE:-}"
  [[ "$line" == *"✔ Connected"* ]] || die "Claude Code's connection to $1 says \"${line##* - }\": sign in to it again (claude, then /mcp)"
  # Written aside, then moved: reads run at once, and another may be reading it.
  printf 'mcp__%s__\n' "$(sed 's/[^A-Za-z0-9_-]/_/g' <<<"${line%%: https://*}")" > "$f.$BASHPID" && mv "$f.$BASHPID" "$f" && cat "$f"
}

# mcp_tool <host> <tool> <arguments as JSON>: the tool's answer, as the server gave it. The session Claude Code keeps of
# the call goes once it's read: an answer too long for the model is kept in that session's folder, and named in its
# place, so it is read there first. Named on the first line (`saved`), or on the second, after <persisted-output>
# (`persisted`, as Claude Code 2.1.346 did on #12's setup), then a preview of the answer: the tracker's words, so no
# path is taken from there.
mcp_tool() {
  local tool out r why quiet sid kept l1 l2 saved='^Error: result \(.*Output has been saved to (/[^[:space:]]+\.txt)\.' \
    persisted='^Output too large \([^)]*\)\. Full output saved to: (/.+)$'
  tool="$(mcp_prefix "$1")" || exit 1
  tool="$tool$2"
  mkdir -p "$MCP_HOME/quiet" && quiet="$(cd "$MCP_HOME/quiet" && pwd -P)" || die "can't make $MCP_HOME/quiet"
  out="$(cd "$quiet" && claude -p --model haiku --output-format stream-json --verbose --max-turns 1 \
    --permission-mode default --tools "" --allowedTools "$tool" \
    -- "Call the tool $tool exactly once with exactly these arguments: $3. Call no other tool. Then reply with the one word: done." \
    </dev/null)"; r=$?
  sid="$(jq -r 'select(.type == "system" and .subtype == "init") | .session_id // empty' <<<"$out" 2>/dev/null | head -1)"
  [[ "$sid" =~ ^[0-9a-f-]{36}$ ]] && kept="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/projects/$(sed 's/[^A-Za-z0-9]/-/g' <<<"$quiet")/$sid"
  gone() { [ -z "${kept:-}" ] || rm -rf "$kept" "$kept.jsonl"; }
  # Its one turn spent on the call, Claude Code says it stopped at the limit: that's the call made, not a failure.
  [ "$r" = 0 ] || jq -se 'any(.[]; .type == "result" and .subtype == "error_max_turns")' <<<"$out" >/dev/null 2>&1 || {
    gone; die "$2: Claude Code couldn't make the call: $(jq -r 'select(.type == "result") | .result // empty' <<<"$out" 2>/dev/null | head -c 300)"; }
  r="$(jq -cs --arg t "$tool" --argjson a "$3" '
    [.[] | select(.type == "assistant") | .message.content[]? | select(.type == "tool_use")] as $calls
    | [.[] | select(.type == "user") | .message.content[]? | select(.type == "tool_result")] as $res
    | ($res[0].content // "" | if type == "array" then map(.text // "") | join("") else tostring end) as $text
    | if ($calls | length) == 0 then {why: ("Claude Code made no call: " + ([.[] | select(.type == "result") | .result // empty][0] // "" | .[0:300])), forget: true}
      elif ($calls | length) != 1 or $calls[0].name != $t or $calls[0].input != $a then {why: "Claude Code didn'"'"'t make the call asked for"}
      elif ($res | length) != 1 then {why: "no answer"}
      elif $res[0].is_error == true then {why: $text}
      else {text: $text} end' <<<"$out")" || { gone; die "$2: Claude Code's answer couldn't be read"; }
  why="$(jq -r '.why // empty' <<<"$r")"
  [ "$(jq -r '.forget // false' <<<"$r")" = false ] || rm -f "$MCP_HOME/$1"
  [ -z "$why" ] || { gone; die "$2: $why"; }
  r="$(jq -r .text <<<"$r")"
  { IFS= read -r l1; IFS= read -r l2; } <<<"$r"
  if [[ "$l1" =~ $saved ]] || [[ "$l1" == "<persisted-output>" && "$l2" =~ $persisted ]]; then
    r="${BASH_REMATCH[1]}"
    [[ -n "${kept:-}" && "$r" == "$kept/"* && "$r" != *..* ]] || { gone; die "$2: the answer was kept where Claude Code keeps none"; }
    [ -f "$r" ] || { gone; die "$2: Claude Code named the file it kept the answer in, and it isn't there"; }
    r="$(cat "$r")"
  elif [[ "$l1" == "<persisted-output>"* ]]; then
    # Passed on, the block would fail far away as unreadable JSON: say it here, in Claude Code's own words (line 2).
    gone; die "$2: Claude Code kept the answer in a form this doesn't read: ${l2:0:300}"
  fi
  gone
  printf '%s\n' "$r"
}
