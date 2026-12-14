# Sourced by every provider. Providers read their tokens (and the rest of config.env) themselves, so the Claude
# runs never get them in their environment; settings.json's trusted values come from autopilot.sh (below).
set -uo pipefail
[ -n "${AUTOPILOT_CONFIG:-}" ] && [ -f "$AUTOPILOT_CONFIG" ] && . "$AUTOPILOT_CONFIG"
# settings.json's trusted values win, as in autopilot.sh, which passes them: assignments it checked and quoted
# (no value is code). Whoever can set a provider's environment could already set BASH_ENV.
[ -n "${AUTOPILOT_SETTINGS:-}" ] && eval "$AUTOPILOT_SETTINGS"
REPOS="${REPOS:-}"

die() { echo "$(basename "$0"): $*" >&2; exit 1; }
need() { local v; for v in "$@"; do [ -n "${!v:-}" ] || die "set $v in config.env"; done; }
urlenc() { jq -rn --arg v "$1" '$v | @uri'; }

# api METHOD URL [JSON body]: JSON in, JSON out; set AUTH=(curl auth args) first. Fails on HTTP errors.
AUTH=()
api() {
  local body=()
  [ $# -ge 3 ] && body=(-H 'Content-Type: application/json' --data "$3")
  curl -sS --fail-with-body --max-time 30 -X "$1" "${AUTH[@]}" -H 'Accept: application/json' "${body[@]}" "$2"
}

# jq for pr-text. No line of a description or comment can start with "---" and names can't break a line, so
# only these headers start a comment, and only your own get "--- your comment:" (left out of screening).
# "Your own" means nobody else ever edited it: others with write access can edit your comments. Hosts without
# an edit history count a comment as yours only if it was never edited (created and updated in the same second).
# A NUL goes first: the shell's $(...) drops it, so a "---" after one would start a line.
PR_TEXT_JQ='def nonul: explode | map(select(. != 0)) | implode;
  def esc: nonul | gsub("(?<![^\n])---"; " ---"); def line: . // "" | nonul | gsub("\\s+"; " ");
  def unedited($created; $updated): ($created // "") != "" and $created[0:19] == ($updated // "")[0:19];
  def comment($who; $body; $mine):
    "\n" + (if $mine then "--- your comment:" else "--- comment by " + ($who | line) + ":" end) + "\n" + ($body // "" | esc);'

# Ticket and PR ids arrive from autopilot's own records, but they go into URLs: refuse anything odd.
safe_key() { [[ "$1" =~ ^[A-Za-z0-9._/#-]{1,120}$ ]] || die "bad key"; }
safe_repo() { [[ "$1" =~ ^[A-Za-z0-9._/-]{1,200}$ && "$2" =~ ^[0-9]{1,9}$ ]] || die "bad repo or number"; }

# replies' <since>: an ISO time, as the engine keeps them.
since_ok() { [[ "${1:-}" =~ ^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z$ ]] || die "replies needs an ISO time"; }
# jq: a tracker's time (milliseconds, an offset or Z) as the engine's, UTC to the second: 2026-11-14T11:00:00.000+0100
# is 2026-11-14T10:00:00Z.
UTC_JQ='def utc: . as $s | (capture("^(?<d>[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2})(\\.[0-9]+)?(?<z>Z|[+-][0-9]{2}:?[0-9]{2})$")
  | (.d + "Z" | fromdateiso8601) - (if .z == "Z" then 0 else .z | (if .[0:1] == "-" then -1 else 1 end) * ((.[1:3] | tonumber) * 3600 + (.[-2:] | tonumber) * 60) end)
  | todate) // error("unreadable time: \($s)");'

# GitHub, for both its providers: an issue's comments and a PR's conversation are one API.
# Posts $3 on $1#$2 and prints its time.
gh_comment() { gh api "repos/$1/issues/$2/comments" -f body="$3" --jq .created_at; }
# My comments on $1#$2 made after $3, one JSON line each: {at, edited, text}.
gh_replies() {
  local me; me="$(gh api user -q .login)" || return 1
  gh api "repos/$1/issues/$2/comments?since=$3&per_page=100" --paginate --jq '.[]' \
    | jq -c --arg me "$me" --arg s "$3" 'select(.user.login == $me and .created_at > $s)
      | {at: .created_at, edited: (.created_at != .updated_at), text: (.body // "")}'
}
