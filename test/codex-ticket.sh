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
cp "$root/test/codex-session.py" "$t/"
sed '$d' "$root/autopilot.sh" > "$t/autopilot.sh"
cat >> "$t/autopilot.sh" <<'SH'
disk_repo() { if [[ "$1" == *"other project" ]]; then echo other/web; else echo acme/web; fi; }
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
    "code pr-head") return 1 ;;
    "code clone-url") echo "$HOME/source" ;;
    *) echo unexpected >> "$HOME/bad"; return 1 ;;
  esac
}
case "$1" in
  trust) guard_sums > "$GUARD_MANIFEST" ;;
  work) main _work search ;;
  retry) main retry search ;;
  review) id=search; mkdir -p "$HOME/review"; echo test > "$HOME/review/input"; codex_call "$HOME/review" 30 /review ;;
  snapshot) json ;;
  disk) disk_scan ;;
  prompt) render_prompt search ;;
  launch)
    args=()
    run_worktrees search "$2" destinations args || exit 1
    printf '%s\n' "${args[@]}" ;;
  unrestricted) REPOS=""; jq "del(.repo)" "$ITEMS/search.json" > "$ITEMS/unassigned.json"; render_prompt unassigned ticket ;;
  existing) ticket_tree_path "$2" search acme/web ;;
  roots) worktree_roots ;;
  cwd) run_directory search ;;
  session) session_directory search ;;
  clone) clone_repos ;;
  config) operation_config acme/web ;;
  guidance) project_instructions acme/web ;;
  root) worktree_root "$2" ;;
  legacy) ticket_tree_path "$WORKSPACE/.worktrees/search-web.Ab123456" search acme/web ;;
  wrong) ticket_tree_path "$WORKSPACE/.worktrees/unrelated/search-web.Ab123456" search acme/web ;;
  expired) limit=1; start=$((SECONDS - SECONDS_PER_MINUTE)); ticket_timed touch "$HOME/late" ;;
esac
SH
git init -q -b main "$t/work/web"
echo 'const search = false;' > "$t/work/web/search.ts"
mkdir "$t/work/web/.blockodile"
echo '{"review":{"provider":"both","maxFixRounds":2},"wiki":{"enabled":false}}' > "$t/work/web/.blockodile/config.json"
python3 - "$t/work/web" <<'PY'
from pathlib import Path
import sys
(Path(sys.argv[1]) / 'large-a.ts').write_text('x' * 700000 + '\n')
PY
mkdir -p "$t/work/web/pages/users" "$t/work/web/apps/web"
echo page > "$t/work/web/pages/users/[id].vue"
echo '{}' > "$t/work/web/apps/web/package.json"
echo 'hidden.cjs' > "$t/work/web/.gitignore"
echo guide > "$t/work/web/CLAUDE.md"
ln -s CLAUDE.md "$t/work/web/AGENTS.md"
ln -s CLAUDE.md "$t/work/web/.cursorrules"
ln -s local.txt "$t/work/web/untracked-link"
ln -s loop "$t/work/web/loop"
ln -s .gitignore "$t/work/web/hidden-link"
ln -s "$t/mode" "$t/work/web/outside-link"
echo fallback > "$t/work/web/.blockodile/instructions.md"
git -C "$t/work/web" add .blockodile/instructions.md pages apps .gitignore search.ts .blockodile/config.json large-a.ts CLAUDE.md AGENTS.md .cursorrules hidden-link outside-link untracked-link loop
git -C "$t/work/web" -c user.email=test@example.com -c user.name=Test commit -qm initial
git -C "$t/work/web" remote add origin "$t/work/web"
git -C "$t/work/web" fetch -q origin
git -C "$t/work/web" remote set-head origin main
cat > "$t/bin/blockodile" <<'SH'
#!/usr/bin/env bash
if [ -f "$HOME/slow-policy" ] && [ "$3" = PreToolUse ]; then sleep 12; fi
if [ "$1" = status ]; then echo '{"userHook":"on"}'; elif grep -Eq 'forbidden.ts|policy-rejected-content'; then echo denied; fi
SH
cat > "$t/bin/codex" <<'SH'
#!/usr/bin/env bash
set -eu
if [ "$1" = sandbox ]; then
  [[ "$*" == *"permissions.checks.network.enabled=false"* && -z "${GH_TOKEN:-}" ]]
  # Home holds Cargo's settings, which count for every folder under it: `blockodile update` refuses to build there.
  case "$TMPDIR" in "$HOME"/*) echo "temporary files are inside home"; exit 2 ;; esac
  # The fake toolchain simulates host-side races from a private test home.
  export HOME="$(dirname "$(dirname "$0")")"
  export PATH="$HOME/bin:$PATH"
  while [ "$1" != -- ]; do shift; done
  shift
  exec "$@"
fi
echo "$*" >> "$HOME/calls"
if [[ "$*" == *" review -o "* && -z "${BLOCKODILE_LOCAL_TICKET:-}" ]]; then echo ok > "$HOME/review/output"; exit; fi
[[ -z "${GH_TOKEN:-}" && "$BLOCKODILE_RUN" = search && "$BLOCKODILE_LOCAL_TICKET" = 1 ]]
all=("$@")
while [ "$1" != -C ]; do shift; done
dir="$2"
[ "$PWD" -ef "$dir" ]
case "$*" in
  *"--model gpt-6-luna"*) echo "model: gpt-6-luna" >&2; echo "reasoning effort: low" >&2 ;;
  *"--model gpt-6.3-astra"*) echo "model: gpt-6.3-astra" >&2; echo "reasoning effort: medium" >&2 ;;
  *) echo "model: gpt-default-example" >&2; echo "reasoning effort: medium" >&2 ;;
esac
if [[ "$*" == *"mcp_servers.blockodile.args="* ]]; then exec python3 "$HOME/codex-session.py" "${all[@]}"; fi
while [ "$1" != -o ]; do shift; done
input="$(cat)"
if [[ "$input" == "The text on stdin"* ]]; then echo "VERDICT: OK" > "$2"
elif [[ "$input" == "Review this proposed patch"* ]]; then echo "Review complete" > "$2"
elif [[ "$input" == "Review this entire"* ]]; then
  if [ -e "$HOME/unclear" ]; then echo "Something looks odd" > "$2"
  elif [ -e "$HOME/block-review" ]; then echo "[P1] unresolved problem" > "$2"
  elif [[ "$input" == *"+const search = true;"* ]]; then echo "[P2] use a string" > "$2"
  else echo "No issues" > "$2"; fi
elif [[ "$input" == "Classify the following"* ]]; then
  if [ -e "$HOME/unclear" ]; then echo '{"status":"unsure"}' > "$2"; else echo '{"status":"clean"}' > "$2"; fi
else exit 9; fi
SH
printf '#!/bin/sh\ntouch "$HOME/bad"\nexit 1\n' > "$t/bin/claude"
chmod +x "$t/bin/"*
# Codex applies a link's rule to its target, and does not start when it can't read AGENTS.md.
# Only a link to an ordinary tracked file goes without a rule.
echo local > "$t/work/web/local.txt"
BLOCKODILE_RUN=search python3 -I "$t/hooks/ticket-policy.py" profile "$t/work/web" "$BLOCKODILE_BIN" HEAD "$t/ignored" > "$t/profile"
if grep -Eq '"(AGENTS.md|.cursorrules|CLAUDE.md)"=' "$t/profile"; then exit 1; fi
for link in hidden-link outside-link untracked-link loop; do grep -q "\"$link\"=\"deny\"" "$t/profile"; done
rm "$t/work/web/local.txt"
engine() { "$BASH" "$t/autopilot.sh" "$@"; }
# A project for Xcode keeps the Xcode this Mac has selected: the Command Line Tools can't build it.
if [ -f /Library/Developer/CommandLineTools/usr/bin/git ]; then
  git init -q "$t/app"; mkdir "$t/app/App.xcodeproj"; echo x > "$t/app/App.xcodeproj/project.pbxproj"
  python3 "$t/hooks/ticket-check.py" "$t/app" /usr/bin/env | grep -q '^DEVELOPER_DIR=/Library/Developer/CommandLineTools$'
  git -C "$t/app" add App.xcodeproj
  if python3 "$t/hooks/ticket-check.py" "$t/app" /usr/bin/env | grep '^DEVELOPER_DIR='; then exit 1; fi
fi
f="$t/state/items/search.json"
run_fake() {
  echo "$1" > "$t/mode"; : > "$t/calls"
  echo '{"autopilot":{"workspace":"'"$t"'/work","repos":"acme/web","runMinutes":1,"ticketModelByRepo":"acme/web='"$2"'","screenWithClaude":true}}' > "$BLOCKODILE_SETTINGS"
  if [ "$1" = native ]; then
    jq '.autopilot.ticketSourcesByRepo="ACME/Web=250,2,0,full,36 acme/web2=900,4,4,window,14"' "$BLOCKODILE_SETTINGS" > "$t/custom"
    mv "$t/custom" "$BLOCKODILE_SETTINGS"
  fi
  if [ -n "${3:-}" ]; then
    jq --arg helpers "$3" '.autopilot.codexHelperByRepo=$helpers' "$BLOCKODILE_SETTINGS" > "$t/new"
    mv "$t/new" "$BLOCKODILE_SETTINGS"
  fi
  engine trust
  echo '{"id":"search","kind":"ticket","key":"acme/web#1","repo":"acme/web","status":"queued","title":"Search"}' > "$f"
  AUTOPILOT_SECONDS_PER_MINUTE=8 engine work
  [ ! -e "$t/bad" ]
}
if engine expired; then exit 1; else [ "$?" = 124 ]; fi
[ ! -e "$t/late" ]
project="$t/my project"
mv "$t/work/web" "$t/source"
git clone -q "$t/source" "$project"
echo project > "$project/.blockodile/instructions.md"
echo '{"review":{"provider":"both","maxFixRounds":3},"wiki":{"enabled":false}}' > "$project/.blockodile/config.json"
git -C "$project" -c user.email=test@example.com -c user.name=Test commit -qam project
git -C "$project" remote set-url origin "$project"
git -C "$project" fetch -q origin
git -C "$project" switch -qc developer HEAD~
git -C "$project" update-ref refs/remotes/origin/other HEAD
git -C "$project" remote set-head origin other
echo dirty >> "$project/search.ts"
git init -q -b main "$t/other project"
mkdir -p "$t/state"
jq -n --arg web "$project" --arg other "$t/other project" '{folders:{w:{folder:$web}}, kept:[{folder:$other}]}' > "$t/state/projects.json"
run_fake ok gpt-6.3-astra
[[ "$(jq -r .worktree "$f")" == "$project/.blockodile/worktrees/search-web."* ]]
[ "$(git -C "$project" status --porcelain)" = " M search.ts" ]
[ "$(git -C "$project" branch --show-current)" = developer ]
[ "$(engine guidance)" = project ]
[ "$(engine cwd)" = "$project" ]
[ "$(engine session)" = "$t/work" ]
mkdir -p "$t/work/.worktrees/old"
engine roots | grep -Fx "$t/work/.worktrees"
rmdir "$t/work/.worktrees/old"
if engine roots | grep -Fx "$t/work/.worktrees"; then exit 1; fi
engine config | jq -e '.review.maxFixRounds==3'
[ ! -d "$t/work/web" ]
[ "$(engine root other/web)" = "$t/other project/.blockodile/worktrees" ]
[ "$(engine root acme/api)" = "$t/work/api/.blockodile/worktrees" ]
[ "$(engine launch ticket)" = "$(printf '%s\n' --add-dir "$project/.blockodile/worktrees")" ]
[ -z "$(engine launch review)" ]
[ "$(engine launch fix)" = "$(printf '%s\n' --add-dir "$project/.blockodile/worktrees")" ]
engine legacy
if engine wrong; then exit 1; fi
engine prompt | grep -F "$project/.blockodile/worktrees" >/dev/null
engine disk | jq -e --arg tree "$(jq -r .worktree "$f")" 'any(.[]; .path==$tree and .ticket=="search" and .kind=="worktree")'
engine unrestricted | grep -F "acme/web => $project/.blockodile/worktrees" >/dev/null
# A linked checkout can be a saved project too. A second matching origin
# changes only the next destination, never ownership of the previous tree.
tree="$(jq -r .worktree "$f")"
cp "$t/state/projects.json" "$t/projects.saved"
jq --arg tree "$tree" '.kept += [{folder:$tree}]' "$t/projects.saved" > "$t/state/projects.json"
[ "$(engine root acme/web)" = "$t/work/web/.blockodile/worktrees" ]
jq --arg cwd "$project" '.sessionCwd=$cwd' "$f" > "$t/session"
mv "$t/session" "$f"
[ "$(engine session)" = "$project" ]
ln -s "$project" "$t/work/web"
if engine launch ticket || engine cwd; then exit 1; fi
unlink "$t/work/web"
mkdir "$t/work/web"
engine clone
[ -d "$t/work/web/.git" ]
mv "$t/work/web" "$t/empty-dir-clone"
engine existing "$tree"
jq --arg tree "$tree" '{folders:{w:{folder:$tree}}}' "$t/projects.saved" > "$t/state/projects.json"
[ "$(engine root acme/web)" = "$tree/.blockodile/worktrees" ]
mkdir -p "$tree/.blockodile/worktrees"
engine roots | grep -Fx "$tree/.blockodile/worktrees" >/dev/null
rmdir "$tree/.blockodile/worktrees"
mv "$t/projects.saved" "$t/state/projects.json"
ln -s "$t/work" "$t/other project/.blockodile"
if engine root other/web; then exit 1; fi
jq -e '.status=="handoff" and .provider=="codex" and .model=="gpt-6.3-astra" and .session==null and .prs==null' "$f"
jq -e '.reviewDigest|length==64' "$f"
grep -Fxq 'const search = true;' "$(jq -r .worktree "$f")/search.ts"
[ "$(grep -c -- '--model gpt-6.3-astra' "$t/calls")" = 2 ]
grep -q 'exec --ignore-user-config --sandbox read-only' "$t/calls"
grep -q -- '--disable shell_tool review' "$t/calls"
if grep -Eq 'bypass|--add-dir|--trust' "$t/calls"; then exit 1; fi
[ "$(grep -c -- 'model_reasoning_effort=medium' "$t/calls")" = 2 ]
[ "$(grep -c -- '--model gpt-6-luna -c model_reasoning_effort=low' "$t/calls")" = 1 ]
[ "$(grep -c 'mcp_servers.blockodile.args' "$t/calls")" = 1 ]
grep -q 'mcp_servers.blockodile.tools.ticket.approval_mode="approve"' "$t/calls"
# The time limit's sleep ends with the review, also where pkill sees no processes: `make -j` waits for whatever
# still holds a file it opened, here descriptor 9.
printf '#!/bin/sh\nexit 3\n' > "$t/bin/pkill"; chmod +x "$t/bin/pkill"
began=$SECONDS
held="$(engine review 9>&1 >/dev/null 2>&1)"
[ -z "$held" ] && [ "$((SECONDS - began))" -lt 20 ] || { echo "the time limit's sleep outlived the review"; exit 1; }
rm "$t/bin/pkill"
tail -1 "$t/calls" | grep -q -- '--model gpt-6.3-astra -c model_reasoning_effort=medium -c review_model=gpt-6.3-astra review'
touch "$project/config.env"
AUTOPILOT_CONFIG="$project/config.env" run_fake ok gpt-6.3-astra
jq -e '.status=="failed" and (.note|contains("contains autopilot"))' "$f"
mv "$t/source" "$t/work/web"
jq --arg tree "$tree" '.kept += [{folder:$tree}]' "$t/state/projects.json" > "$t/two"
mv "$t/two" "$t/state/projects.json"
run_fake ok gpt-6.3-astra
[[ "$(jq -r .worktree "$f")" == "$t/work/web/.blockodile/worktrees/search-web."* ]]
jq -e '.status=="handoff"' "$f"
[ "$(engine guidance)" = fallback ]
engine config | jq -e '.review.maxFixRounds==2'
mv "$t/state/projects.json" "$t/old-projects.json"
cat > "$t/bin/gh" <<'SH'
#!/usr/bin/env bash
[[ "$*" != "pr list "* ]] || exit 0
[[ "$*" == "pr create --repo acme/web --base main --head codex/ticket-"* ]] || exit 1
echo "$*" > "$HOME/pr-args"
[ ! -e "$HOME/no-pr" ] || exit 1
cp "${!#}" "$HOME/pr-body"
echo https://github.com/acme/web/pull/42
SH
printf '#!/bin/sh\nexit 0\n' > "$t/bin/pnpm"
cat > "$t/bin/make" <<'SH'
#!/bin/sh
[ "$1" = check ] || exit 2
printf 'SKIPPED IN SANDBOX: a bad byte \377 at /Users/someone/project\n'
echo "@web/cli:test: SKIPPED IN SANDBOX: stopping a live run for @someone"
# Node stops at startup when its output is a log the sandbox can't see, so it gets a pipe.
[ -p /dev/stdout ] && [ -p /dev/stderr ] || { echo "output goes straight to a file"; exit 2; }
# Xcode's git starts xcodebuild on every call in the sandbox.
clt=/Library/Developer/CommandLineTools
[ ! -f "$clt/usr/bin/git" ] || [ "${DEVELOPER_DIR:-}" = "$clt" ] || { echo "git goes through Xcode"; exit 2; }
# Temporary files stay in the sandbox's private folder. A given path is kept.
case "$(mktemp -d)" in "$TMPDIR"*) ;; *) echo "mktemp left the private folder"; exit 2 ;; esac
case "$(mktemp -t name.XXXXXX)" in "$TMPDIR"*) ;; *) echo "mktemp -t left the private folder"; exit 2 ;; esac
case "$(mktemp "$HOME/given.XXXXXX")" in "$HOME/given."*) ;; *) echo "mktemp moved a given path"; exit 2 ;; esac
cat search.ts >> "$HOME/check-ran"
case "$(cat "$HOME/check-mode" 2>/dev/null)" in
  compiler)
    if grep -q 'search = 1' search.ts; then
      echo 'unrelated output'
      echo 'error[E0308]: mismatched types token=private-value'
      echo '  --> src/lib.rs:3:4'
      echo 'error: could not compile `web` (lib) due to 1 previous error'
      exit 2
    fi ;;
  clippy)
    echo 'error: needless borrow password=private-value'
    echo '  --> src/lib.rs:3:4'
    echo '  = help: for further information see clippy::needless_borrow'
    echo 'error: could not compile `web` (lib) due to 1 previous error'
    exit 2 ;;
  mixed)
    echo 'error[E0308]: mismatched types token=private-value'
    echo '  --> src/lib.rs:3:4'
    echo 'not ok 1 - expected 1 to be 5'
    exit 2 ;;
  changed-key)
    item="$HOME/state/items/search.json"
    jq '.key="acme/web#101"' "$item" > "$item.new" && mv "$item.new" "$item" || exit 2 ;;
  test)
    grep -q 'search = 5' search.ts && exit 0
    echo 'ok   a passing check'
    printf '%s\n' "-----BEGIN ""PRIVATE KEY-----" key-line key-line "-----END ""PRIVATE KEY-----"
    printf 'error: long-line %02500d\n' 0
    echo 'AssertionError: expected 1 to be 5 token=private-value'
    echo 'FAIL search'
    exit 2 ;;
  main-moves)
    git -C "$HOME/work/web" -c user.email=t@example.com -c user.name=T commit -q --allow-empty -m 'someone else merged' ;;
  flaky*)
    # Real checks leave ignored build output behind.
    echo built >> hidden.cjs
    [ -e "$HOME/flaked" ] || { touch "$HOME/flaked"; echo 'test result: FAILED'; exit 2; }
    if [ "$(cat "$HOME/check-mode")" = flaky-compiler ] && grep -q 'search = 1' search.ts; then
      echo 'error[E0308]: mismatched types token=private-value'
      echo '  --> src/lib.rs:3:4'
      echo 'error: could not compile `web` (lib) due to 1 previous error'
      exit 2
    fi ;;
  guard) echo '# changed during checks' >> "$HOME/prompts/codex-session.md" ;;
esac
exit 0
SH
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
grep -Fxq -- '- stopping a live run for someone' "$t/pr-body"
grep -Fxq -- '- a bad byte  at ' "$t/pr-body"
if grep -q 'passed on the second' "$t/pr-body"; then exit 1; fi
# Reviewed, fixed and checked: the PR is ready, with no draft for the owner to lift.
if grep -q -- '--draft' "$t/pr-args"; then exit 1; fi
grep -q 'it was not reviewed again' "$t/pr-body"
git -C "$t/work/web" show codex/ticket-1:search.ts | grep -q "search = 1"
# A worker that leaves a finding as it is still gives a PR: a draft that lists it.
# An unclear verdict gets the fix round too, but no review clears it: a draft that says so.
touch "$t/unclear"
jq '.key="acme/web#18" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .fixRounds==1 and (.note|contains("open review findings"))' "$f" || { cat "$f"; exit 1; }
grep -q -- '--draft' "$t/pr-args" && grep -q 'gave no clear verdict' "$t/pr-body"
rm "$t/unclear"
# main rewritten while the branch is pushed: no PR against a history it isn't from.
main="$(git -C "$t/work/web" rev-parse main)"
cat > "$t/work/web/.git/hooks/post-receive" <<'SH'
#!/bin/sh
git update-ref refs/heads/main "$(git commit-tree "$(git mktree </dev/null)" -m rewritten)"
SH
chmod +x "$t/work/web/.git/hooks/post-receive"
jq '.key="acme/web#19" | del(.deliverySource)' "$t/seed" > "$f"
engine work
git -C "$t/work/web" show-ref --verify --quiet refs/heads/codex/ticket-19
[ "$(git -C "$t/work/web" rev-parse main)" != "$main" ]
jq -e '.status=="failed" and .prs==null' "$f" || { cat "$f"; exit 1; }
rm "$t/work/web/.git/hooks/post-receive"; git -C "$t/work/web" update-ref refs/heads/main "$main"
echo unchanged > "$t/mode"
jq '.key="acme/web#13" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and (.note|contains("open review findings")) and .prs!=null' "$f"
grep -q -- '--draft' "$t/pr-args" && grep -Fxq -- '- use a string' "$t/pr-body"
echo deliver > "$t/mode"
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
# Out of fix rounds, its work is not thrown away: a draft names what is left.
jq -e '.status=="done" and .fixRounds==1 and .prs!=null' "$f" || { cat "$f"; exit 1; }
grep -q -- '--draft' "$t/pr-args" && grep -Fxq -- '- unresolved problem' "$t/pr-body"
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
# A compiler repair uses current sources, then repeats the complete checks.
: > "$t/calls"; : > "$t/check-ran"; : > "$t/repairs"
echo compiler > "$t/check-mode"
jq '.key="acme/web#5" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .fixRounds==1 and .compilerRepairs==1 and .verified==null' "$f"
[ "$(grep -c 'shell_tool review' "$t/calls")" = 1 ]
[ "$(grep -c '^repair' "$t/repairs")" = 1 ]
[ "$(grep -c 'mcp_servers.blockodile.args' "$t/calls")" = 1 ]
[ "$(grep -c -- '--model gpt-6-luna' "$t/calls")" = 1 ]
[ "$(cat "$t/check-ran")" = $'const search = 1;\nconst search = 2;' ]
git -C "$t/work/web" show codex/ticket-5:search.ts | grep -q 'search = 2'
: > "$t/calls"; : > "$t/repairs"; : > "$t/check-ran"
echo clippy > "$t/check-mode"
jq '.key="acme/web#6" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and .fixRounds==1 and .compilerRepairs==2 and .verified==null' "$f"
[ "$(grep -c 'shell_tool review' "$t/calls")" = 1 ]
[ "$(grep -c '^repair' "$t/repairs")" = 2 ]
[ "$(grep -c 'search =' "$t/check-ran")" = 3 ]
: > "$t/repairs"; : > "$t/check-ran"
echo test > "$t/check-mode"
jq '.key="acme/web#7" | del(.deliverySource)' "$t/seed" > "$f"
engine work
# A failed test runs once more, then goes to the worker, whose correction is checked and published.
jq -e '.status=="done" and .compilerRepairs==1 and .prs!=null' "$f" || { cat "$f"; exit 1; }
[ "$(grep -c '^repair' "$t/repairs")" = 1 ] && [ "$(grep -c 'search =' "$t/check-ran")" = 3 ] || exit 1
git -C "$t/work/web" show codex/ticket-7:search.ts | grep -q 'search = 5'
# One it can't correct stops after two repairs, never published.
: > "$t/repairs"; : > "$t/check-ran"; echo stubborn > "$t/mode"
jq '.key="acme/web#16" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and .compilerRepairs==2 and .prs==null and (.note|contains("failed after two repairs"))' "$f"
[ "$(grep -c '^repair' "$t/repairs")" = 2 ]
echo deliver > "$t/mode"; : > "$t/repairs"
# main moving on during a run leaves the branch behind it, not the ticket without a PR.
echo main-moves > "$t/check-mode"
jq '.key="acme/web#17" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .prs!=null' "$f" || { cat "$f"; exit 1; }
# A test that fails only once (a busy Mac) doesn't cost the ticket its pull request, which says so.
: > "$t/calls"; : > "$t/check-ran"
echo flaky > "$t/check-mode"
jq '.key="acme/web#14" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .compilerRepairs==0 and .prs!=null' "$f"
[ ! -s "$t/repairs" ] && [ "$(grep -c 'search =' "$t/check-ran")" = 2 ] || exit 1
[ "$(grep -c 'shell_tool review' "$t/calls")" = 1 ]
grep -q 'passed on the second' "$t/pr-body"
# A repair after the second run changes the code, so the pull request doesn't call it the same.
rm "$t/flaked"; : > "$t/repairs"; : > "$t/check-ran"
echo flaky-compiler > "$t/check-mode"
jq '.key="acme/web#15" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="done" and .compilerRepairs==1 and .checksRerun==false' "$f"
[ "$(grep -c 'search =' "$t/check-ran")" = 3 ]
if grep -q 'passed on the second' "$t/pr-body"; then exit 1; fi
: > "$t/repairs"
# Compiler-shaped test output is insufficient, even without a known test prefix.
printf '%s\n' 'error[E0308]: mismatched types' '  --> src/lib.rs:3:4' 'unexpected fixture' > "$t/fixture"
if python3 -I "$t/hooks/ticket-process.py" diagnostics "$t/fixture"; then exit 1; fi
# macOS refuses to signal a group whose last process has ended but isn't cleaned up yet. The exit code stays.
cat > "$t/ended.py" <<'PY'
import os
import time

ready, tell = os.pipe()
if os.fork() == 0:
    ended, hold = os.pipe()
    if os.fork() == 0:
        os._exit(0)
    os.setsid()
    os.close(hold)
    os.read(ended, 1)
    time.sleep(0.2)
    os.write(tell, b"x")
    time.sleep(3)
    os._exit(0)
os.read(ready, 1)
PY
python3 -I "$t/hooks/ticket-process.py" 20 python3 -I "$t/ended.py"
: > "$t/calls"; : > "$t/check-ran"
echo mixed > "$t/check-mode"
jq '.key="acme/web#10" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and .compilerRepairs==2 and .verified==null' "$f"
[ "$(grep -c 'shell_tool review' "$t/calls")" = 1 ]; : > "$t/repairs"
# A replacement ticket cannot inherit a review while checks are running.
echo changed-key > "$t/check-mode"
jq '.key="acme/web#11" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and .key=="acme/web#101" and .verified==null and .publication==null and .prs==null' "$f"
if git -C "$t/work/web" show-ref --verify --quiet refs/heads/codex/ticket-101; then exit 1; fi
# The check succeeds just as a guard changes. Retry must reuse only this patch.
echo guard > "$t/check-mode"
jq '.key="acme/web#8" | del(.deliverySource)' "$t/seed" > "$f"
engine work
jq -e '.status=="failed" and (.verified.digest|length)==64 and .publication==null' "$f"
[ -e "$t/state/PAUSED" ]
cp "$f" "$t/verified"
verified_tree="$(jq -r .verified.tree "$f")"
: > "$t/calls"; : > "$t/check-ran"; rm "$t/check-mode"
engine trust
echo 'const search = 99;' > "$verified_tree/search.ts"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .prs==null' "$f"
grep -q 'search = 99' "$verified_tree/search.ts"
echo 'const search = 1;' > "$verified_tree/search.ts"
jq '.key="acme/web#9"' "$t/verified" > "$f"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .prs==null' "$f"
jq '.verified.base="stale"' "$t/verified" > "$f"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .prs==null' "$f"
cp "$t/verified" "$f"
rm "$t/pr-body"
engine retry; engine work
grep -Fxq -- '- stopping a live run for someone' "$t/pr-body"
jq -e '.status=="done" and .verified==null and .publication==null and .fixRounds==1' "$f"
[ ! -s "$t/calls" ] && [ ! -s "$t/check-ran" ] || exit 1
git -C "$t/work/web" show codex/ticket-8:search.ts | grep -q 'search = 1'
# A key change immediately after commit prevents promotion. Restoring the
# original key must recover the exact commit without repeating any work.
cat > "$t/work/web/.git/hooks/post-commit" <<'SH'
#!/bin/sh
item="$HOME/state/items/search.json"
jq '.key="acme/web#102"' "$item" > "$item.new" && mv "$item.new" "$item"
SH
chmod +x "$t/work/web/.git/hooks/post-commit"
jq '.key="acme/web#12" | del(.deliverySource)' "$t/seed" > "$f"
engine work
rm "$t/work/web/.git/hooks/post-commit"
jq -e '.status=="failed" and .key=="acme/web#102" and .verified.key=="acme/web#12" and .publication==null and .prs==null' "$f"
committed_tree="$(jq -r .verified.tree "$f")"
saved="$(git -C "$committed_tree" rev-parse HEAD)"
[ "$(git -C "$committed_tree" rev-parse HEAD^)" = "$(jq -r .verified.base "$f")" ]
: > "$t/calls"; : > "$t/check-ran"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .publication==null' "$f"
jq '.key=.verified.key' "$f" > "$t/interrupted"
jq '.verified.digest=("0" * 64)' "$t/interrupted" > "$f"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .prs==null' "$f"
cp "$t/interrupted" "$f"
echo 'const search = 99;' > "$committed_tree/search.ts"
engine retry; engine work
jq -e '.status=="failed" and .verified!=null and .prs==null' "$f"
grep -q 'search = 99' "$committed_tree/search.ts"
echo 'const search = 1;' > "$committed_tree/search.ts"
engine retry; engine work
jq -e --arg h "$saved" '.status=="done" and .checkedHead==$h and .verified==null and .publication==null' "$f"
[ "$(git -C "$t/work/web" rev-parse codex/ticket-12)" = "$saved" ]
[ ! -s "$t/calls" ] && [ ! -s "$t/check-ran" ] || exit 1
# Even an old saved 250 KB view cannot cap native reads or hide a new file.
run_fake native gpt-6.3-astra
jq -e '.status=="handoff"' "$f"
git -C "$(jq -r .worktree "$f")" diff HEAD | grep -q '+export const tested = true;'
[ "$(engine guidance)" = fallback ]
engine config | jq -e '.review.maxFixRounds==2'
run_fake ok gpt-6.3-astra "ACME/Web=worker other/repo=gpt-6-luna"
[[ "$(jq -r .worktree "$f")" == "$t/work/web/.blockodile/worktrees/search-web."* ]]
[ "$(grep -c -- '--model gpt-6.3-astra' "$t/calls")" = 3 ]
jq -e '.status=="handoff"' "$f"
for bad in denied sensitive content ignored nested; do
  run_fake "$bad" gpt-6.3-astra
  jq -e '.status=="failed" and (.note|contains("policy-denied"))' "$f"
done
run_fake blocked codex
jq -e '.status=="blocked" and (.note|contains("Missing project requirement"))' "$f"
run_fake empty codex
jq -e '.status=="failed" and (.note|contains("Empty, unsafe"))' "$f"
[ "$(grep -c -- '--model' "$t/calls")" = 1 ]
jq -e '.model=="gpt-default-example"' "$f"
run_fake outside codex
jq -e '.status=="failed"' "$f"
run_fake no-submit codex
jq -e '.status=="failed" and (.note|contains("without reporting a checkpoint"))' "$f"
run_fake error codex
jq -e '.status=="failed" and (.note|contains("exited 7"))' "$f"
run_fake timeout codex
jq -e '.status=="failed" and (.note|contains("timed out"))' "$f"
touch "$t/slow-policy"
run_fake ok codex
jq -e '.status=="failed" and (.note|contains("timed out"))' "$f"
echo 'ok Codex ticket worker'
